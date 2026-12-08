//! Reviewed, versioned schema steps of one plugin, applied by the schema owner.
//!
//! The runtime role never runs DDL: it only checks that the schema is at the
//! version its binary was built for ([`Migrations::check`]). The owner applies
//! the missing steps in one transaction, serialized across processes by an
//! advisory lock, and grants the runtime role its least privileges.
use crate::config::{MigratorSection, PluginProduct};
use crate::{KitError, database::valid_identifier};
use flare_im_server_runtime::config::{ConfigArgs, Flow, handle_config_flags};
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, PgPool};

/// DDL of the kit's own tables (commands, outbox, entity states); include it in
/// the plugin's first step.
pub const KIT_SQL: &str = include_str!("../initial/kit.sql");
/// The runtime role's privileges on the kit tables (`:"runtime_role"`).
pub const KIT_GRANTS_SQL: &str = include_str!("../initial/kit-grants.sql");

/// One reviewed step. Fragments run in order in the step's transaction.
#[derive(Debug, Clone, Copy)]
pub struct Migration {
    pub version: i32,
    pub name: &'static str,
    pub sql: &'static [&'static str],
}

#[derive(Debug, Clone)]
pub struct Migrations {
    schema: String,
    steps: &'static [Migration],
    grants: &'static [&'static str],
}
impl Migrations {
    /// `steps` have strictly increasing versions from 1. `grants` are the
    /// runtime role's privileges, with the role written `:"runtime_role"`.
    pub fn new(
        schema: impl Into<String>,
        steps: &'static [Migration],
        grants: &'static [&'static str],
    ) -> Result<Self, KitError> {
        let schema = schema.into();
        if !valid_identifier(&schema)
            || steps.is_empty()
            || steps
                .iter()
                .enumerate()
                .any(|(i, step)| step.version != i as i32 + 1 || step.name.is_empty())
        {
            return Err(KitError::Invalid);
        }
        Ok(Self {
            schema,
            steps,
            grants,
        })
    }
    pub fn schema(&self) -> &str {
        &self.schema
    }
    /// The version this binary was built for.
    pub fn current(&self) -> i32 {
        self.steps.len() as i32
    }

    /// Runtime startup check; never changes anything.
    pub async fn check(&self, pool: &PgPool) -> Result<(), KitError> {
        // The constructor validates the schema as a PostgreSQL identifier.
        let version: Option<i32> = sqlx::query_scalar(AssertSqlSafe(format!(
            "SELECT schema_version FROM {}.plugin_schema_meta WHERE singleton",
            self.schema
        )))
        .fetch_optional(pool)
        .await
        .map_err(|_| KitError::IncompatibleSchema)?;
        if version != Some(self.current()) {
            return Err(KitError::IncompatibleSchema);
        }
        Ok(())
    }

    /// Schema owner operation: create the schema when absent and apply the
    /// missing steps. Returns `{schema, fromVersion, toVersion, applied}`. A
    /// schema newer than this binary is refused, never downgraded.
    pub async fn apply(&self, owner: &PgPool) -> Result<Value, KitError> {
        let mut tx = owner.begin().await?;
        sqlx::query("SET LOCAL lock_timeout='5s'")
            .execute(&mut *tx)
            .await?;
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
            .bind(format!("flare-im-plugin-kit:migrate:{}", self.schema))
            .execute(&mut *tx)
            .await?;
        sqlx::raw_sql(AssertSqlSafe(format!(
            "CREATE SCHEMA IF NOT EXISTS {schema};
             SET LOCAL search_path TO {schema};
             CREATE TABLE IF NOT EXISTS plugin_schema_meta (
               singleton boolean PRIMARY KEY DEFAULT true CHECK (singleton),
               schema_version integer NOT NULL CHECK (schema_version >= 0),
               applied jsonb NOT NULL DEFAULT '[]'::jsonb,
               updated_at_ms bigint NOT NULL
             );
             REVOKE ALL ON plugin_schema_meta FROM PUBLIC;
             INSERT INTO plugin_schema_meta(singleton, schema_version, updated_at_ms)
               VALUES (true, 0, (extract(epoch FROM clock_timestamp())*1000)::bigint)
               ON CONFLICT DO NOTHING;",
            schema = self.schema
        )))
        .execute(&mut *tx)
        .await?;
        let from: i32 = sqlx::query_scalar(
            "SELECT schema_version FROM plugin_schema_meta WHERE singleton FOR UPDATE",
        )
        .fetch_one(&mut *tx)
        .await?;
        if from > self.current() {
            return Err(KitError::IncompatibleSchema);
        }
        let mut applied = Vec::new();
        for step in self.steps.iter().filter(|step| step.version > from) {
            for &fragment in step.sql {
                sqlx::raw_sql(fragment).execute(&mut *tx).await?;
            }
            sqlx::query(
                "UPDATE plugin_schema_meta SET schema_version=$1, applied=applied||jsonb_build_array($2::text), updated_at_ms=(extract(epoch FROM clock_timestamp())*1000)::bigint WHERE singleton",
            )
            .bind(step.version)
            .bind(step.name)
            .execute(&mut *tx)
            .await?;
            applied.push(step.name);
        }
        tx.commit().await?;
        Ok(json!({
            "schema": self.schema,
            "fromVersion": from,
            "toVersion": self.current(),
            "applied": applied,
        }))
    }

    /// Schema owner read: `{schema, version, target, pending}`, where `version` is 0 before the
    /// first apply and `pending` names the steps `apply` would run. A `version` above `target`
    /// is a schema this program must not start on.
    pub async fn status(&self, owner: &PgPool) -> Result<Value, KitError> {
        let marker = format!("{}.plugin_schema_meta", self.schema);
        let exists: bool = sqlx::query_scalar("SELECT to_regclass($1) IS NOT NULL")
            .bind(&marker)
            .fetch_one(owner)
            .await?;
        let version: i32 = if exists {
            sqlx::query_scalar(AssertSqlSafe(format!(
                "SELECT schema_version FROM {marker} WHERE singleton"
            )))
            .fetch_optional(owner)
            .await?
            .unwrap_or(0)
        } else {
            0
        };
        Ok(json!({
            "schema": self.schema,
            "version": version,
            "target": self.current(),
            "pending": self.pending(version),
        }))
    }

    /// Names of the steps after `version`.
    fn pending(&self, version: i32) -> Vec<&'static str> {
        self.steps
            .iter()
            .filter(|step| step.version > version)
            .map(|step| step.name)
            .collect()
    }

    /// Schema owner operation: grant `role` (an existing login of this plugin
    /// alone) usage of the schema and the declared privileges, and read access
    /// to the version marker. Never ownership or DDL.
    pub async fn grant(&self, owner: &PgPool, role: &str) -> Result<(), KitError> {
        if !valid_identifier(role) {
            return Err(KitError::Invalid);
        }
        let quoted = format!("\"{role}\"");
        let mut tx = owner.begin().await?;
        sqlx::raw_sql(AssertSqlSafe(format!(
            "SET LOCAL search_path TO {schema};
             GRANT USAGE ON SCHEMA {schema} TO {quoted};
             GRANT SELECT ON plugin_schema_meta TO {quoted};",
            schema = self.schema
        )))
        .execute(&mut *tx)
        .await?;
        for grants in self.grants {
            sqlx::raw_sql(AssertSqlSafe(grants.replace(":\"runtime_role\"", &quoted)))
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        Ok(())
    }
}

