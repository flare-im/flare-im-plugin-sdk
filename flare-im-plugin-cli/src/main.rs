//! The `flare-plugin` command. Each subcommand is one module.
mod admin;
mod bundle;
mod check;
mod client;
mod dev;
mod pack;
mod pg;
mod publish;
mod scaffold;
mod source;
mod starter;
mod test;

use std::path::PathBuf;

use anyhow::Result;
use clap::{Parser, Subcommand, ValueEnum};

#[derive(Parser)]
#[command(
    name = "flare-plugin",
    version,
    about = "Build and publish Flare plugins"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Create a plugin, metaservice or hook in a new directory named after it
    New {
        #[arg(value_enum)]
        kind: Kind,
        /// A plugin id such as `acme.poll`, or a hook crate name such as `spam-filter`
        name: String,
        /// Generate a runnable service with the selected UI surfaces.
        #[arg(long, value_enum)]
        pages: Option<starter::Pages>,
        /// Include a user-delegated gRPC read of <PLUGIN_ID>.facts in a runnable plugin starter.
        #[arg(long, value_name = "PLUGIN_ID", requires = "pages")]
        read_from: Option<String>,
    },
    /// Validate a plugin directory and report its derived kind
    Check { dir: PathBuf },
    /// Run every check a plugin directory has: manifest, contract and its exports, server tests
    /// and page package; a part the directory lacks is N/A. Exits 1 when any check fails
    Test {
        dir: PathBuf,
        /// Also run the server's PostgreSQL tests (its ignored tests)
        #[arg(long)]
        pg: bool,
        /// Also build each page package and verify the bundle against the manifest
        #[arg(long)]
        web: bool,
        /// An account that may create databases and roles; without it `--pg` starts a private
        /// cluster with initdb and pg_ctl
        #[arg(long, env = "FLARE_PLUGIN_TEST_ADMIN_URL", hide_env_values = true)]
        pg_admin_url: Option<String>,
        /// The directory of initdb and pg_ctl when they are not on PATH
        #[arg(long)]
        pg_bin: Option<PathBuf>,
    },
    /// Generate the typed Web client at sdk/web/generated/client.ts
    GenerateWebClient {
        dir: PathBuf,
        /// Path to the exported platform manifest for a Rust contract.
        #[arg(long)]
        manifest: Option<PathBuf>,
        /// Fail if the generated client differs from the file on disk
        #[arg(long)]
        check: bool,
    },
    /// Sign a plugin directory and write its reproducible .fpkg package
    Pack {
        dir: PathBuf,
        /// The program a grpc or wasm plugin runs: a linux x86-64 build or a wasm module
        #[arg(long)]
        server: Option<PathBuf>,
        /// PKCS#8 PEM Ed25519 private key of the publisher
        #[arg(long)]
        key: PathBuf,
        /// The id the platform trusts this key under
        #[arg(long)]
        key_id: String,
        /// Defaults to `<pluginId>-<version>.fpkg` in the current directory
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Upload a package to a platform, which registers the version unlisted
    Publish {
        file: PathBuf,
        /// Origin of the console, such as `https://console.example.com`
        #[arg(long)]
        url: String,
        /// Personal access token with `plugins:catalog:write`
        #[arg(long, env = "FLARE_PLUGIN_TOKEN", hide_env_values = true)]
        token: String,
        /// Audit reason; defaults to naming the file
        #[arg(long)]
        reason: Option<String>,
    },
    /// Run a local process as this plugin in an application flagged for development, and
    /// re-register it whenever `manifest.json` changes. Runs until interrupted
    Dev {
        dir: PathBuf,
        /// The application, flagged for development by platform staff
        #[arg(long)]
        app: String,
        /// Origin of the Core admin gateway, such as `http://127.0.0.1:50051`
        #[arg(long)]
        url: String,
        /// Staff token of the application with `core:plugins:write`
        #[arg(long, env = "FLARE_PLUGIN_TOKEN", hide_env_values = true)]
        token: String,
        /// Where Core reaches the separately configured process. For HTTP, use a loopback IP
        /// and set product.allow_insecure_local = true on the process
        #[arg(long, default_value = "http://127.0.0.1:7900")]
        process: String,
        /// Must start with `dev-`; defaults to `dev-<pluginId>`. The process serves under this id
        #[arg(long)]
        deployment_id: Option<String>,
        /// A JSON file with the plugin's configuration; defaults to `{}`
        #[arg(long)]
        config: Option<PathBuf>,
        /// The UI vocabulary version the preview of each contribution is rendered with: 1 shows
        /// what a client from before client descriptors gets, 2 the current one
        #[arg(long, default_value_t = flare_im_plugin_sdk_protocol::ui::UI_VOCABULARY_VERSION)]
        vocabulary: u32,
    },
    /// Web bundles: build, verify and pack the sandboxed pages of a plugin
    Bundle {
        #[command(subcommand)]
        command: BundleCommand,
    },
}

