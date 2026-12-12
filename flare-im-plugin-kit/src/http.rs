//! Typed HTTP-style handlers over the signed gRPC capability entry point.
//!
//! ```
//! use flare_im_plugin_sdk as flare_plugin;
//! use flare_plugin::{Path, PathParams, Query, User, http::Result};
//! use flare_plugin::__private::schemars::{self, JsonSchema};
//! use serde::Deserialize;
//!
//! #[derive(Deserialize, JsonSchema, PathParams)]
//! #[serde(rename_all = "camelCase")]
//! struct OrderPath { order_id: String }
//! #[derive(Deserialize, JsonSchema)]
//! struct Page { limit: u16 }
//! struct Orders;
//! fn refusal(_: flare_plugin::KitRefusal) -> flare_plugin::PluginError {
//!     flare_plugin::PluginError::new("plugin.orders.invalid_request", 400, false)
//! }
//!
//! #[flare_plugin::api(namespace = "plugin.orders", kit = refusal)]
//! impl Orders {
//!     #[get("/orders/{orderId}")]
//!     async fn get_order(
//!         _user: User, Path(path): Path<OrderPath>, Query(page): Query<Page>,
//!     ) -> Result<(String, u16)> {
//!         Ok((path.order_id, page.limit))
//!     }
//! }
//!
//! assert_eq!(GET_ORDER, "plugin.orders.get_order");
//! let operations = api_operations();
//! assert_eq!(operations[0].http.as_ref().unwrap().path, "/orders/{orderId}");
//! assert_eq!(operations[0].input_schema["required"], serde_json::json!(["orderId", "limit"]));
//! ```
//!
//! ```compile_fail
//! use flare_im_plugin_sdk as flare_plugin;
//! use flare_plugin::{User, http::Result};
//! struct Orders;
//! fn refusal(_: flare_plugin::KitRefusal) -> flare_plugin::PluginError {
//!     flare_plugin::PluginError::new("plugin.orders.invalid_request", 400, false)
//! }
//! #[flare_plugin::api(kit = refusal)]
//! impl Orders {
//!     #[get("/orders")]
//!     async fn first(_: User) -> Result<()> { Ok(()) }
//!     #[get("/orders")]
//!     async fn second(_: User) -> Result<()> { Ok(()) }
//! }
//! ```
//!
//! ```compile_fail
//! use flare_im_plugin_sdk as flare_plugin;
//! use flare_plugin::{Json, User, http::Result};
//! struct Orders;
//! fn refusal(_: flare_plugin::KitRefusal) -> flare_plugin::PluginError {
//!     flare_plugin::PluginError::new("plugin.orders.invalid_request", 400, false)
//! }
//! #[flare_plugin::api(kit = refusal)]
//! impl Orders {
//!     #[get("/orders")]
//!     async fn wrong(_: User, _: Json<String>) -> Result<()> { Ok(()) }
//! }
//! ```
//!
//! ```compile_fail
//! use flare_im_plugin_sdk as flare_plugin;
//! use flare_plugin::{Path, PathParams, User, http::Result};
//! use flare_plugin::__private::schemars::{self, JsonSchema};
//! use serde::Deserialize;
//! #[derive(Deserialize, JsonSchema, PathParams)]
//! #[serde(rename_all = "PascalCase")]
//! struct OrderPath { id: String }
//! struct Orders;
//! fn refusal(_: flare_plugin::KitRefusal) -> flare_plugin::PluginError {
//!     flare_plugin::PluginError::new("plugin.orders.invalid_request", 400, false)
//! }
//! #[flare_plugin::api(kit = refusal)]
//! impl Orders {
//!     #[get("/orders/{id}")]
//!     async fn wrong(_: User, _: Path<OrderPath>) -> Result<()> { Ok(()) }
//! }
//! ```
//!
//! ```compile_fail
//! use flare_im_plugin_sdk as flare_plugin;
//! use flare_plugin::{User, http::Result};
//! struct Orders;
//! fn refusal(_: flare_plugin::KitRefusal) -> flare_plugin::PluginError {
//!     flare_plugin::PluginError::new("plugin.orders.invalid_request", 400, false)
//! }
//! #[flare_plugin::api(kit = refusal)]
//! impl Orders {
//!     #[head("/orders")]
//!     async fn wrong(_: User) -> Result<String> { Ok(String::new()) }
//! }
//! ```
use crate::dispatch::{ExtensionPluginService, GenericRequest, GenericResponse};
use crate::host::{PluginRuntimeHost, VerifiedPluginSystem};
use crate::protocol::manifest::{DEFAULT_HTTP_BODY_BYTES, MAX_HTTP_RESPONSE_BYTES};
use crate::{
    KitError, KitRefusal, PluginError, StaffCaller, UserCaller, commands, database, error::respond,
    host,
};
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};
use sqlx::{PgPool, Postgres, Transaction};
use std::{future::Future, ops::Deref, sync::Arc};
use tokio::sync::{Mutex, OwnedMappedMutexGuard, OwnedMutexGuard};
use tonic::{Request, Response, Status};