/// The schema owner's pool: one connection, never the service's own database identity.
pub async fn owner_pool(url: &str) -> Result<PgPool, crate::boot::BoxError> {
    Ok(sqlx::postgres::PgPoolOptions::new()
        .max_connections(1)
        .acquire_timeout(std::time::Duration::from_secs(5))
        .connect(url)
        .await
        .map_err(|_| "migration database unavailable")?)
}

/// Whether the program was started as `<program> migrate …`: a plugin ships one program, which
/// serves unless asked to migrate.
pub fn requested() -> bool {
    ConfigArgs::extract(std::env::args())
        .is_ok_and(|(_, rest)| rest.get(1).is_some_and(|verb| verb == "migrate"))
}

/// What `<program> migrate` was asked to do.
#[derive(Debug, PartialEq)]
enum Verb<'a> {
    Apply(Option<&'a str>),
    Status,
    Help,
}

/// `rest` is the program, `migrate` and what follows.
fn verb(rest: &[String]) -> Verb<'_> {
    match &rest[2.min(rest.len())..] {
        [verb] if verb == "apply" => Verb::Apply(None),
        [verb, role] if verb == "apply" => Verb::Apply(Some(role.as_str())),
        [verb] if verb == "status" => Verb::Status,
        _ => Verb::Help,
    }
}

