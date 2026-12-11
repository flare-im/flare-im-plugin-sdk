//! The PostgreSQL behind `flare-plugin test --pg`: the account in `FLARE_PLUGIN_TEST_ADMIN_URL`
//! when it is set (a CI service container, a developer's own disposable server), otherwise a
//! private cluster started from `initdb` and `pg_ctl` in a temporary directory, reachable only
//! through its Unix socket, stopped and deleted afterwards. The tests' fixture
//! (`flare_im_plugin_sdk::test_support::TestDatabase`) creates one database per test in it.
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail};
use tempfile::TempDir;

use crate::test::{Outcome, Step, run};

/// The variable the fixture reads.
pub const ADMIN_URL: &str = "FLARE_PLUGIN_TEST_ADMIN_URL";

struct Cluster {
    pg_ctl: PathBuf,
    data: PathBuf,
    _dir: TempDir,
}

impl Drop for Cluster {
    fn drop(&mut self) {
        // The directory goes with `_dir`; the server has to stop first.
        let _ = Command::new(&self.pg_ctl)
            .args(["-D"])
            .arg(&self.data)
            .args(["-m", "immediate", "-w", "stop"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

pub struct Database {
    pub url: String,
    _cluster: Option<Cluster>,
}

fn program(bin: Option<&Path>, name: &str) -> PathBuf {
    bin.map_or_else(|| PathBuf::from(name), |bin| bin.join(name))
}

/// Runs a PostgreSQL tool in the C locale (macOS clusters need it) and reports its output on
/// failure.
fn tool(program: &Path, args: &[&str]) -> Result<()> {
    let output = Command::new(program)
        .args(args)
        .env("LC_ALL", "C")
        .env("LANG", "C")
        .output()
        .with_context(|| {
            format!(
                "running {}: install PostgreSQL (initdb and pg_ctl on PATH, or --pg-bin <dir>) \
                 or set {ADMIN_URL}",
                program.display()
            )
        })?;
    if !output.status.success() {
        bail!(
            "{} failed: {}",
            program.display(),
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(())
}

/// `given` is the value of [`ADMIN_URL`], if set.
pub fn start(given: Option<&str>, bin: Option<&Path>) -> Result<Database> {
    if let Some(url) = given {
        return Ok(Database {
            url: url.to_owned(),
            _cluster: None,
        });
    }
    // A short prefix keeps the socket path within the 104 bytes macOS allows.
    let dir = tempfile::Builder::new().prefix("flare-pg-").tempdir()?;
    let root = dir.path().to_owned();
    let data = root.join("data");
    let initdb = program(bin, "initdb");
    let pg_ctl = program(bin, "pg_ctl");
    let data_arg = data.to_string_lossy().into_owned();
    tool(
        &initdb,
        &[
            "-D",
            &data_arg,
            "-U",
            "postgres",
            "-A",
            "trust",
            "-E",
            "UTF8",
            "--no-locale",
        ],
    )?;
    let socket = root.to_string_lossy().into_owned();
    anyhow::ensure!(
        !socket.contains([' ', '\'', '"']),
        "the temporary directory {socket} cannot hold a PostgreSQL socket"
    );
    // A disposable cluster: no TCP, no durability; every test holds a few pools at once.
    let settings = format!(
        "-c listen_addresses='' -k {socket} -p 5432 -c max_connections=300 \
         -c fsync=off -c synchronous_commit=off -c full_page_writes=off"
    );
    let log = root.join("server.log").to_string_lossy().into_owned();
    tool(
        &pg_ctl,
        &["-D", &data_arg, "-l", &log, "-o", &settings, "-w", "start"],
    )?;
    Ok(Database {
        url: format!("postgres://postgres@localhost/postgres?host={socket}&port=5432"),
        _cluster: Some(Cluster {
            pg_ctl,
            data,
            _dir: dir,
        }),
    })
}

/// The server's ignored tests, which are the PostgreSQL ones (`#[ignore = "PostgreSQL:
/// flare-plugin test --pg"]`), against [`start`]'s database.
pub fn server_tests(
    manifest: &str,
    scope: String,
    given: Option<&str>,
    bin: Option<&Path>,
) -> Step {
    let outcome = match start(given, bin) {
        Ok(database) => run(
            "cargo",
            &["test", "--manifest-path", manifest, "--", "--ignored"],
            None,
            &[(ADMIN_URL, &database.url)],
        ),
        Err(error) => Outcome::Fail(format!("no PostgreSQL: {error:#}")),
    };
    Step {
        name: "server PG tests".to_owned(),
        scope,
        outcome,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_admin_url_is_used_as_given_and_nothing_is_started() {
        let database = start(Some("postgres://ci@127.0.0.1/postgres"), None).unwrap();
        assert_eq!(database.url, "postgres://ci@127.0.0.1/postgres");
        assert!(database._cluster.is_none());
    }

    #[test]
    fn without_postgresql_the_reason_names_both_ways_out() {
        let missing = tempfile::tempdir().unwrap();
        let error = start(None, Some(missing.path())).err().unwrap();
        let message = format!("{error:#}");
        assert!(message.contains("--pg-bin"), "{message}");
        assert!(message.contains(ADMIN_URL), "{message}");
    }

    /// Needs initdb and pg_ctl on PATH; the cluster is started, answers, and is gone afterwards.
    #[test]
    #[ignore = "PostgreSQL: initdb and pg_ctl on PATH"]
    fn a_private_cluster_starts_and_is_removed() {
        let database = start(None, None).unwrap();
        let socket = database
            .url
            .split("host=")
            .nth(1)
            .and_then(|rest| rest.split('&').next())
            .map(PathBuf::from)
            .unwrap();
        assert!(socket.join(".s.PGSQL.5432").exists());
        drop(database);
        assert!(!socket.exists());
    }
}
