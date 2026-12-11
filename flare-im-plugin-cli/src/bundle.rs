//! `flare-plugin bundle build | verify | pack`: web bundles (`.fwb`) from a build directory.
//!
//! The archive is always written by the protocol's `write_archive` and checked by its
//! `unpack_archive` / `check_archive`, so what passes here passes the platform's read-back.
//! `pack` writes the digest, size and journeys into the plugin manifest's `clientExtensions.webBundles`
//! entry; `flare-plugin pack` then signs that manifest.
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, anyhow, bail};
use flare_im_plugin_sdk_protocol::bundle::{
    BUNDLE_MANIFEST_ENTRY, BundleManifest, BundleWarning, WEB_BUNDLE_EXTENSION, check_archive,
    check_entry_html, scan_script, sha256_hex, unpack_archive, write_archive,
};
use flare_im_plugin_sdk_protocol::package::MANIFEST_ENTRY;
use serde_json::Value;

use crate::source;

/// A bundle written from a build directory.
pub struct Built {
    pub manifest: BundleManifest,
    pub bytes: Vec<u8>,
    pub sha256: String,
}

/// What `verify` found.
pub struct Verified {
    pub id: String,
    pub sha256: String,
    pub size: u64,
    pub files: usize,
    pub unpacked_size: u64,
    pub warnings: Vec<BundleWarning>,
    /// Checked against a plugin manifest whose declaration does not carry this digest yet.
    pub stale_declaration: bool,
    pub checked_against_plugin: bool,
}

impl Verified {
    pub fn report(&self) -> String {
        let mut out = format!(
            "bundle {}: {} files, {} bytes unpacked, {} bytes packed\nsha256 {}\n",
            self.id, self.files, self.unpacked_size, self.size, self.sha256
        );
        if !self.checked_against_plugin {
            out.push_str("not checked against a plugin manifest (pass --plugin for operations and capabilities)\n");
        }
        if self.stale_declaration {
            out.push_str(
                "the manifest declares another digest or size: run `flare-plugin bundle pack`\n",
            );
        }
        for warning in &self.warnings {
            let code = serde_json::to_value(warning.code)
                .ok()
                .and_then(|v| v.as_str().map(str::to_owned))
                .unwrap_or_default();
            out.push_str(&format!(
                "warning {}: {code} (the CSP refuses it at run time)\n",
                warning.path
            ));
        }
        out
    }
}

/// Bundle files by bundle path.
type BundleFiles = BTreeMap<String, Vec<u8>>;

/// Every file under `dir` by bundle path. `bundle.json` is returned separately. Only `.DS_Store`
/// is skipped; anything else the protocol refuses (hidden files, uppercase, `.map`) fails.
fn read_dir(dir: &Path) -> Result<(Vec<u8>, BundleFiles)> {
    fn walk(dir: &Path, prefix: &str, files: &mut BTreeMap<String, Vec<u8>>) -> Result<()> {
        for entry in fs::read_dir(dir).with_context(|| format!("reading {}", dir.display()))? {
            let entry = entry?;
            let name = entry.file_name();
            let Some(name) = name.to_str() else {
                bail!("{} has a file name that is not UTF-8", dir.display());
            };
            if name == ".DS_Store" {
                continue;
            }
            let path = if prefix.is_empty() {
                name.to_owned()
            } else {
                format!("{prefix}/{name}")
            };
            let kind = entry.file_type()?;
            if kind.is_dir() {
                walk(&entry.path(), &path, files)?;
            } else if kind.is_file() {
                files.insert(path, fs::read(entry.path())?);
            } else {
                bail!("{path}: bundle files are plain files");
            }
        }
        Ok(())
    }
    let mut files = BTreeMap::new();
    walk(dir, "", &mut files)?;
    let manifest = files.remove(BUNDLE_MANIFEST_ENTRY).ok_or_else(|| {
        anyhow!(
            "{} has no {BUNDLE_MANIFEST_ENTRY}: build with the @flareim/plugin-sdk-web Vite preset",
            dir.display()
        )
    })?;
    Ok((manifest, files))
}