/// `<program> migrate apply [RUNTIME_ROLE]`: apply the reviewed schema steps with the schema
/// owner identity of `services.migrator`, then grant RUNTIME_ROLE (an existing login used by this
/// plugin alone) its least privileges. Repeatable; never downgrades. Prints the receipt last.
///
/// `<program> migrate status`: prints `{schema, version, target, pending}` and changes nothing.
pub async fn run_cli<P: PluginProduct>(
    migrations: Migrations,
) -> Result<(), crate::boot::BoxError> {
    let (tree, rest) = crate::config::load::<P>()?;
    let owner: MigratorSection<P> = tree.service()?;
    if handle_config_flags(&tree) == Flow::Exit {
        return Ok(());
    }
    let verb = verb(&rest);
    if verb == Verb::Help {
        println!(
            "migrate apply [RUNTIME_ROLE]\n\
             Applies schema {} up to version {} with the schema owner identity in\n\
             services.migrator.database_url (default {}_MIGRATOR_DATABASE_URL), then\n\
             grants RUNTIME_ROLE (an existing login used by this plugin alone) its least\n\
             privileges. Repeatable; never downgrades.\n\
             migrate status\n\
             Prints the schema's version, this program's target and the pending steps.",
            migrations.schema(),
            migrations.current(),
            P::PRODUCT.env_prefix,
        );
        return Ok(());
    }
    let owner = owner_pool(owner.database_url.expose()).await?;
    let receipt = if let Verb::Apply(role) = verb {
        let receipt =
            tokio::time::timeout(std::time::Duration::from_secs(60), migrations.apply(&owner))
                .await
                .map_err(|_| "migration budget exceeded; run it again")??;
        if let Some(role) = role {
            migrations.grant(&owner, role).await?;
        }
        receipt
    } else {
        migrations.status(&owner).await?
    };
    println!("{receipt}");
    owner.close().await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    static STEPS: &[Migration] = &[
        Migration {
            version: 1,
            name: "one",
            sql: &[KIT_SQL],
        },
        Migration {
            version: 2,
            name: "two",
            sql: &["SELECT 1"],
        },
    ];
    #[test]
    fn steps_are_dense_and_schema_is_an_identifier() {
        assert_eq!(Migrations::new("p", STEPS, &[]).unwrap().current(), 2);
        assert!(Migrations::new("P;", STEPS, &[]).is_err());
        assert!(Migrations::new("p", &STEPS[1..], &[]).is_err());
        assert!(Migrations::new("p", &[], &[]).is_err());
    }

    #[test]
    fn pending_names_the_steps_after_the_version() {
        let migrations = Migrations::new("p", STEPS, &[]).unwrap();
        assert_eq!(migrations.pending(0), ["one", "two"]);
        assert_eq!(migrations.pending(1), ["two"]);
        assert!(migrations.pending(2).is_empty());
        assert!(migrations.pending(3).is_empty());
    }

    #[test]
    fn the_migrate_command_reads_its_verb() {
        let rest = |args: &[&str]| args.iter().map(|a| (*a).to_owned()).collect::<Vec<_>>();
        assert_eq!(verb(&rest(&["p", "migrate", "apply"])), Verb::Apply(None));
        assert_eq!(
            verb(&rest(&["p", "migrate", "apply", "plugin_poll_rt"])),
            Verb::Apply(Some("plugin_poll_rt"))
        );
        assert_eq!(verb(&rest(&["p", "migrate", "status"])), Verb::Status);
        assert_eq!(verb(&rest(&["p", "migrate"])), Verb::Help);
        assert_eq!(verb(&rest(&["p", "migrate", "status", "x"])), Verb::Help);
    }
}
