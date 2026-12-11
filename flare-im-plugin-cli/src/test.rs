//! `flare-plugin test`: every check one plugin directory can run, in one report (testing §1).
//! The default needs no database and no service; `--pg` adds the PostgreSQL tests and `--web`
//! the page bundle builds. A part the directory does not have is `N/A`, never `PASS`.
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result};

use crate::{bundle, check, client, source};

pub struct Options {
    pub dir: PathBuf,
    pub pg: bool,
    pub web: bool,
    /// `FLARE_PLUGIN_TEST_ADMIN_URL`: use this server instead of starting one.
    pub pg_admin_url: Option<String>,
    /// Where `initdb` and `pg_ctl` are when they are not on `PATH`.
    pub pg_bin: Option<PathBuf>,
}

pub(crate) enum Outcome {
    Pass,
    Fail(String),
    NotApplicable(String),
}

pub(crate) struct Step {
    pub(crate) name: String,
    pub(crate) scope: String,
    pub(crate) outcome: Outcome,
}

/// The parts of a plugin directory. The layered shape (layout §2) keeps the manifest that
/// `contract`'s `export` writes in `sdk/`; the single-crate starter keeps `manifest.json` at the
/// root and its pages in `app/` and `admin/`.
struct Layout {
    manifests: Vec<PathBuf>,
    contract: Option<PathBuf>,
    server: Option<PathBuf>,
    web: Vec<PathBuf>,
}

impl Layout {
    fn of(dir: &Path) -> Result<Self> {
        let existing = |path: PathBuf| path.is_file().then_some(path);
        if dir.join("manifest.json").is_file() {
            // shortcut: the single-crate starter shape; it goes when `new plugin` generates
            // contract/ server/ sdk/ (plugin-local-dev P5).
            return Ok(Self {
                manifests: vec![dir.join("manifest.json")],
                contract: None,
                server: existing(dir.join("Cargo.toml")),
                web: ["app", "admin"]
                    .iter()
                    .map(|name| dir.join(name))
                    .filter(|web| web.join("package.json").is_file())
                    .collect(),
            });
        }
        let sdk = dir.join("sdk");
        let mut manifests = Vec::new();
        if sdk.is_dir() {
            for entry in fs::read_dir(&sdk).with_context(|| format!("reading {}", sdk.display()))? {
                let name = entry?.file_name();
                let name = name.to_string_lossy();
                if name.starts_with("platform-plugin.") && name.ends_with(".template.json") {
                    manifests.push(sdk.join(name.as_ref()));
                }
            }
        }
        manifests.sort();
        Ok(Self {
            manifests,
            contract: existing(dir.join("contract/Cargo.toml")),
            server: existing(dir.join("server/Cargo.toml")),
            web: Some(sdk.join("web"))
                .filter(|web| web.join("package.json").is_file())
                .into_iter()
                .collect(),
        })
    }
}

fn relative(dir: &Path, path: &Path) -> String {
    path.strip_prefix(dir).unwrap_or(path).display().to_string()
}

/// Runs `program` with the terminal attached, so its own progress and failures show as they
/// happen; the step only records whether it succeeded.
pub(crate) fn run(
    program: &str,
    args: &[&str],
    cwd: Option<&Path>,
    env: &[(&str, &str)],
) -> Outcome {
    let mut command = Command::new(program);
    command.args(args).envs(env.iter().copied());
    if let Some(cwd) = cwd {
        command.current_dir(cwd);
    }
    match command.status() {
        Ok(status) if status.success() => Outcome::Pass,
        Ok(status) => Outcome::Fail(format!(
            "`{program} {}` exited with {status}",
            args.join(" ")
        )),
        Err(error) => Outcome::Fail(format!("could not run `{program}`: {error}")),
    }
}

