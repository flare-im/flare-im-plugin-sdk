//! `flare-plugin dev`: keeps a local process registered in an application flagged for development.
//! It polls `manifest.json`, because editors replace files in ways a watcher misses, and one small
//! file costs nothing to read. Core does the rest: it applies the release to the process, and drops
//! the plugin from the application when the process stops answering.
use std::fs;
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use flare_im_plugin_sdk_protocol::manifest::ClientPlatform;
use flare_im_plugin_sdk_protocol::package::MANIFEST_ENTRY;
use flare_im_plugin_sdk_protocol::ui::{
    ClientUiDescriptor, Selected, UI_VOCABULARY_VERSION, base_vocabulary, engine_vocabulary,
};
use reqwest::blocking::Client;
use reqwest::header::CONTENT_TYPE;
use serde_json::{Map, Value, json};

use crate::check::preview_problems;
use crate::publish::percent_encoded;
use crate::source::{self, PluginSource};

const DEV_PATH: &str = "/api/v1/admin/plugin-registry/dev";
const AUDIT_REASON: &str = "flare-plugin dev";
const POLL: Duration = Duration::from_secs(1);
const RETRY: Duration = Duration::from_secs(5);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

pub struct Options {
    pub dir: PathBuf,
    pub app: String,
    pub url: String,
    pub token: String,
    pub process: String,
    pub deployment_id: Option<String>,
    pub config: Option<PathBuf>,
    /// The UI vocabulary version the preview renders with: 1 (before client descriptors) or
    /// [`UI_VOCABULARY_VERSION`].
    pub vocabulary: u32,
}

enum Failure {
    /// The same input fails the same way: wait for an edit.
    Refused(anyhow::Error),
    /// The network or Core: try again.
    Transient(anyhow::Error),
}

/// What has been tried, by the bytes of the inputs.
#[derive(Default)]
struct Watch {
    registered: Option<Vec<u8>>,
    refused: Option<Vec<u8>>,
    retry_at: Option<Instant>,
}

impl Watch {
    fn due(&self, seen: &[u8], now: Instant) -> bool {
        self.registered.as_deref() != Some(seen)
            && self.refused.as_deref() != Some(seen)
            && self.retry_at.is_none_or(|at| now >= at)
    }

    fn succeeded(&mut self, seen: Vec<u8>) {
        *self = Self {
            registered: Some(seen),
            ..Self::default()
        };
    }

    fn was_refused(&mut self, seen: Vec<u8>) {
        self.refused = Some(seen);
        self.retry_at = None;
    }

    fn retry_later(&mut self, now: Instant) {
        self.retry_at = Some(now + RETRY);
    }
}

/// Runs until the command is interrupted. A refusal of the first registration ends it: a wrong
/// token or an application that is not flagged will not fix itself.
pub fn run(options: &Options) -> Result<()> {
    let client = Client::builder().timeout(REQUEST_TIMEOUT).build()?;
    let mut watch = Watch::default();
    let mut started = false;
    loop {
        // An editor can leave the file missing for a moment. Only the start needs it to be there.
        match inputs(options) {
            Ok(seen) if watch.due(&seen, Instant::now()) => match register(&client, options) {
                Ok(line) => {
                    println!("{line}");
                    match preview_text(options) {
                        Ok(text) => print!("{text}"),
                        Err(error) => eprintln!("{error:#}"),
                    }
                    watch.succeeded(seen);
                    started = true;
                }
                Err(Failure::Refused(error)) if !started => return Err(error),
                Err(Failure::Refused(error)) => {
                    eprintln!("{error:#}\nThe last registration stays; waiting for an edit.");
                    watch.was_refused(seen);
                }
                Err(Failure::Transient(error)) => {
                    eprintln!("{error:#}\nRetrying.");
                    watch.retry_later(Instant::now());
                }
            },
            Ok(_) => {}
            Err(error) if !started => return Err(error),
            Err(_) => {}
        }
        sleep(POLL);
    }
}

/// The build a preview client reports: above every `minClient` floor, so a floor never hides a
/// presentation from the preview.
const PREVIEW_BUILD: u64 = i64::MAX as u64;

fn preview_text(options: &Options) -> Result<String> {
    preview_report(&source::load(&options.dir)?, options.vocabulary)
}

