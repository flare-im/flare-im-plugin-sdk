//! The process wiring every member plugin repeats in `main.rs`: the runtime
//! host, the schema-checked pool, the host directory, shared state
//! publication, the event outbox and its sink, the background workers and the
//! bounded server. A plugin builds its repositories and handlers from a
//! started [`PluginProcess`], adds its own jobs and serves its service.
use crate::{
    boot::{self, BoxError, Release},
    commands, database,
    entity_state::{self, RuntimeStatePublication, StatePublication, StatePublisher},
    events::{EventsConfig, NatsEventSink},
    membership::{self, Directory, HostDirectory, Unavailable},
    migration::Migrations,
    outbox::{self, Outbox},
};
use flare_grpc_proto::capability::extension_plugin_service_server::ExtensionPluginService;
use flare_im_plugin_host::PluginRuntimeHost;
use serde_json::Value;
use sqlx::PgPool;
use std::{future::Future, sync::Arc, time::Duration};
use tokio::task::JoinHandle;

/// Commands and delivered events are kept a week.
pub const RETENTION_MS: i64 = 7 * 86_400_000;

/// What one plugin binary is: its release, configuration check, schema,
/// environment prefix (`<PREFIX>_DATABASE_URL`, `<PREFIX>_EVENTS_*`,
/// `<PREFIX>_LISTEN`), default listen address and event topology.
pub struct PluginSpec {
    /// Short name in logs: `poll`.
    pub name: &'static str,
    pub release: Release,
    pub validate: fn(&Value) -> Result<(), &'static str>,
    pub schema: &'static str,
    pub env_prefix: &'static str,
    pub default_listen: &'static str,
    pub event_stream: &'static str,
    pub event_subject_prefix: &'static str,
    pub event_source: &'static str,
    pub event_kinds: &'static [&'static str],
}

pub struct PluginProcess {
    pub runtime: PluginRuntimeHost,
    pub pool: PgPool,
    /// Membership, conversation type and group roles from Core's bridge;
    /// without it every member operation is rejected with
    /// `HOST_RESOURCE_UNAVAILABLE` while jobs and the console still run.
    pub directory: Arc<dyn Directory>,
    /// Flushes staged shared state right after a write; `None` without the
    /// runtime credential or the bridge (results still carry their states).
    pub publication: Option<Arc<dyn StatePublication>>,
    /// Writes outbox events only when a sink delivers them.
    pub outbox: Outbox,
    name: &'static str,
    env_prefix: &'static str,
    default_listen: &'static str,
    event_source: &'static str,
    publisher: Option<Arc<dyn StatePublisher>>,
    sink: Option<Arc<NatsEventSink>>,
    workers: Vec<JoinHandle<()>>,
}

impl PluginProcess {
    pub async fn start(
        spec: PluginSpec,
        migrations: &Migrations,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let PluginSpec {
            name,
            release,
            validate,
            schema,
            env_prefix,
            default_listen,
            event_stream,
            event_subject_prefix,
            event_source,
            event_kinds,
        } = spec;
        let runtime = boot::runtime_from_env(release, validate).await?;
        let pool = database::connect(
            &std::env::var(format!("{env_prefix}_DATABASE_URL"))?,
            database::PoolSettings::new(schema),
        )
        .await?;
        migrations.check(&pool).await?;
        let bridge = membership::bridge_from_env().await?;
        let directory: Arc<dyn Directory> = match &bridge {
            Some(client) => Arc::new(HostDirectory(client.clone())),
            None => {
                eprintln!("{name} host resource bridge not configured; members cannot use it");
                Arc::new(Unavailable)
            }
        };
        let publisher = entity_state::host_publisher(bridge, &runtime);
        if publisher.is_none() {
            eprintln!(
                "{name} runtime credential or bridge not configured; background and console changes stay unpublished"
            );
        }
        let events = EventsConfig::from_env(
            &format!("{env_prefix}_EVENTS"),
            event_stream,
            event_subject_prefix,
            event_source,
            event_kinds,
        )?;
        let sink = match &events {
            Some(config) => {
                Some(Arc::new(NatsEventSink::connect(config).await.map_err(
                    |_| format!("{name} event transport unavailable"),
                )?))
            }
            None => None,
        };
        let outbox = if sink.is_some() {
            Outbox::enabled()
        } else {
            Outbox::disabled()
        };
        let publication = publisher.clone().map(|publisher| {
            Arc::new(RuntimeStatePublication {
                pool: pool.clone(),
                publisher,
            }) as Arc<dyn StatePublication>
        });
        Ok(Self {
            runtime,
            pool,
            directory,
            publication,
            outbox,
            name,
            env_prefix,
            default_listen,
            event_source,
            publisher,
            sink,
            workers: Vec::new(),
        })
    }

    /// Run `task` every `period` while the runtime admits work.
    pub fn spawn_periodic<F, Fut>(&mut self, name: &'static str, period: Duration, task: F)
    where
        F: FnMut() -> Fut + Send + 'static,
        Fut: Future<Output = Result<(), BoxError>> + Send,
    {
        self.workers.push(boot::spawn_periodic(
            self.runtime.clone(),
            name,
            period,
            task,
        ));
    }

    /// A worker the plugin spawned itself; aborted when serving ends.
    pub fn spawn_worker(&mut self, worker: JoinHandle<()>) {
        self.workers.push(worker);
    }

    /// Serve `service` with the state publisher (safety net for every staged
    /// state, including those call results carried) and the event delivery
    /// worker running, until SIGINT/SIGTERM.
    pub async fn serve<S: ExtensionPluginService>(
        mut self,
        service: S,
    ) -> Result<(), Box<dyn std::error::Error>> {
        // Worker names live for the whole process.
        let name = self.name;
        let label = move |suffix: &str| -> &'static str {
            Box::leak(format!("{name} {suffix}").into_boxed_str())
        };
        if let Some(publisher) = self.publisher.take() {
            let pool = self.pool.clone();
            self.spawn_periodic(
                label("state publisher"),
                Duration::from_secs(1),
                move || {
                    let (pool, publisher) = (pool.clone(), publisher.clone());
                    async move {
                        entity_state::publish_due(&pool, publisher.as_ref(), 100).await?;
                        Ok::<(), BoxError>(())
                    }
                },
            );
        }
        if let Some(sink) = self.sink.take() {
            let pool = self.pool.clone();
            let source = self.event_source;
            let worker = uuid::Uuid::new_v4().to_string();
            self.spawn_periodic(label("events"), Duration::from_secs(2), move || {
                let (pool, sink, worker) = (pool.clone(), sink.clone(), worker.clone());
                async move {
                    outbox::dispatch(&pool, source, &worker, sink.as_ref(), 16).await?;
                    Ok::<(), BoxError>(())
                }
            });
        }
        let listen =
            boot::listen_from_env(&format!("{}_LISTEN", self.env_prefix), self.default_listen)?;
        let result = boot::serve(self.runtime.clone(), listen, service).await;
        for worker in self.workers {
            worker.abort();
        }
        result?;
        Ok(())
    }
}

/// Drop command records and delivered events older than [`RETENTION_MS`].
pub async fn prune_retained(pool: &PgPool) -> Result<(), BoxError> {
    let before = database::pool_now(pool).await? - RETENTION_MS;
    commands::prune(pool, before, 1000).await?;
    outbox::prune_delivered(pool, before, 1000).await?;
    Ok(())
}