/// The archive of a build directory.
pub fn archive(dir: &Path) -> Result<Built> {
    let (manifest_json, files) = read_dir(dir)?;
    let manifest = BundleManifest::from_json(&manifest_json)
        .map_err(|e| anyhow!("{}: {e} ({})", BUNDLE_MANIFEST_ENTRY, e.code()))?;
    let bytes = write_archive(&manifest, &files).map_err(|e| anyhow!("{e} ({})", e.code()))?;
    let sha256 = sha256_hex(&bytes);
    Ok(Built {
        manifest,
        bytes,
        sha256,
    })
}

/// Checks a build directory or a `.fwb` file: the structure, the entry document and the scripts,
/// and with `plugin` the operations, capabilities and journeys against its manifest (`check_archive`).
pub fn verify(path: &Path, plugin: Option<&Path>) -> Result<Verified> {
    let source = plugin.map(source::load).transpose()?;
    verify_with(path, source.as_ref())
}

/// [`verify`] against a manifest already loaded, such as a layered plugin's `sdk/` template.
pub fn verify_with(path: &Path, plugin: Option<&source::PluginSource>) -> Result<Verified> {
    let bytes = if path.is_dir() {
        archive(path)?.bytes
    } else {
        fs::read(path).with_context(|| format!("reading {}", path.display()))?
    };
    let sha256 = sha256_hex(&bytes);
    let size = bytes.len() as u64;
    let unpacked =
        unpack_archive(&bytes, &sha256, size).map_err(|e| anyhow!("{e} ({})", e.code()))?;
    let id = unpacked.manifest.id.clone();
    if let Some(source) = plugin {
        let declared = source
            .manifest
            .client_extensions
            .web_bundle(&id)
            .ok_or_else(|| {
                anyhow!("the plugin manifest declares no web bundle `{id}` in clientExtensions.webBundles")
            })?;
        let stale_declaration = declared.sha256 != sha256 || declared.size != size;
        let mut current = declared.clone();
        current.sha256 = sha256.clone();
        current.size = size;
        let index = check_archive(&bytes, &current, &source.manifest)
            .map_err(|e| anyhow!("{e} ({})", e.code()))?;
        return Ok(Verified {
            id,
            sha256,
            size,
            files: index.files.len(),
            unpacked_size: index.unpacked_size,
            warnings: index.warnings,
            stale_declaration,
            checked_against_plugin: true,
        });
    }
    let entry = &unpacked.files[&unpacked.manifest.entry];
    check_entry_html(entry)
        .map_err(|v| anyhow!("entry document refused: {v:?} (unsafe_entry_html)"))?;
    let warnings = unpacked
        .files
        .iter()
        .filter(|(path, _)| path.ends_with(".js"))
        .flat_map(|(path, content)| {
            scan_script(&String::from_utf8_lossy(content))
                .into_iter()
                .map(|code| BundleWarning {
                    path: path.clone(),
                    code,
                })
        })
        .collect();
    Ok(Verified {
        id,
        sha256,
        size,
        files: unpacked.index.len(),
        unpacked_size: unpacked.unpacked_size,
        warnings,
        stale_declaration: false,
        checked_against_plugin: false,
    })
}