/// What a client on UI vocabulary `vocabulary` gets of each contribution, selected the way Core
/// selects (first variant the client satisfies, else the upgrade placeholder), and whether the
/// contribution's `preview` sample renders that presentation. The preview client is a
/// declarative one: no web bundle runtime, so bundle variants are skipped as on a client without.
pub fn preview_report(source: &PluginSource, vocabulary: u32) -> Result<String> {
    let vocab = match vocabulary {
        1 => base_vocabulary(),
        UI_VOCABULARY_VERSION => engine_vocabulary(),
        other => bail!("no UI vocabulary version {other}: expected 1 or {UI_VOCABULARY_VERSION}"),
    };
    let extensions = &source.manifest.client_extensions;
    let platform = extensions
        .platforms
        .first()
        .copied()
        .unwrap_or(ClientPlatform::Web);
    let descriptor = ClientUiDescriptor::new(&vocab, platform, PREVIEW_BUILD, "dev", None);
    let mut text = format!("preview with UI vocabulary {vocabulary}:\n");
    for contribution in &extensions.contributions {
        let selected = contribution.select(&descriptor);
        let outcome = selected.outcome();
        let line = match &selected {
            Selected::Upgrade(placeholder) => {
                let floor = placeholder.upgrade.as_ref().and_then(|u| u.min_build);
                match floor {
                    Some(build) => format!("upgrade placeholder (minBuild {build})"),
                    None => "upgrade placeholder".to_owned(),
                }
            }
            Selected::Unsupported(_) => {
                "unsupported on this platform (a native capability the host withholds)".to_owned()
            }
            Selected::Variant {
                contribution: chosen,
                ..
            } => {
                let name = chosen.variant.as_deref().unwrap_or("(only)");
                let problems = contribution
                    .preview
                    .as_ref()
                    .map(|preview| preview_problems(chosen, preview));
                match problems {
                    None => format!("variant {name} ({outcome}), no preview to render"),
                    Some(problems) if problems.is_empty() => {
                        format!("variant {name} ({outcome}), preview renders")
                    }
                    Some(problems) => {
                        format!(
                            "variant {name} ({outcome}), preview fails: {}",
                            problems.join("; ")
                        )
                    }
                }
            }
        };
        text.push_str(&format!("  {}: {line}\n", contribution.id));
    }
    Ok(text)
}

fn inputs(options: &Options) -> Result<Vec<u8>> {
    let path = options.dir.join(MANIFEST_ENTRY);
    let mut seen = fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
    if let Some(config) = &options.config {
        seen.extend(fs::read(config).with_context(|| format!("reading {}", config.display()))?);
    }
    Ok(seen)
}

fn configuration(path: Option<&Path>) -> Result<Value> {
    let Some(path) = path else {
        return Ok(Value::Object(Map::new()));
    };
    let bytes = fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    let value: Value = serde_json::from_slice(&bytes)
        .with_context(|| format!("{} is not JSON", path.display()))?;
    if !value.is_object() {
        bail!("{} must hold a JSON object", path.display());
    }
    Ok(value)
}

/// `manifest.json` goes as it is on disk: Core must compute the digest the local process computes,
/// so the asset table is not filled in as `pack` does.
fn request_body(options: &Options) -> Result<Value> {
    let source = source::load(&options.dir)?;
    let deployment_id = options
        .deployment_id
        .clone()
        .unwrap_or_else(|| format!("dev-{}", source.manifest.plugin_id));
    Ok(json!({
        "app_id": options.app,
        "manifest_json": String::from_utf8(source.manifest_json)
            .context("manifest.json is not UTF-8")?,
        "deployment_id": deployment_id,
        "grpc_authority": options.process,
        "configuration": configuration(options.config.as_deref())?,
    }))
}

fn register(client: &Client, options: &Options) -> Result<String, Failure> {
    let body = request_body(options)
        .and_then(|body| Ok(serde_json::to_vec(&body)?))
        .map_err(Failure::Refused)?;
    let endpoint = format!("{}{DEV_PATH}", options.url.trim_end_matches('/'));
    let response = client
        .post(&endpoint)
        .bearer_auth(&options.token)
        .header("idempotency-key", uuid::Uuid::new_v4().to_string())
        .header("x-audit-reason", percent_encoded(AUDIT_REASON))
        .header(CONTENT_TYPE, "application/json")
        .body(body)
        .send()
        .map_err(|error| Failure::Transient(anyhow!("reaching {endpoint}: {error}")))?;
    let status = response.status();
    let text = response
        .text()
        .map_err(|error| Failure::Transient(anyhow!("reading the answer: {error}")))?;
    if status.is_client_error() {
        return Err(Failure::Refused(anyhow!(
            "{endpoint} answered {status}: {text}"
        )));
    }
    if !status.is_success() {
        return Err(Failure::Transient(anyhow!(
            "{endpoint} answered {status}: {text}"
        )));
    }
    let reply: Value = serde_json::from_str(&text)
        .map_err(|error| Failure::Transient(anyhow!("reading the answer: {error}")))?;
    summary(&reply["data"], &options.app, &options.process).map_err(Failure::Transient)
}