pub type Result<T> = std::result::Result<T, PluginError>;
pub const DEFAULT_MAX_BODY_BYTES: usize = DEFAULT_HTTP_BODY_BYTES as usize;

pub struct Path<T>(pub T);
pub struct Query<T>(pub T);
pub struct Json<T>(pub T);

#[derive(Clone)]
pub struct User(Arc<UserCaller>, Option<CommandTransaction>, bool);
impl Deref for User {
    type Target = UserCaller;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}
impl User {
    pub fn transaction(&self) -> Result<&CommandTransaction> {
        self.1.as_ref().ok_or_else(|| KitError::Invalid.into())
    }

    /// On a current-view replay, reauthorize and read the current response.
    pub fn is_replay(&self) -> bool {
        self.2
    }
}

#[derive(Clone)]
pub struct Staff(Arc<StaffCaller>, Option<CommandTransaction>, bool);
impl Deref for Staff {
    type Target = StaffCaller;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}
impl Staff {
    pub fn transaction(&self) -> Result<&CommandTransaction> {
        self.1.as_ref().ok_or_else(|| KitError::Invalid.into())
    }

    /// On a current-view replay, reauthorize and read the current response.
    pub fn is_replay(&self) -> bool {
        self.2
    }
}

pub type System = VerifiedPluginSystem;

#[derive(Clone)]
pub struct CommandTransaction(Arc<Mutex<Option<Transaction<'static, Postgres>>>>);

pub type CommandWrite =
    OwnedMappedMutexGuard<Option<Transaction<'static, Postgres>>, Transaction<'static, Postgres>>;

impl CommandTransaction {
    /// Repositories execute the business write and outbox through this guard.
    /// Only the command runner commits the transaction along with its result.
    pub fn write(&self) -> impl Future<Output = Result<CommandWrite>> + Send + use<> {
        let transaction = self.0.clone();
        async move {
            OwnedMutexGuard::try_map(transaction.lock_owned().await, Option::as_mut)
                .map_err(|_| KitError::Invalid.into())
        }
    }

    async fn finish(&self) -> Result<Transaction<'static, Postgres>> {
        self.0
            .lock()
            .await
            .take()
            .ok_or_else(|| KitError::Invalid.into())
    }
}

#[derive(Clone, Copy)]
pub enum Audience {
    User,
    Staff,
    System,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Replay {
    None,
    Original,
    /// Commit a minimal receipt and let the handler reauthorize on replay.
    CurrentView,
}

pub struct Route {
    pub operation: &'static str,
    pub audience: Audience,
    pub max_body_bytes: usize,
    pub replay: Replay,
    /// The repository chooses its own command scope and receipt, for example an anonymous ballot.
    pub repository_ledger: bool,
    pub path_params: &'static [&'static str],
}