fn manifest_step(dir: &Path, path: &Path) -> Step {
    let outcome = (|| -> Result<Outcome> {
        let bytes = fs::read(path).with_context(|| format!("reading {}", path.display()))?;
        // Checked as release packaging signs it: compact, which is what the size limit counts.
        let template: serde_json::Value = serde_json::from_slice(&bytes)
            .with_context(|| format!("{} is not JSON", path.display()))?;
        let bytes = serde_json::to_vec(&template)?;
        let parent = path.parent().unwrap_or(dir);
        let source = source::load_with_manifest(parent, bytes)?;
        let errors = check::errors(&source);
        Ok(if errors.is_empty() {
            Outcome::Pass
        } else {
            Outcome::Fail(errors.join("\n"))
        })
    })()
    .unwrap_or_else(|error| Outcome::Fail(format!("{error:#}")));
    Step {
        name: "manifest".to_owned(),
        scope: relative(dir, path),
        outcome,
    }
}

/// The files `export` writes, compared with what is committed in `sdk/`.
fn export_drift(dir: &Path, contract: &Path) -> Outcome {
    let output = match tempfile::tempdir() {
        Ok(output) => output,
        Err(error) => return Outcome::Fail(format!("no temporary directory: {error}")),
    };
    let target = output.path().to_string_lossy().into_owned();
    let manifest = contract.to_string_lossy();
    if let Outcome::Fail(why) = run(
        "cargo",
        &[
            "run",
            "--quiet",
            "--manifest-path",
            &manifest,
            "--bin",
            "export",
            "--",
            &target,
        ],
        None,
        &[],
    ) {
        return Outcome::Fail(format!(
            "{why}; the contract needs a `export` binary that takes the output directory"
        ));
    }
    let mut stale = Vec::new();
    let mut compared = 0;
    let mut pending = vec![output.path().to_owned()];
    while let Some(folder) = pending.pop() {
        let Ok(entries) = fs::read_dir(&folder) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                pending.push(path);
                continue;
            }
            compared += 1;
            let name = relative(output.path(), &path);
            if fs::read(&path).ok() != fs::read(dir.join("sdk").join(&name)).ok() {
                stale.push(format!("sdk/{name}"));
            }
        }
    }
    stale.sort();
    match (compared, stale.is_empty()) {
        (0, _) => Outcome::Fail("export wrote no files".to_owned()),
        (_, true) => Outcome::Pass,
        (_, false) => Outcome::Fail(format!(
            "differs from the export, run `cargo run --manifest-path {manifest} --bin export -- {}/sdk`: {}",
            dir.display(),
            stale.join(", ")
        )),
    }
}

