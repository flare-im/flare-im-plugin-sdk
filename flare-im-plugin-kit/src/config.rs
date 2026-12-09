//! Plugin configuration (`flare-im-engineering/designs/server-configuration.md`). Every plugin binary family
//! is one configuration product, `FLARE_PLUGIN_<ID>`. Its `product` section is the deployment
//! identity the operator provisions ([`HostSettings`]). Its `services.<id>` section is the
//! plugin's own, composed from the parts below; the one-off schema owner task reads
//! `services.migrator`. Plugins read configuration only from here, never from the environment.
use flare_im_server_runtime::config::{
    ConfigArgs, ConfigError, ConfigTree, Problems, Product, Secret, ServiceSection, Validate,
    ValidateContext,
};
use serde::Deserialize;
use std::{
    marker::PhantomData,
    net::{Ipv4Addr, SocketAddr},
};

pub use flare_im_plugin_runtime::HostSettings;
pub use flare_im_server_runtime::config as tree;

/// One plugin's configuration product. `PRODUCT.services` lists [`Self::SERVICE`] (the server,
/// at its default port) and `migrator`.
pub trait PluginProduct: 'static {
    const PRODUCT: &'static Product;
    const SERVICE: &'static str;
}

/// The configuration tree of `P` from the process arguments and environment; the arguments the
/// tree did not take (`argv[0]` first) come back for the binary's own use.
pub fn load<P: PluginProduct>() -> Result<(ConfigTree, Vec<String>), ConfigError> {
    let (args, rest) = ConfigArgs::extract(std::env::args())?;
    Ok((ConfigTree::load(P::PRODUCT, &args)?, rest))
}

/// `services.<id>` of a plugin that only needs what [`crate::process::PluginProcess`] wires.
#[derive(Deserialize)]
#[serde(deny_unknown_fields, bound = "")]
pub struct PluginSection<P: PluginProduct> {
    /// Default: loopback at the catalog port; plugins sit behind the host.
    #[serde(default)]
    pub listen: Option<SocketAddr>,
    /// Default reference `env:FLARE_PLUGIN_<ID>_DATABASE_URL`.
    #[serde(default = "database_url::<P>")]
    pub database_url: Secret,
    /// Absent: events off.
    #[serde(default)]
    pub events: Option<EventsSettings>,
    #[serde(skip)]
    product: PhantomData<P>,
}
impl<P: PluginProduct> ServiceSection for PluginSection<P> {
    const KEY: &'static str = P::SERVICE;
}
impl<P: PluginProduct> Validate for PluginSection<P> {
    fn validate(&self, cx: &ValidateContext<'_>, out: &mut Problems) {
        if let Some(events) = &self.events {
            out.nested("events", events, cx);
        }
    }
}
impl<P: PluginProduct> PluginSection<P> {
    /// Build process settings from a custom service section whose outbox is delivered locally.
    pub fn without_events(listen: Option<SocketAddr>, database_url: Secret) -> Self {
        Self {
            listen,
            database_url,
            events: None,
            product: PhantomData,
        }
    }

    pub fn listen(&self) -> SocketAddr {
        self.listen.unwrap_or_else(|| default_listen::<P>())
    }
}

/// `services.migrator`: the schema owner's identity, never the service's own.
#[derive(Deserialize)]
#[serde(deny_unknown_fields, bound = "")]
pub struct MigratorSection<P: PluginProduct> {
    /// Default reference `env:FLARE_PLUGIN_<ID>_MIGRATOR_DATABASE_URL`.
    #[serde(default = "migrator_database_url::<P>")]
    pub database_url: Secret,
    #[serde(skip)]
    product: PhantomData<P>,
}
impl<P: PluginProduct> ServiceSection for MigratorSection<P> {
    const KEY: &'static str = "migrator";
}
impl<P: PluginProduct> Validate for MigratorSection<P> {}

/// The plugin's own NATS JetStream stream.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EventsSettings {
    /// May carry broker credentials, so always a reference.
    pub nats_url: Secret,
    #[serde(default = "one")]
    pub replicas: usize,
}
impl Validate for EventsSettings {
    fn validate(&self, _cx: &ValidateContext<'_>, out: &mut Problems) {
        if !(1..=5).contains(&self.replicas) {
            out.push("replicas", "between 1 and 5");
        }
    }
}