#[tonic::async_trait]
pub trait HttpApi: Send + Sync + 'static {
    const OPERATIONS: &'static [&'static str];
    const ROUTES: &'static [Route];
    async fn invoke(&self, operation: &str, call: Call) -> Result<Value>;
    /// The plugin's declared error for a refusal the kit raised (the `api`
    /// macro's `kit`); Core passes on only a declared code.
    fn kit(refusal: KitRefusal) -> PluginError;
}

pub struct HttpService<A> {
    api: A,
    runtime: PluginRuntimeHost,
    pool: PgPool,
}

impl<A: HttpApi> HttpService<A> {
    pub fn new(api: A, runtime: PluginRuntimeHost, pool: PgPool) -> Self {
        Self { api, runtime, pool }
    }

    async fn execute(&self, route: &Route, call: Call) -> Result<Value> {
        if route.replay == Replay::None {
            return checked_output(self.api.invoke(route.operation, call).await?);
        }
        if route.repository_ledger {
            call.command_id()?;
            return checked_output(self.api.invoke(route.operation, call).await?);
        }
        Self::execute_command(&self.api, &self.pool, route, call).await
    }

    async fn execute_command(
        api: &A,
        pool: &PgPool,
        route: &Route,
        mut call: Call,
    ) -> Result<Value> {
        let command = call.command_record(route.operation)?;
        let (tx, replayed) = commands::start(pool, Some(&command)).await?;
        if let Some(value) = replayed {
            tx.commit().await?;
            if route.replay == Replay::CurrentView {
                call.replaying = true;
                return checked_output(api.invoke(route.operation, call).await?);
            }
            return checked_output(value);
        }
        let transaction = CommandTransaction(Arc::new(Mutex::new(Some(tx))));
        call.transaction = Some(transaction.clone());
        let result = api
            .invoke(route.operation, call)
            .await
            .and_then(checked_output);
        let mut tx = transaction.finish().await?;
        let value = result?;
        let now = database::db_now(&mut tx).await?;
        let receipt = if route.replay == Replay::CurrentView {
            &Value::Null
        } else {
            &value
        };
        commands::record_outcome(&mut tx, Some(&command), None, receipt, now).await?;
        tx.commit().await?;
        Ok(value)
    }
}

#[tonic::async_trait]
impl<A: HttpApi> ExtensionPluginService for HttpService<A> {
    async fn call(
        &self,
        request: Request<GenericRequest>,
    ) -> std::result::Result<Response<GenericResponse>, Status> {
        let body = request.get_ref();
        let route = A::ROUTES
            .iter()
            .find(|route| route.operation == body.operation)
            .ok_or_else(|| Status::permission_denied("plugin operation is not declared"))?;
        let payload = body
            .payload
            .as_ref()
            .map_or(b"{}".as_slice(), |payload| &payload.value);
        let limit = self
            .runtime
            .manifest()
            .operation(route.operation)
            .and_then(|op| op.http.as_ref())
            .map_or(route.max_body_bytes, |http| {
                http.body_limit().min(route.max_body_bytes)
            });
        if payload.len() > limit {
            return Err(Status::resource_exhausted(
                "plugin request exceeds the route limit",
            ));
        }
        let caller = match route.audience {
            Audience::User => Caller::User(Arc::new(
                UserCaller::admitted(host::verify_user_call(&request, &self.runtime).await?)
                    .map_err(caller_denied)?,
            )),
            Audience::Staff => Caller::Staff(Arc::new(
                StaffCaller::admitted(host::verify_staff_call(&request, &self.runtime).await?)
                    .map_err(caller_denied)?,
            )),
            Audience::System => Caller::System(Box::new(
                host::verify_system_call(&request, &self.runtime).await?,
            )),
        };
        let outcome = match crate::error::decode(payload) {
            Ok(input) => {
                self.execute(
                    route,
                    Call {
                        caller,
                        input,
                        params: route.path_params,
                        transaction: None,
                        replaying: false,
                    },
                )
                .await
            }
            Err(error) => Err(error.into()),
        };
        respond(&body.request_id, outcome.map_err(spelled::<A>))
    }
}

