//! Runtime host wiring: verified manifest and application state from the operator
//! settings, the release check, bounded serving and background workers.
use flare_im_core_protocol_grpc::capability::{
    extension_plugin_service_server::{ExtensionPluginService, ExtensionPluginServiceServer},
    plugin_runtime_service_server::PluginRuntimeServiceServer,
};
use flare_im_plugin_runtime::{HostSettings, PluginGrpcListener, PluginRuntimeHost};
use serde_json::Value;
use std::{collections::BTreeSet, future::Future, sync::Arc, time::Duration};

pub type BoxError = Box<dyn std::error::Error + Send + Sync>;

/// What this binary implements. The signed manifest must match it exactly.
#[derive(Debug, Clone, Copy)]
pub struct Release {
    pub plugin_id: &'static str,
    pub version: &'static str,
    pub operations: &'static [&'static str],
}

/// The deployment's runtime host from its [`HostSettings`] (signed manifest, publisher trust,
/// deployment, call keys, application state database and the optional runtime credential).
/// Application configurations are checked with `validate` before they are accepted.
pub async fn runtime(
    settings: &HostSettings,
    release: Release,
    validate: fn(&Value) -> Result<(), &'static str>,
) -> Result<PluginRuntimeHost, Box<dyn std::error::Error>> {
    let runtime = PluginRuntimeHost::from_settings(
        settings,
        Arc::new(move |value| validate(value).map_err(tonic::Status::invalid_argument)),
    )
    .await?;
    ensure_release(&runtime, release)?;
    Ok(runtime)
}

/// The signed manifest names this plugin and version and declares exactly
/// the operations this binary dispatches.
pub fn ensure_release(
    runtime: &PluginRuntimeHost,
    release: Release,
) -> Result<(), Box<dyn std::error::Error>> {
    let manifest = runtime.manifest();
    if manifest.plugin_id != release.plugin_id {
        return Err("plugin manifest identity mismatch".into());
    }
    if manifest.version != release.version {
        return Err("plugin release version mismatch".into());
    }
    let declared: BTreeSet<String> = release.operations.iter().map(|s| s.to_string()).collect();
    if manifest.operation_ids() != declared {
        return Err("plugin manifest operations mismatch".into());
    }
    Ok(())
}

/// Serve the runtime control service and the business service on one
/// listener until SIGINT/SIGTERM, then drain within 30 seconds.
pub async fn serve<S: ExtensionPluginService>(
    runtime: PluginRuntimeHost,
    listener: PluginGrpcListener,
    service: S,
) -> Result<(), flare_im_plugin_runtime::ServeError> {
    let (server, listen) = listener.into_parts();
    flare_im_plugin_runtime::serve_bounded(runtime.clone(), Duration::from_secs(30), |stop| {
        server
            .timeout(Duration::from_secs(30))
            .concurrency_limit_per_connection(64)
            .max_concurrent_streams(Some(64))
            .add_service(PluginRuntimeServiceServer::new(runtime.clone()))
            .add_service(ExtensionPluginServiceServer::new(service))
            .serve_with_shutdown(listen, async move {
                let _ = stop.await;
            })
    })
    .await
}

/// Run `task` every `period` while the runtime admits work. Each run holds a
/// process admission, so draining waits for it; a failed run is logged and
/// retried on the next tick. A round refused because the runtime is at its
/// in-flight limit is skipped; only draining (or an unavailable runtime) ends
/// the worker.
pub fn spawn_periodic<F, Fut>(
    runtime: PluginRuntimeHost,
    name: &'static str,
    period: Duration,
    mut task: F,
) -> tokio::task::JoinHandle<()>
where
    F: FnMut() -> Fut + Send + 'static,
    Fut: Future<Output = Result<(), BoxError>> + Send,
{
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(period);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            interval.tick().await;
            let _work = match runtime.admit_work() {
                Ok(work) => work,
                Err(status) if !worker_stops_on(&status) => {
                    eprintln!(
                        "plugin background work {name} skipped this round: {}",
                        status.message()
                    );
                    continue;
                }
                Err(_) => break,
            };
            if let Err(error) = task().await {
                eprintln!("plugin background work {name} failed: {error}");
            }
        }
    })
}

/// Whether an admission refusal ends a periodic worker. The in-flight limit
/// (`RESOURCE_EXHAUSTED`) is transient: the worker skips the round. Draining
/// and an unavailable runtime (`UNAVAILABLE`) end it.
fn worker_stops_on(status: &tonic::Status) -> bool {
    status.code() != tonic::Code::ResourceExhausted
}

#[cfg(test)]
mod tests {
    use super::worker_stops_on;
    use tonic::Status;

    #[test]
    fn a_full_runtime_skips_the_round_and_draining_stops_the_worker() {
        assert!(!worker_stops_on(&Status::resource_exhausted(
            "plugin concurrency limit"
        )));
        assert!(worker_stops_on(&Status::unavailable("plugin draining")));
        assert!(worker_stops_on(&Status::unavailable("runtime unavailable")));
    }
}