/// Updates the signed declaration from the verified build while preserving other manifest JSON.
fn with_bundle(manifest_json: &[u8], built: &Built) -> Result<Option<Vec<u8>>> {
    let id = built.manifest.id.as_str();
    let sha256 = built.sha256.as_str();
    let size = built.bytes.len() as u64;
    let mut manifest: Value = serde_json::from_slice(manifest_json)?;
    let decls = manifest
        .pointer_mut("/clientExtensions/webBundles")
        .and_then(Value::as_array_mut)
        .ok_or_else(|| anyhow!("the plugin manifest has no clientExtensions.webBundles"))?;
    let decl = decls
        .iter_mut()
        .filter_map(Value::as_object_mut)
        .find(|decl| decl.get("id").and_then(Value::as_str) == Some(id))
        .ok_or_else(|| {
            anyhow!(
                "the plugin manifest declares no web bundle `{id}`: add {{\"id\": \"{id}\", \"sha256\": \"{}\", \"size\": 1, \"bridge\": 1}} to clientExtensions.webBundles",
                "0".repeat(64)
            )
        })?;
    let mut changed = decl.get("sha256").and_then(Value::as_str) != Some(sha256)
        || decl.get("size").and_then(Value::as_u64) != Some(size);
    decl.insert("sha256".into(), Value::String(sha256.to_owned()));
    decl.insert("size".into(), Value::from(size));
    for (key, values) in [
        ("flows", serde_json::to_value(&built.manifest.flows)?),
        ("uploads", serde_json::to_value(&built.manifest.uploads)?),
    ] {
        let value = values
            .as_array()
            .filter(|items| !items.is_empty())
            .map(|_| &values);
        if decl.get(key) != value {
            changed = true;
            if let Some(value) = value {
                decl.insert(key.into(), value.clone());
            } else {
                decl.remove(key);
            }
        }
    }
    if !changed {
        return Ok(None);
    }
    let mut bytes = serde_json::to_vec_pretty(&manifest)?;
    bytes.push(b'\n');
    Ok(Some(bytes))
}

/// Checks the build against the updated plugin manifest, then writes its `.fwb` and
/// records its digest, size and journey references. Sign afterwards with `flare-plugin pack`.
pub fn pack(dist: &Path, plugin: &Path, out: Option<&Path>) -> Result<PathBuf> {
    let built = archive(dist)?;
    let manifest_path = plugin.join(MANIFEST_ENTRY);
    let manifest_json =
        fs::read(&manifest_path).with_context(|| format!("reading {}", manifest_path.display()))?;
    let updated = with_bundle(&manifest_json, &built)?;
    let write_manifest = updated.is_some();
    let source = source::load_with_manifest(plugin, updated.unwrap_or(manifest_json))?;
    let manifest = &source.manifest;
    let decl = manifest
        .client_extensions
        .web_bundle(&built.manifest.id)
        .ok_or_else(|| anyhow!("web bundle `{}` is not declared", built.manifest.id))?;
    check_archive(&built.bytes, decl, manifest).map_err(|e| anyhow!("{e} ({})", e.code()))?;
    let path = out.map(Path::to_path_buf).unwrap_or_else(|| {
        PathBuf::from(format!(
            "{}-{}-{}.{WEB_BUNDLE_EXTENSION}",
            manifest.plugin_id, manifest.version, built.manifest.id
        ))
    });
    fs::write(&path, &built.bytes).with_context(|| format!("writing {}", path.display()))?;
    if write_manifest {
        fs::write(&manifest_path, source.manifest_json)
            .with_context(|| format!("writing {}", manifest_path.display()))?;
    }
    Ok(path)
}