/// A refusal the kit raised, under the plugin's declared code; others as they are.
fn spelled<A: HttpApi>(error: PluginError) -> PluginError {
    error.kit().map_or(error, A::kit)
}

fn caller_denied(_: KitError) -> Status {
    Status::permission_denied("plugin caller mismatch")
}

fn checked_output(value: Value) -> Result<Value> {
    if serde_json::to_vec(&value)
        .map_err(|_| KitError::Invalid)?
        .len()
        > MAX_HTTP_RESPONSE_BYTES
    {
        return Err(PluginError::new("response_too_large", 500, false));
    }
    Ok(value)
}

enum Caller {
    User(Arc<UserCaller>),
    Staff(Arc<StaffCaller>),
    System(Box<System>),
}

/// A signed caller and the merged JSON input for one capability invocation.
pub struct Call {
    caller: Caller,
    input: Value,
    params: &'static [&'static str],
    transaction: Option<CommandTransaction>,
    replaying: bool,
}

impl Call {
    pub fn user(&self) -> Result<User> {
        match &self.caller {
            Caller::User(caller) => Ok(User(
                caller.clone(),
                self.transaction.clone(),
                self.replaying,
            )),
            _ => Err(KitError::Denied.into()),
        }
    }
    pub fn staff(&self) -> Result<Staff> {
        match &self.caller {
            Caller::Staff(caller) => Ok(Staff(
                caller.clone(),
                self.transaction.clone(),
                self.replaying,
            )),
            _ => Err(KitError::Denied.into()),
        }
    }
    pub fn system(&self) -> Result<System> {
        match &self.caller {
            Caller::System(caller) => Ok(caller.as_ref().clone()),
            _ => Err(KitError::Denied.into()),
        }
    }
    pub fn path<T: DeserializeOwned>(&self) -> Result<Path<T>> {
        let object = self.input.as_object().ok_or(KitError::Invalid)?;
        let mut params = Map::new();
        for name in self.params {
            let value = object
                .get(*name)
                .filter(|value| value.is_string())
                .ok_or(KitError::Invalid)?;
            params.insert((*name).to_owned(), value.clone());
        }
        decode(Value::Object(params)).map(Path)
    }
    pub fn query<T: DeserializeOwned>(&self, split_path: bool) -> Result<Query<T>> {
        self.input(split_path, false).map(Query)
    }
    pub fn json<T: DeserializeOwned>(&self, split_path: bool) -> Result<Json<T>> {
        self.input(split_path, self.transaction.is_some() || self.replaying)
            .map(Json)
    }
    fn input<T: DeserializeOwned>(&self, split_path: bool, strip_id: bool) -> Result<T> {
        let mut input = self.input.clone();
        if split_path || strip_id {
            let fields = input.as_object_mut().ok_or(KitError::Invalid)?;
            if strip_id {
                fields.remove("commandId");
            }
            if split_path {
                for name in self.params {
                    fields.remove(*name);
                }
            }
        }
        decode(input)
    }
    fn command_record(&self, operation: &'static str) -> Result<commands::CommandRecord> {
        let command_id = self.command_id()?;
        let (app, actor, request_id, conversation) = match &self.caller {
            Caller::User(caller) => (
                caller.app(),
                commands::Actor::Member(caller.user()),
                caller.request_id(),
                caller.conversation(),
            ),
            Caller::Staff(caller) => (
                caller.app(),
                commands::Actor::Staff(caller.staff()),
                caller.request_id(),
                None,
            ),
            Caller::System(_) => return Err(KitError::Denied.into()),
        };
        Ok(commands::CommandRecord {
            key: commands::CommandKey::of(app, actor, command_id, request_id)?,
            operation,
            digest: commands::digest(&json!({"conversationId":conversation,"input": self.input}))?,
        })
    }