fn summary(data: &Value, app: &str, process: &str) -> Result<String> {
    let text = |key: &str| {
        data[key]
            .as_str()
            .with_context(|| format!("registration response missing {key}"))
    };
    let verb = if data["changed"].as_bool().unwrap_or(true) {
        "registered"
    } else {
        "unchanged:"
    };
    Ok(format!(
        "{verb} {} {} ({}) in application {app}, deployment {} at {process}",
        text("plugin_id")?,
        text("plugin_version")?,
        text("manifest_digest")?,
        text("deployment_id")?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_edit_is_tried_again_after_a_refusal() {
        let now = Instant::now();
        let mut watch = Watch::default();
        assert!(watch.due(b"a", now));
        watch.succeeded(b"a".to_vec());
        assert!(!watch.due(b"a", now));
        assert!(watch.due(b"b", now));
        watch.was_refused(b"b".to_vec());
        assert!(!watch.due(b"b", now));
        assert!(watch.due(b"c", now));
        // Back to what is registered: nothing to do.
        assert!(!watch.due(b"a", now));
    }

    #[test]
    fn a_failed_call_is_retried_after_a_pause() {
        let now = Instant::now();
        let mut watch = Watch::default();
        watch.retry_later(now);
        assert!(!watch.due(b"a", now));
        assert!(watch.due(b"a", now + RETRY));
        watch.succeeded(b"a".to_vec());
        assert!(watch.retry_at.is_none());
    }

    #[test]
    fn a_configuration_file_holds_an_object() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        assert_eq!(configuration(None).unwrap(), json!({}));
        fs::write(&path, "[]").unwrap();
        assert!(configuration(Some(&path)).is_err());
        fs::write(&path, r#"{"a":1}"#).unwrap();
        assert_eq!(configuration(Some(&path)).unwrap(), json!({"a":1}));
    }

    #[test]
    fn the_summary_says_whether_anything_changed() {
        let data = json!({
            "plugin_id": "acme.poll",
            "plugin_version": "1.0.0",
            "manifest_digest": "sha256:x",
            "deployment_id": "dev-acme.poll",
            "changed": false,
        });
        assert_eq!(
            summary(&data, "201", "http://127.0.0.1:7900").unwrap(),
            "unchanged: acme.poll 1.0.0 (sha256:x) in application 201, \
             deployment dev-acme.poll at http://127.0.0.1:7900"
        );
        assert!(summary(&json!({"pluginId": "acme.poll"}), "201", "").is_err());
    }

    fn scaffolded_source() -> (tempfile::TempDir, PluginSource) {
        let parent = tempfile::tempdir().unwrap();
        let dir = crate::scaffold::plugin(parent.path(), "acme.poll").unwrap();
        let source = source::load(&dir).unwrap();
        (parent, source)
    }

    #[test]
    fn the_preview_names_the_vocabulary_and_refuses_an_unknown_one() {
        let (_dir, source) = scaffolded_source();
        let text = preview_report(&source, 1).unwrap();
        assert!(
            text.starts_with("preview with UI vocabulary 1:\n"),
            "{text}"
        );
        assert!(preview_report(&source, 99).is_err());
    }

    #[test]
    fn a_variant_beyond_the_chosen_vocabulary_falls_back_in_the_preview() {
        let parent = tempfile::tempdir().unwrap();
        let dir = crate::scaffold::plugin(parent.path(), "acme.poll").unwrap();
        let path = dir.join("manifest.json");
        let mut manifest: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        let stats = json!({"title": "Notice", "blocks": [{"kind": "stats", "items": [
            {"label": "A", "valuePath": "/visits"}, {"label": "B", "valuePath": "/visits"}]}]});
        manifest["clientExtensions"]["contributions"] = json!([{
            "id": "acme.poll.card",
            "kind": "message-content",
            "entityPath": "/noticeId",
            "requiredPermissions": ["acme.poll.publish"],
            "schemaVersion": 1,
            "schema": {"title": "Notice", "blocks": [{"kind": "text", "path": "/title"}]},
            "preview": {"noticeId": "n1", "title": "Hello", "visits": 3},
            "variants": [
                {"id": "stats", "requires": {"blocks": ["stats"]}, "schema": stats},
                {"id": "basic"}
            ]
        }]);
        fs::write(&path, serde_json::to_vec_pretty(&manifest).unwrap()).unwrap();
        let source = source::load(&dir).unwrap();
        let old = preview_report(&source, 1).unwrap();
        assert!(
            old.contains("variant basic (fallback), preview renders"),
            "{old}"
        );
        let new = preview_report(&source, UI_VOCABULARY_VERSION).unwrap();
        assert!(
            new.contains("variant stats (variant), preview renders"),
            "{new}"
        );
    }
}