/// Runs the project's build in `web_dir` (default `npm run build`), then verifies `out_dir`.
pub fn build(
    web_dir: &Path,
    command: &str,
    out_dir: &Path,
    plugin: Option<&Path>,
) -> Result<Verified> {
    let status = if cfg!(windows) {
        Command::new("cmd")
            .args(["/C", command])
            .current_dir(web_dir)
            .status()
    } else {
        Command::new("sh")
            .args(["-c", command])
            .current_dir(web_dir)
            .status()
    }
    .with_context(|| format!("running `{command}` in {}", web_dir.display()))?;
    if !status.success() {
        bail!("`{command}` failed in {}", web_dir.display());
    }
    verify(&web_dir.join(out_dir), plugin)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scaffold;
    use serde_json::json;

    const INDEX: &str = r#"<!doctype html><html><head><meta charset="utf-8">
<script type="module" crossorigin src="./assets/index-1a2b3c.js"></script>
<link rel="stylesheet" crossorigin href="./assets/index-4d5e6f.css"></head><body><div id="app"></div></body></html>"#;

    fn dist(dir: &Path, extra: &[(&str, &str)]) -> PathBuf {
        let dist = dir.join("dist");
        let files = [
            ("index.html", INDEX),
            ("assets/index-1a2b3c.js", "console.log(1)"),
            ("assets/index-4d5e6f.css", "body{margin:0}"),
            (
                "bundle.json",
                r#"{"id":"dashboard","bridge":1,"permissions":["plugin.http"],"operations":["acme.poll.dash"],"locales":["en"]}"#,
            ),
        ];
        for (path, content) in files.iter().chain(extra) {
            let path = dist.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, content).unwrap();
        }
        dist
    }

    /// A scaffolded plugin with a query operation and a page whose first variant opens `dashboard`.
    fn plugin(parent: &Path) -> PathBuf {
        let dir = scaffold::plugin(parent, "acme.poll").unwrap();
        let path = dir.join(MANIFEST_ENTRY);
        let mut manifest: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        manifest["capabilities"][0]["operations"]
            .as_array_mut()
            .unwrap()
            .push(json!({
                "id": "dash", "idempotent": true, "inputSchema": {"type": "object"},
                "outputSchema": {"type": "object"}, "permissionIds": ["acme.poll.publish"],
                "timeoutMs": 5000, "http":{"method":"GET","path":"/dash"}
            }));
        manifest["clientExtensions"]["contributions"] = json!([{
            "kind": "page", "id": "acme.poll.dashboard", "schemaVersion": 1,
            "requiredPermissions": ["acme.poll.publish"], "schema": {"title": "Dashboard"},
            "variants": [
                {"id": "bundle", "requires": {"bundle": {"id": "dashboard", "bridge": 1}},
                 "bundle": {"id": "dashboard", "route": "/"}},
                {"id": "basic"}
            ]
        }]);
        manifest["clientExtensions"]["webBundles"] =
            json!([{"id": "dashboard", "sha256": "0".repeat(64), "size": 1, "bridge": 1}]);
        fs::write(&path, serde_json::to_vec_pretty(&manifest).unwrap()).unwrap();
        dir
    }

    #[test]
    fn the_same_build_gives_the_same_archive() {
        let temp = tempfile::tempdir().unwrap();
        let dist = dist(temp.path(), &[]);
        let first = archive(&dist).unwrap();
        let second = archive(&dist).unwrap();
        assert_eq!(first.bytes, second.bytes);
        assert_eq!(first.sha256, sha256_hex(&second.bytes));
        assert_eq!(first.manifest.id, "dashboard");
    }

    #[test]
    fn verify_without_a_plugin_checks_structure_and_entry() {
        let temp = tempfile::tempdir().unwrap();
        let dist = dist(temp.path(), &[("assets/eval-9z.js", "eval('1')")]);
        let verified = verify(&dist, None).unwrap();
        assert_eq!(verified.files, 5);
        assert!(!verified.checked_against_plugin);
        assert_eq!(verified.warnings.len(), 1);
        assert_eq!(verified.warnings[0].path, "assets/eval-9z.js");
    }

    #[test]
    fn uppercase_hidden_and_unlisted_files_are_refused() {
        for (path, content) in [
            ("assets/Index-1a.js", "1"),
            ("assets/.hidden.js", "1"),
            ("assets/index-1a.js.map", "{}"),
            ("assets/index-1a.mjs", "1"),
            ("assets/module.wasm", "1"),
            ("other.html", "<p></p>"),
        ] {
            let temp = tempfile::tempdir().unwrap();
            let dist = dist(temp.path(), &[(path, content)]);
            assert!(archive(&dist).is_err(), "{path} must be refused");
        }
    }

    #[test]
    fn an_inline_script_in_the_entry_is_refused() {
        let temp = tempfile::tempdir().unwrap();
        let dist = dist(temp.path(), &[]);
        fs::write(
            dist.join("index.html"),
            "<!doctype html><html><body><script>alert(1)</script></body></html>",
        )
        .unwrap();
        assert!(verify(&dist, None).is_err());
    }

    #[test]
    fn a_missing_bundle_json_is_reported() {
        let temp = tempfile::tempdir().unwrap();
        let dist = dist(temp.path(), &[]);
        fs::remove_file(dist.join("bundle.json")).unwrap();
        let error = archive(&dist).err().unwrap().to_string();
        assert!(error.contains("bundle.json"), "{error}");
    }

    #[test]
    fn pack_writes_the_digest_into_the_manifest_and_passes_check_archive() {
        let temp = tempfile::tempdir().unwrap();
        let dist = dist(temp.path(), &[]);
        let plugin = plugin(temp.path());
        let out = temp.path().join("dashboard.fwb");
        pack(&dist, &plugin, Some(&out)).unwrap();
        let bytes = fs::read(&out).unwrap();
        let source = source::load(&plugin).unwrap();
        let decl = source
            .manifest
            .client_extensions
            .web_bundle("dashboard")
            .unwrap();
        assert_eq!(decl.sha256, sha256_hex(&bytes));
        assert_eq!(decl.size, bytes.len() as u64);
        check_archive(&bytes, decl, &source.manifest).unwrap();
        let verified = verify(&out, Some(&plugin)).unwrap();
        assert!(verified.checked_against_plugin && !verified.stale_declaration);
        // Packing again changes nothing.
        let manifest = fs::read(plugin.join(MANIFEST_ENTRY)).unwrap();
        pack(&dist, &plugin, Some(&out)).unwrap();
        assert_eq!(fs::read(plugin.join(MANIFEST_ENTRY)).unwrap(), manifest);
    }

    #[test]
    fn verify_reports_a_stale_declaration() {
        let temp = tempfile::tempdir().unwrap();
        let dist = dist(temp.path(), &[]);
        let plugin = plugin(temp.path());
        let verified = verify(&dist, Some(&plugin)).unwrap();
        assert!(verified.stale_declaration);
    }

    #[test]
    fn an_operation_the_manifest_does_not_declare_is_refused() {
        let temp = tempfile::tempdir().unwrap();
        let dist = dist(temp.path(), &[]);
        fs::write(
            dist.join("bundle.json"),
            r#"{"id":"dashboard","bridge":1,"permissions":["plugin.http"],"operations":["acme.poll.missing"]}"#,
        )
        .unwrap();
        let plugin = plugin(temp.path());
        let error = verify(&dist, Some(&plugin)).err().unwrap().to_string();
        assert!(error.contains("undeclared_operation"), "{error}");
    }

    #[test]
    fn verify_with_plugin_accepts_sealed_operations_and_rejects_outside_flow_references() {
        let temp = tempfile::tempdir().unwrap();
        let dir = plugin(temp.path());
        let path = dir.join(MANIFEST_ENTRY);
        let mut manifest: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        let mut command = manifest["capabilities"][0]["operations"][0].clone();
        command["id"] = json!("verify");
        command["http"]["path"] = json!("/verify");
        command["inputSchema"] = json!({"type":"object","properties":{"code":{"type":"string"}}});
        command["sealed"] =
            json!({"field":"code","kind":"pin","prompt":"Enter your code to verify"});
        manifest["capabilities"][0]["operations"]
            .as_array_mut()
            .unwrap()
            .push(command);
        manifest["features"][0]["gates"]["operations"]
            .as_array_mut()
            .unwrap()
            .push(json!("acme.poll.verify"));
        manifest["dependencyChoices"] = json!([{
            "alias": "choice", "oneOf": [
                {"pluginId":"plugin.first","versionRange":"^1"},
                {"pluginId":"plugin.second","versionRange":"^1"}
            ]
        }]);
        let flows = json!([{"pluginId":"@choice","flow":"flow.pay"}]);
        manifest["clientExtensions"]["webBundles"][0]["flows"] = flows.clone();
        fs::write(path, serde_json::to_vec(&manifest).unwrap()).unwrap();
        let dist = dist(temp.path(), &[]);
        let bundle_path = dist.join("bundle.json");
        let mut bundle = json!({"id":"dashboard","bridge":1,
            "permissions":["plugin.http","flow"], "operations":["acme.poll.verify"],
            "flows":flows
        });
        fs::write(&bundle_path, serde_json::to_vec(&bundle).unwrap()).unwrap();
        assert!(verify(&dist, Some(&dir)).unwrap().checked_against_plugin);
        for reference in ["@missing", "plugin.unrelated"] {
            bundle["flows"][0]["pluginId"] = json!(reference);
            fs::write(&bundle_path, serde_json::to_vec(&bundle).unwrap()).unwrap();
            let error = verify(&dist, Some(&dir)).err().unwrap().to_string();
            assert!(error.contains("undeclared_flow"), "{error}");
        }
    }

    #[test]
    fn pack_copies_flows_and_verify_requires_the_exact_signed_list() {
        let temp = tempfile::tempdir().unwrap();
        let dir = plugin(temp.path());
        let path = dir.join(MANIFEST_ENTRY);
        let mut manifest: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        manifest["dependencies"] = json!([{"pluginId":"plugin.identity","versionRange":"^1"}]);
        fs::write(&path, serde_json::to_vec(&manifest).unwrap()).unwrap();
        let dist = dist(temp.path(), &[]);
        let bundle_path = dist.join("bundle.json");
        let flows = json!([
            {"pluginId":"plugin.identity","flow":"flow.check"},
            {"pluginId":"plugin.identity","flow":"flow.review"}
        ]);
        let mut bundle = json!({"id":"dashboard","bridge":1,"flows":flows});
        fs::write(&bundle_path, serde_json::to_vec(&bundle).unwrap()).unwrap();
        let out = temp.path().join("dashboard.fwb");

        assert!(
            verify(&dist, Some(&dir))
                .err()
                .unwrap()
                .to_string()
                .contains("declaration_mismatch")
        );
        pack(&dist, &dir, Some(&out)).unwrap();
        let packed = fs::read(&path).unwrap();
        let updated: Value = serde_json::from_slice(&packed).unwrap();
        assert_eq!(updated["clientExtensions"]["webBundles"][0]["flows"], flows);
        assert!(!verify(&out, Some(&dir)).unwrap().stale_declaration);

        bundle["flows"].as_array_mut().unwrap().reverse();
        fs::write(&bundle_path, serde_json::to_vec(&bundle).unwrap()).unwrap();
        assert!(
            verify(&dist, Some(&dir))
                .err()
                .unwrap()
                .to_string()
                .contains("declaration_mismatch")
        );

        bundle["flows"][0]["pluginId"] = json!("@missing");
        fs::write(&bundle_path, serde_json::to_vec(&bundle).unwrap()).unwrap();
        let invalid = temp.path().join("invalid.fwb");
        assert!(
            format!("{:#}", pack(&dist, &dir, Some(&invalid)).unwrap_err())
                .contains("webBundles.flows")
        );
        assert_eq!(fs::read(&path).unwrap(), packed);
        assert!(!invalid.exists());

        bundle["flows"] = json!([]);
        fs::write(&bundle_path, serde_json::to_vec(&bundle).unwrap()).unwrap();
        pack(&dist, &dir, Some(&out)).unwrap();
        let updated: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert!(
            updated["clientExtensions"]["webBundles"][0]
                .get("flows")
                .is_none()
        );
        assert!(!verify(&out, Some(&dir)).unwrap().stale_declaration);
    }

    #[test]
    fn pack_and_verify_require_signed_upload_routes_and_exact_slot_order() {
        let temp = tempfile::tempdir().unwrap();
        let plugin = plugin(temp.path());
        let path = plugin.join(MANIFEST_ENTRY);
        let mut manifest: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        fn schema(fields: &[(&str, &str)]) -> Value {
            let properties: serde_json::Map<String, Value> = fields
                .iter()
                .map(|(name, kind)| (name.to_string(), json!({"type": kind})))
                .collect();
            json!({"type": "object", "required": properties.keys().collect::<Vec<_>>(),
                   "properties": properties})
        }
        let file_ref = schema(&[("fileId", "string")]);
        let operations = manifest["capabilities"][0]["operations"]
            .as_array_mut()
            .unwrap();
        for (id, mode, input, output) in [
            (
                "prepare",
                "command",
                schema(&[
                    ("commandId", "string"),
                    ("purpose", "string"),
                    ("fileName", "string"),
                    ("contentType", "string"),
                    ("sizeBytes", "integer"),
                    ("sha256", "string"),
                ]),
                schema(&[
                    ("fileId", "string"),
                    ("uploadUrl", "string"),
                    ("ready", "boolean"),
                    ("contentType", "string"),
                    ("sizeBytes", "integer"),
                    ("sha256", "string"),
                ]),
            ),
            (
                "complete",
                "command",
                schema(&[("commandId", "string"), ("fileId", "string")]),
                file_ref.clone(),
            ),
            (
                "read_own",
                "query",
                file_ref,
                schema(&[("readUrl", "string")]),
            ),
        ] {
            operations.push(json!({
                "id": id, "idempotent": true, "inputSchema": input, "outputSchema": output,
                "permissionIds": ["acme.poll.publish"], "timeoutMs": 5000, "http": {"method": if mode == "query" {"GET"} else {"POST"}, "path":format!("/{}", id.replace("_","-"))},
                "ownerScoped": mode == "query",
            }));
        }
        let original = serde_json::to_vec(&manifest).unwrap();
        fs::write(&path, &original).unwrap();
        let dist = dist(temp.path(), &[]);
        let out = temp.path().join("dashboard.fwb");
        let mut slot = json!({
            "id": "proof", "accept": ["application/pdf"], "maxBytes": 5242880, "protected": true,
            "upload": {"purpose": "proof", "prepareOperation": "acme.poll.prepare", "completeOperation": "acme.poll.complete"},
            "readOperation": "acme.poll.read_own",
        });
        let first = slot.clone();
        slot["id"] = json!("other");
        let valid = json!([first.clone(), slot]);
        let write = |uploads: &Value| {
            fs::write(
                dist.join("bundle.json"),
                serde_json::to_vec(&json!({
                    "id": "dashboard", "bridge": 1, "uploads": uploads,
                }))
                .unwrap(),
            )
            .unwrap();
        };
        write(&valid);
        pack(&dist, &plugin, Some(&out)).unwrap();
        let signed = fs::read(&path).unwrap();
        let updated: Value = serde_json::from_slice(&signed).unwrap();
        assert_eq!(
            updated["clientExtensions"]["webBundles"][0]["uploads"],
            valid
        );
        assert!(verify(&out, Some(&plugin)).is_ok());

        write(&json!([valid[1], valid[0]]));
        assert!(
            verify(&dist, Some(&plugin))
                .err()
                .unwrap()
                .to_string()
                .contains("declaration_mismatch")
        );
        for (field, value) in [
            ("maxBytes", json!(10485760)),
            ("accept", json!(["image/*"])),
            ("accept", json!([])),
            ("readOperation", json!("acme.other.read_own")),
            ("readOperation", json!("acme.poll.dash")),
        ] {
            let mut invalid = first.clone();
            invalid[field] = value;
            write(&json!([invalid]));
            assert!(pack(&dist, &plugin, Some(&out)).is_err(), "{field}");
        }
        write(&json!([first.clone(), first]));
        assert!(pack(&dist, &plugin, Some(&out)).is_err());
        assert_eq!(fs::read(&path).unwrap(), signed);
    }

    #[test]
    fn pack_names_the_missing_declaration() {
        let temp = tempfile::tempdir().unwrap();
        let dist = dist(temp.path(), &[]);
        let plugin = scaffold::plugin(temp.path(), "acme.poll").unwrap();
        let error = pack(&dist, &plugin, None).err().unwrap().to_string();
        assert!(error.contains("webBundles"), "{error}");
    }
}