    fn command_id(&self) -> Result<Option<&str>> {
        let input = self.input.as_object().ok_or(KitError::Invalid)?;
        input
            .get("commandId")
            .map(|value| {
                value
                    .as_str()
                    .filter(|id| crate::protocol::bridge::valid_id(id))
                    .ok_or_else(|| KitError::Invalid.into())
            })
            .transpose()
    }
}

fn decode<T: DeserializeOwned>(input: Value) -> Result<T> {
    serde_json::from_value(input).map_err(|_| KitError::Invalid.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;

    fn call(input: Value) -> Call {
        Call {
            caller: Caller::User(Arc::new(UserCaller::unverified(
                "app",
                "alice",
                Some("room"),
                "r1",
                json!({}),
            ))),
            input,
            params: &["orderId"],
            transaction: None,
            replaying: false,
        }
    }

    #[derive(Debug, Deserialize, PartialEq, Eq)]
    #[serde(rename_all = "camelCase", deny_unknown_fields)]
    struct OrderPath {
        order_id: String,
    }

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Page {
        limit: u16,
    }

    #[test]
    fn extracts_only_declared_fields_for_each_channel() {
        let input = call(json!({"orderId":"01", "limit":10}));
        assert_eq!(input.user().unwrap().user(), "alice");
        assert!(input.staff().is_err());
        assert_eq!(input.path::<OrderPath>().unwrap().0.order_id, "01");
        assert_eq!(input.query::<Page>(true).unwrap().0.limit, 10);
        assert!(input.query::<Page>(false).is_err());
        assert!(call(json!({"orderId":1})).path::<OrderPath>().is_err());
        assert_eq!(input.json::<Page>(true).unwrap().0.limit, 10);
    }

    #[test]
    fn command_identity_uses_verified_actor_and_canonical_input() {
        let first = call(json!({"commandId":"c1", "limit":1, "orderId":"01"}))
            .command_record("plugin.orders.update")
            .unwrap();
        let same = call(json!({"orderId":"01", "limit":1, "commandId":"c1"}))
            .command_record("plugin.orders.update")
            .unwrap();
        let changed = call(json!({"orderId":"01", "limit":2, "commandId":"c1"}))
            .command_record("plugin.orders.update")
            .unwrap();
        assert_eq!(first.key, same.key);
        assert_eq!(first.digest, same.digest);
        assert_eq!(first.key, changed.key);
        assert_ne!(first.digest, changed.digest);
        assert!(
            call(json!({"commandId":"bad id"}))
                .command_record("plugin.orders.update")
                .is_err()
        );
    }

    struct Counter(PgPool);

    #[tonic::async_trait]
    impl HttpApi for Counter {
        const OPERATIONS: &'static [&'static str] = &[
            "plugin.counter.increment",
            "plugin.counter.increment_current",
        ];
        const ROUTES: &'static [Route] = &[
            Route {
                operation: "plugin.counter.increment",
                audience: Audience::User,
                max_body_bytes: DEFAULT_MAX_BODY_BYTES,
                replay: Replay::Original,
                repository_ledger: false,
                path_params: &[],
            },
            Route {
                operation: "plugin.counter.increment_current",
                audience: Audience::User,
                max_body_bytes: DEFAULT_MAX_BODY_BYTES,
                replay: Replay::CurrentView,
                repository_ledger: false,
                path_params: &[],
            },
        ];

        fn kit(refusal: KitRefusal) -> PluginError {
            match refusal {
                KitRefusal::Invalid => {
                    PluginError::new("plugin.counter.invalid_request", 400, false)
                }
                _ => PluginError::unknown(),
            }
        }

        async fn invoke(&self, _: &str, call: Call) -> Result<Value> {
            let user = call.user()?;
            let Json(page): Json<Page> = call.json(false)?;
            let value = if user.is_replay() {
                assert!(user.transaction().is_err());
                read_counter(&self.0).await?
            } else {
                increment(user.transaction()?.clone(), page.limit).await?
            };
            Ok(json!(value))
        }
    }

    #[test]
    fn a_refusal_the_kit_raises_goes_out_under_the_plugins_code() {
        use crate::Rejection;
        let refused = spelled::<Counter>(KitError::Invalid.into());
        assert_eq!(refused.code(), Some("plugin.counter.invalid_request"));
        assert_eq!(refused.status, 400);
        assert_eq!(spelled::<Counter>(KitError::Denied.into()).code(), None);
        let declared = PluginError::new("plugin.counter.closed", 409, false);
        assert_eq!(spelled::<Counter>(declared), declared);
        let storage: PluginError = KitError::Storage(sqlx::Error::PoolClosed).into();
        assert_eq!(spelled::<Counter>(storage).code(), None);
    }

    async fn read_counter(pool: &PgPool) -> sqlx::Result<i64> {
        sqlx::query_scalar::<Postgres, i64>("SELECT value FROM counters")
            .fetch_one(pool)
            .await
    }

    async fn increment(transaction: CommandTransaction, limit: u16) -> Result<i64> {
        let mut tx = transaction.write().await?;
        let connection: &mut sqlx::PgConnection = &mut tx;
        Ok(sqlx::query_scalar::<Postgres, i64>(
            "UPDATE counters SET value=value + $1 RETURNING value",
        )
        .bind(i64::from(limit))
        .fetch_one(connection)
        .await?)
    }

    #[tokio::test]
    #[ignore = "PostgreSQL: flare-plugin test --pg"]
    async fn command_replays_atomically_and_rejects_a_different_body() {
        use crate::migration::{KIT_GRANTS_SQL, KIT_SQL, Migration, Migrations};
        const BUSINESS_SQL: &str =
            "CREATE TABLE counters (value bigint NOT NULL); INSERT INTO counters VALUES (0);";
        const GRANTS: &str = "GRANT SELECT, UPDATE ON counters TO :\"runtime_role\";";
        static MIGRATIONS: &[Migration] = &[Migration {
            version: 1,
            name: "counter.initial",
            sql: &[KIT_SQL, BUSINESS_SQL],
        }];
        let migrations = Migrations::new("counter", MIGRATIONS, &[KIT_GRANTS_SQL, GRANTS]).unwrap();
        let database = crate::test_support::TestDatabase::provision(&[&migrations])
            .await
            .unwrap();
        let counter = Counter(database.runtime.clone());
        let run = |route: usize, id, limit| {
            HttpService::execute_command(
                &counter,
                &database.runtime,
                &Counter::ROUTES[route],
                call(json!({"commandId":id, "limit":limit})),
            )
        };
        let (first, duplicate) = tokio::join!(run(0, "c1", 1), run(0, "c1", 1));
        let conflict = run(0, "c1", 2).await;
        let current_first = run(1, "c2", 1).await;
        let changed = run(0, "c3", 1).await;
        let original_replay = run(0, "c1", 1).await;
        let current_replay = run(1, "c2", 1).await;
        let receipt: Value = sqlx::query_scalar(
            "SELECT result FROM plugin_commands WHERE command_id = 'command:c2'",
        )
        .fetch_one(&database.runtime)
        .await
        .unwrap();
        let persisted: i64 = sqlx::query_scalar("SELECT value FROM counters")
            .fetch_one(&database.runtime)
            .await
            .unwrap();
        database.cleanup().await.unwrap();
        assert_eq!(first.unwrap(), json!(1));
        assert_eq!(duplicate.unwrap(), json!(1));
        assert_eq!(conflict.unwrap_err().status, 409);
        assert_eq!(current_first.unwrap(), json!(2));
        assert_eq!(changed.unwrap(), json!(3));
        assert_eq!(original_replay.unwrap(), json!(1));
        assert_eq!(current_replay.unwrap(), json!(3));
        assert!(receipt.is_null());
        assert_eq!(persisted, 3);
    }
}