/// `npm ci` (or `npm install` without a lock) first when the package has no `node_modules`.
fn web_steps(dir: &Path, web: &Path, steps: &mut Vec<Step>, build: Option<&source::PluginSource>) {
    let scope = relative(dir, web);
    let scripts = fs::read(web.join("package.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
        .and_then(|package| package.get("scripts").cloned())
        .unwrap_or_default();
    let mut install = Outcome::Pass;
    if !web.join("node_modules").is_dir() {
        let verb = if web.join("package-lock.json").is_file() {
            "ci"
        } else {
            "install"
        };
        install = run("npm", &[verb], Some(web), &[]);
    }
    for script in ["typecheck", "test"] {
        let outcome = match (&install, scripts.get(script)) {
            (Outcome::Fail(why), _) => Outcome::Fail(why.clone()),
            (_, None) => Outcome::Fail(format!(
                "package.json has no `{script}` script; a page package has dev, typecheck, test and build"
            )),
            _ => run("npm", &["run", "--silent", script], Some(web), &[]),
        };
        steps.push(Step {
            name: format!("web {script}"),
            scope: scope.clone(),
            outcome,
        });
    }
    if let Some(source) = build {
        let outcome = match run("npm", &["run", "--silent", "build"], Some(web), &[]) {
            Outcome::Pass => match bundle::verify_with(&web.join("dist"), Some(source)) {
                Ok(_) => Outcome::Pass,
                Err(error) => Outcome::Fail(format!("{error:#}")),
            },
            failed => failed,
        };
        steps.push(Step {
            name: "web bundle".to_owned(),
            scope,
            outcome,
        });
    }
}

pub fn run_all(options: &Options) -> Result<bool> {
    let dir = &options.dir;
    anyhow::ensure!(dir.is_dir(), "{} is not a plugin directory", dir.display());
    let layout = Layout::of(dir)?;
    let mut steps = Vec::new();

    if layout.manifests.is_empty() {
        steps.push(Step {
            name: "manifest".to_owned(),
            scope: dir.display().to_string(),
            outcome: Outcome::Fail(
                "no manifest.json and no sdk/platform-plugin.template.json".to_owned(),
            ),
        });
    }
    for manifest in &layout.manifests {
        steps.push(manifest_step(dir, manifest));
    }

    match &layout.contract {
        Some(contract) => {
            let manifest = contract.to_string_lossy();
            steps.push(Step {
                name: "contract tests".to_owned(),
                scope: relative(dir, contract),
                outcome: run("cargo", &["test", "--manifest-path", &manifest], None, &[]),
            });
            steps.push(Step {
                name: "contract export".to_owned(),
                scope: format!("{} → sdk/", relative(dir, contract)),
                outcome: export_drift(dir, contract),
            });
        }
        None => steps.push(Step {
            name: "contract".to_owned(),
            scope: "contract/Cargo.toml".to_owned(),
            outcome: Outcome::NotApplicable("no contract crate".to_owned()),
        }),
    }

    let generated = dir.join("sdk/web/generated/client.ts");
    steps.push(Step {
        name: "web client".to_owned(),
        scope: relative(dir, &generated),
        outcome: match layout.manifests.first() {
            Some(manifest) if generated.is_file() => {
                match client::generate(dir, Some(manifest), true) {
                    Ok(_) => Outcome::Pass,
                    Err(error) => Outcome::Fail(format!(
                        "{error:#}; run `flare-plugin generate-web-client {} --manifest {}`",
                        dir.display(),
                        manifest.display()
                    )),
                }
            }
            _ => Outcome::NotApplicable("no generated client".to_owned()),
        },
    });

    match &layout.server {
        Some(server) => {
            let manifest = server.to_string_lossy().into_owned();
            let scope = relative(dir, server);
            steps.push(Step {
                name: "server tests".to_owned(),
                scope: scope.clone(),
                outcome: run("cargo", &["test", "--manifest-path", &manifest], None, &[]),
            });
            if options.pg {
                steps.push(crate::pg::server_tests(
                    &manifest,
                    scope,
                    options.pg_admin_url.as_deref(),
                    options.pg_bin.as_deref(),
                ));
            }
        }
        None => steps.push(Step {
            name: "server tests".to_owned(),
            scope: "server/Cargo.toml".to_owned(),
            outcome: Outcome::NotApplicable("no server crate".to_owned()),
        }),
    }

    if layout.web.is_empty() {
        steps.push(Step {
            name: "web".to_owned(),
            scope: "sdk/web/package.json".to_owned(),
            outcome: Outcome::NotApplicable("no page package".to_owned()),
        });
    }
    // The bundle is checked against the plugin's (first) manifest: its operations and capabilities.
    let plugin = match (&layout.manifests.first(), options.web) {
        (Some(manifest), true) => fs::read(manifest)
            .ok()
            .and_then(|bytes| source::load_with_manifest(dir, bytes).ok()),
        _ => None,
    };
    for web in &layout.web {
        web_steps(dir, web, &mut steps, plugin.as_ref());
    }

    print!("{}", report(&steps));
    Ok(!steps
        .iter()
        .any(|step| matches!(step.outcome, Outcome::Fail(_))))
}

fn report(steps: &[Step]) -> String {
    let mut text = String::from("\n");
    let (mut pass, mut fail, mut na) = (0, 0, 0);
    for step in steps {
        let (word, why) = match &step.outcome {
            Outcome::Pass => {
                pass += 1;
                ("PASS", None)
            }
            Outcome::Fail(why) => {
                fail += 1;
                ("FAIL", Some(why))
            }
            Outcome::NotApplicable(why) => {
                na += 1;
                ("N/A", Some(why))
            }
        };
        // Writing to a String cannot fail.
        let _ = writeln!(text, "{word:<4}  {:<15} {}", step.name, step.scope);
        for line in why.into_iter().flat_map(|why| why.lines()) {
            let _ = writeln!(text, "      {line}");
        }
    }
    let _ = writeln!(text, "{pass} PASS, {fail} FAIL, {na} N/A");
    text
}