#[derive(Subcommand)]
enum BundleCommand {
    /// Run the web project's build, then verify its output directory
    Build {
        /// The web project (where `npm run build` runs)
        dir: PathBuf,
        /// The build command, run with the shell in `dir`
        #[arg(long, default_value = "npm run build")]
        command: String,
        /// The build output, relative to `dir`
        #[arg(long, default_value = "dist")]
        out_dir: PathBuf,
        /// A plugin directory: also check operations and capabilities against its manifest
        #[arg(long)]
        plugin: Option<PathBuf>,
    },
    /// Check a build directory or a .fwb file with the platform's rules
    Verify {
        path: PathBuf,
        /// A plugin directory: also check operations and capabilities against its manifest
        #[arg(long)]
        plugin: Option<PathBuf>,
    },
    /// Write the .fwb of a build directory and record its digest and size in the plugin
    /// manifest; sign the manifest afterwards with `flare-plugin pack`
    Pack {
        dir: PathBuf,
        #[arg(long)]
        plugin: PathBuf,
        /// Defaults to `<pluginId>-<version>-<bundleId>.fwb` in the current directory
        #[arg(long)]
        out: Option<PathBuf>,
    },
}

#[derive(Clone, Copy, ValueEnum)]
enum Kind {
    Plugin,
    Metaservice,
    Hook,
}

fn new(
    kind: Kind,
    name: &str,
    pages: Option<starter::Pages>,
    read_from: Option<String>,
) -> Result<()> {
    anyhow::ensure!(
        read_from.is_none() || matches!(kind, Kind::Plugin),
        "--read-from is supported on plugin starters"
    );
    let parent = std::env::current_dir()?;
    let created = match kind {
        Kind::Plugin => match pages {
            Some(pages) => starter::project(&parent, name, false, pages, read_from.as_deref())?,
            None => scaffold::plugin(&parent, name)?,
        },
        Kind::Metaservice => starter::project(
            &parent,
            name,
            true,
            pages.unwrap_or(starter::Pages::None),
            None,
        )?,
        Kind::Hook if pages.is_some() => anyhow::bail!("hooks do not have plugin pages"),
        Kind::Hook => scaffold::hook(&parent, name)?,
    };
    println!("created {}", created.display());
    Ok(())
}

fn main() -> Result<()> {
    match Cli::parse().command {
        Command::New {
            kind,
            name,
            pages,
            read_from,
        } => new(kind, &name, pages, read_from)?,
        Command::Check { dir } => {
            let source = source::load(&dir)?;
            print!("{}", check::report(&source));
            if !check::errors(&source).is_empty() {
                anyhow::bail!("the plugin is not ready to publish");
            }
        }
        Command::Test {
            dir,
            pg,
            web,
            pg_admin_url,
            pg_bin,
        } => {
            let options = test::Options {
                dir,
                pg,
                web,
                pg_admin_url,
                pg_bin,
            };
            if !test::run_all(&options)? {
                anyhow::bail!("some checks failed");
            }
        }
        Command::GenerateWebClient {
            dir,
            manifest,
            check,
        } => {
            let path = client::generate(&dir, manifest.as_deref(), check)?;
            println!(
                "{} {}",
                if check { "checked" } else { "wrote" },
                path.display()
            );
        }
        Command::Pack {
            dir,
            server,
            key,
            key_id,
            out,
        } => {
            let written = pack::pack(&dir, server.as_deref(), &key, &key_id, out.as_deref())?;
            println!("wrote {}", written.display());
        }
        Command::Publish {
            file,
            url,
            token,
            reason,
        } => println!(
            "{}",
            publish::publish(&file, &url, &token, reason.as_deref())?
        ),
        Command::Dev {
            dir,
            app,
            url,
            token,
            process,
            deployment_id,
            config,
            vocabulary,
        } => dev::run(&dev::Options {
            dir,
            app,
            url,
            token,
            process,
            deployment_id,
            config,
            vocabulary,
        })?,
        Command::Bundle { command } => match command {
            BundleCommand::Build {
                dir,
                command,
                out_dir,
                plugin,
            } => print!(
                "{}",
                bundle::build(&dir, &command, &out_dir, plugin.as_deref())?.report()
            ),
            BundleCommand::Verify { path, plugin } => {
                print!("{}", bundle::verify(&path, plugin.as_deref())?.report())
            }
            BundleCommand::Pack { dir, plugin, out } => {
                let written = bundle::pack(&dir, &plugin, out.as_deref())?;
                println!(
                    "wrote {}; sign the updated manifest with `flare-plugin pack`",
                    written.display()
                );
            }
        },
    }
    Ok(())
}
