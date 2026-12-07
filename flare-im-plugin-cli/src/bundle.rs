//! `flare-plugin bundle build | verify | pack`: web bundles (`.fwb`) from a build directory.
//!
//! The archive is always written by the protocol's `write_archive` and checked by its
//! `unpack_archive` / `check_archive`, so what passes here passes the platform's read-back.
//! `pack` writes the digest and size into the plugin manifest's `clientExtensions.webBundles`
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
            "{} has no {BUNDLE_MANIFEST_ENTRY}: build with the @flare-im/plugin-sdk-web Vite preset",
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
/// and with `plugin` the operations and capabilities against its manifest (`check_archive`).
pub fn verify(path: &Path, plugin: Option<&Path>) -> Result<Verified> {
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
    if let Some(plugin) = plugin {
        let source = source::load(plugin)?;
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

/// Sets `sha256` and `size` of the declaration `id` in a manifest's JSON. Returns the new JSON,
/// or `None` when it already carries them.
fn with_digest(manifest_json: &[u8], id: &str, sha256: &str, size: u64) -> Result<Option<Vec<u8>>> {
    let mut manifest: Value = serde_json::from_slice(manifest_json)?;
    let decls = manifest
        .pointer_mut("/clientExtensions/webBundles")
        .and_then(Value::as_array_mut)
        .ok_or_else(|| anyhow!("the plugin manifest has no clientExtensions.webBundles"))?;
    let decl = decls
        .iter_mut()
        .find(|decl| decl.get("id").and_then(Value::as_str) == Some(id))
        .ok_or_else(|| {
            anyhow!(
                "the plugin manifest declares no web bundle `{id}`: add {{\"id\": \"{id}\", \"sha256\": \"{}\", \"size\": 1, \"bridge\": 1}} to clientExtensions.webBundles",
                "0".repeat(64)
            )
        })?;
    if decl.get("sha256").and_then(Value::as_str) == Some(sha256)
        && decl.get("size").and_then(Value::as_u64) == Some(size)
    {
        return Ok(None);
    }
    decl["sha256"] = Value::String(sha256.to_owned());
    decl["size"] = Value::from(size);
    let mut bytes = serde_json::to_vec_pretty(&manifest)?;
    bytes.push(b'\n');
    Ok(Some(bytes))
}

/// Writes the `.fwb` of a build directory, records its digest and size in the plugin's
/// `manifest.json`, and checks it against that manifest. Sign afterwards with `flare-plugin pack`.
pub fn pack(dist: &Path, plugin: &Path, out: Option<&Path>) -> Result<PathBuf> {
    let built = archive(dist)?;
    let manifest_path = plugin.join(MANIFEST_ENTRY);
    let manifest_json =
        fs::read(&manifest_path).with_context(|| format!("reading {}", manifest_path.display()))?;
    let size = built.bytes.len() as u64;
    if let Some(updated) = with_digest(&manifest_json, &built.manifest.id, &built.sha256, size)? {
        fs::write(&manifest_path, updated)
            .with_context(|| format!("writing {}", manifest_path.display()))?;
    }
    let source = source::load(plugin)?;
    let decl = source
        .manifest
        .client_extensions
        .web_bundle(&built.manifest.id)
        .ok_or_else(|| anyhow!("web bundle `{}` is not declared", built.manifest.id))?;
    check_archive(&built.bytes, decl, &source.manifest)
        .map_err(|e| anyhow!("{e} ({})", e.code()))?;
    let path = out.map(Path::to_path_buf).unwrap_or_else(|| {
        PathBuf::from(format!(
            "{}-{}-{}.{WEB_BUNDLE_EXTENSION}",
            source.manifest.plugin_id, source.manifest.version, built.manifest.id
        ))
    });
    fs::write(&path, &built.bytes).with_context(|| format!("writing {}", path.display()))?;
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
                r#"{"id":"dashboard","bridge":1,"permissions":["plugin.query"],"operations":["acme.poll.dash"],"locales":["en"]}"#,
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
                "timeoutMs": 5000, "mode": "query"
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
            r#"{"id":"dashboard","bridge":1,"permissions":["plugin.query"],"operations":["acme.poll.missing"]}"#,
        )
        .unwrap();
        let plugin = plugin(temp.path());
        let error = verify(&dist, Some(&plugin)).err().unwrap().to_string();
        assert!(error.contains("undeclared_operation"), "{error}");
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