/// Private object staging on an S3-compatible store the plugin owns.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StagingSettings {
    pub bucket: String,
    pub endpoint: String,
    /// What clients upload to with a presigned URL.
    pub public_endpoint: String,
    #[serde(default = "us_east_1")]
    pub region: String,
    pub access_key: Secret,
    pub secret_key: Secret,
}
impl Validate for StagingSettings {}

/// Loopback at the catalog port of `P::SERVICE`.
pub fn default_listen<P: PluginProduct>() -> SocketAddr {
    let port = P::PRODUCT
        .service(P::SERVICE)
        .map_or(0, |entry| entry.default_port);
    SocketAddr::from((Ipv4Addr::LOCALHOST, port))
}

/// Default reference `env:<FLARE_PLUGIN_ID>_<SUFFIX>` for a secret of `P`.
pub fn secret_default<P: PluginProduct>(suffix: &str) -> Secret {
    Secret::env_default(&format!("{}_{suffix}", P::PRODUCT.env_prefix))
}

fn database_url<P: PluginProduct>() -> Secret {
    secret_default::<P>("DATABASE_URL")
}
fn migrator_database_url<P: PluginProduct>() -> Secret {
    secret_default::<P>("MIGRATOR_DATABASE_URL")
}
fn one() -> usize {
    1
}
fn us_east_1() -> String {
    "us-east-1".into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use flare_im_server_runtime::config::ServiceEntry;

    struct Demo;
    impl PluginProduct for Demo {
        const PRODUCT: &'static Product = &Product {
            name: "demo",
            env_prefix: "FLARE_PLUGIN_DEMO",
            services: &[
                ServiceEntry {
                    key: "demo",
                    discovery_name: "flare-plugin-demo",
                    default_port: 7999,
                },
                ServiceEntry {
                    key: "migrator",
                    discovery_name: "flare-plugin-demo-migrator",
                    default_port: 0,
                },
            ],
        };
        const SERVICE: &'static str = "demo";
    }

    fn tree(vars: &[(&str, &str)]) -> ConfigTree {
        let vars = vars.iter().map(|(k, v)| (k.to_string(), v.to_string()));
        ConfigTree::from_sources(Demo::PRODUCT, &ConfigArgs::default(), vars).unwrap()
    }

    #[test]
    fn plugin_section_defaults_and_overrides() {
        let section: PluginSection<Demo> =
            tree(&[("FLARE_PLUGIN_DEMO_DATABASE_URL", "postgres://d")])
                .service()
                .unwrap();
        assert_eq!(section.database_url.expose(), "postgres://d");
        assert_eq!(section.listen(), "127.0.0.1:7999".parse().unwrap());
        assert!(section.events.is_none());

        let section: PluginSection<Demo> = tree(&[
            ("FLARE_PLUGIN_DEMO_DATABASE_URL", "postgres://d"),
            ("FLARE_PLUGIN_DEMO__SERVICES__DEMO__LISTEN", "0.0.0.0:8000"),
            (
                "FLARE_PLUGIN_DEMO__SERVICES__DEMO__EVENTS__NATS_URL",
                "env:NATS",
            ),
            ("NATS", "nats://n"),
        ])
        .service()
        .unwrap();
        assert_eq!(section.listen(), "0.0.0.0:8000".parse().unwrap());
        assert_eq!(section.events.unwrap().nats_url.expose(), "nats://n");
    }

    #[test]
    fn missing_database_and_bad_replicas_are_rejected() {
        assert!(tree(&[]).service::<PluginSection<Demo>>().is_err());
        assert!(
            tree(&[
                ("FLARE_PLUGIN_DEMO_DATABASE_URL", "postgres://d"),
                (
                    "FLARE_PLUGIN_DEMO__SERVICES__DEMO__EVENTS__NATS_URL",
                    "env:NATS"
                ),
                ("FLARE_PLUGIN_DEMO__SERVICES__DEMO__EVENTS__REPLICAS", "9"),
                ("NATS", "nats://n"),
            ])
            .service::<PluginSection<Demo>>()
            .is_err()
        );
    }

    #[test]
    fn migrator_reads_its_own_identity() {
        let section: MigratorSection<Demo> = tree(&[(
            "FLARE_PLUGIN_DEMO_MIGRATOR_DATABASE_URL",
            "postgres://owner",
        )])
        .service()
        .unwrap();
        assert_eq!(section.database_url.expose(), "postgres://owner");
    }
}
