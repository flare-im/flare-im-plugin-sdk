use std::collections::{BTreeMap, BTreeSet};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{ProtocolError, Result};

pub const MANIFEST_VERSION: u32 = 1;
pub const PLUGIN_API_VERSION: &str = "1.0";
pub const MAX_MANIFEST_BYTES: usize = 1024 * 1024;
/// Entries of [`PluginManifest::features`].
pub const MAX_PLUGIN_FEATURES: usize = 64;
pub const MAX_EVENT_SUBSCRIPTIONS: usize = 32;
/// Bytes of one locale's [`PluginFeature::label`].
pub const MAX_FEATURE_LABEL_BYTES: usize = 64;
/// Bytes of one locale's [`PluginFeature::description`].
pub const MAX_FEATURE_DESCRIPTION_BYTES: usize = 1000;
/// Entries of [`PluginManifest::assets`].
pub const MAX_PLUGIN_ASSETS: usize = 64;
/// Bytes of a [`PluginAsset::path`].
pub const MAX_ASSET_PATH_BYTES: usize = 256;
/// Serialized size of one [`UiContribution::preview`].
pub const MAX_UI_PREVIEW_BYTES: usize = 8 * 1024;

/// Canonical platform contract. Endpoint addresses, secrets and application state are
/// supplied by the host; they must never be embedded in a published manifest.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PluginManifest {
    #[serde(rename = "$schema", default, skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    pub manifest_version: u32,
    pub plugin_id: String,
    pub version: String,
    pub api_version: String,
    pub display_name: String,
    /// Publisher-owned display names per locale (`zh-CN`, `en-US`): at most
    /// 16 entries of 160 UTF-8 bytes each. Hosts use `displayName` when the
    /// requested language is unavailable.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[schemars(extend("maxProperties" = 16))]
    pub display_name_i18n: BTreeMap<String, String>,
    #[serde(default)]
    pub description: String,
    pub publisher: Publisher,
    pub runtime: PluginRuntime,
    #[serde(default)]
    pub dependencies: Vec<PluginDependency>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub service_operations: Vec<crate::service::ServiceOperation>,
    pub capabilities: Vec<Capability>,
    pub permissions: Vec<PluginPermission>,
    #[serde(default)]
    pub events: Vec<PluginEvent>,
    /// Core observations delivered asynchronously, after approval of their permissions/scopes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[schemars(length(max = MAX_EVENT_SUBSCRIPTIONS))]
    pub event_subscriptions: Vec<crate::event::PluginEventSubscription>,
    /// What an application can publish separately. A plugin with user
    /// operations declares at least one (see [`PluginFeature`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[schemars(length(max = MAX_PLUGIN_FEATURES))]
    pub features: Vec<PluginFeature>,
    /// Digest table of the package's `assets/` files, covered by the
    /// publisher signature (see [`crate::package`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[schemars(length(max = MAX_PLUGIN_ASSETS))]
    pub assets: Vec<PluginAsset>,
    #[serde(default)]
    pub client_extensions: ClientExtensions,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub configuration_schema: Option<Value>,
    #[serde(default)]
    pub data_policy: DataPolicy,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifact: Option<PluginArtifact>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host_version_range: Option<String>,
    /// The management surface (Admin Extension Contract), see
    /// [`crate::admin::PluginAdmin`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub admin: Option<crate::admin::PluginAdmin>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Publisher {
    pub publisher_id: String,
    pub display_name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub enum PluginRuntime {
    Grpc {
        service: String,
        protocol: String,
    },
    Wasm {
        #[serde(rename = "abiVersion")]
        abi_version: String,
        #[serde(rename = "maxMemoryPages")]
        max_memory_pages: u32,
    /// The module is the package's `server/plugin` entry.
        #[serde(rename = "maxFuel")]
        max_fuel: u64,
    },
    Client,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PluginDependency {
    pub plugin_id: String,
    pub version_range: String,
    #[serde(default)]
    pub optional: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Capability {
    pub id: String,
    pub operations: Vec<PluginOperation>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PluginOperation {
    /// Relative to the capability id; the wire operation is `<capability>.<id>`.
    pub id: String,
    pub input_schema: Value,
    pub output_schema: Value,
    pub permission_ids: Vec<String>,
    pub idempotent: bool,
    pub timeout_ms: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub host_capabilities: Vec<crate::resource::HostCapability>,
    /// `query` declares that the operation only reads: hosts may call it in
    /// the background without a user gesture (a card's `viewerState`, an
    /// account entry's `summary`). Default `command`. The plugin still
    /// authorizes every call; the mode only says what a host may schedule.
    #[serde(default, skip_serializing_if = "OperationMode::is_command")]
    pub mode: OperationMode,
    /// `query` only: the plugin answers with the caller's own data only (a
    /// user reading their own identity documents), checked by the plugin
    /// service per call. What lets a user page read through protected
    /// media.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub owner_scoped: bool,
    /// `command` only: the operation runs only once the host confirmed it
    /// with the viewer through a host capability (the `operation` of a
    /// `paymentConfirmation` order). No declared action, bundle command or
    /// background call reaches it; clients read the set as the catalog's
    /// `transientOperations`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub transient: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum OperationMode {
    /// May change state; invoked on a user gesture or by the plugin's own flow.
    #[default]
    Command,
    /// Reads only; safe for hosts to call in the background.
    Query,
}
impl OperationMode {
    pub fn is_command(&self) -> bool {
        *self == Self::Command
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PluginPermission {
    pub id: String,
    pub description: String,
    pub data_scopes: Vec<String>,
    pub risk_level: RiskLevel,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum RiskLevel {
    #[default]
    Low,
    Medium,
    High,
    Critical,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PluginEvent {
    pub id: String,
    pub schema_version: u32,
    pub schema: Value,
}

/// One switch an application publishes on its own, with the global key
/// `<pluginId>.<id>`. Operation, service operation and contribution gates are
/// enforced by Core and never reach the plugin process. A configuration gate
/// is for behaviour that shares one operation (a voice and a video call are
/// the same `start`): the plugin reads the key from its effective configuration.
///
/// An operation may belong to several features; closing any of them closes it.
/// A feature the application has not published is closed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PluginFeature {
    /// Unique in the manifest.
    pub id: String,
    /// Display name per locale (`zh-CN`, `en-US`).
    pub label: BTreeMap<String, String>,
    /// What publishing or closing the feature changes, per locale.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub description: BTreeMap<String, String>,
    #[serde(default)]
    pub risk: RiskLevel,
    /// Whether the publishing flow preselects the feature. Not a runtime
    /// default: an unpublished feature stays closed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub default_enabled: bool,
    pub gates: FeatureGates,
    /// Global keys (`<pluginId>.<id>`) of features this one needs, of this
    /// plugin or a declared dependency. They order and explain publishing;
    /// Core never cascades a close.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub requires: Vec<String>,
}

/// What a closed [`PluginFeature`] takes away.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FeatureGates {
    /// Wire ids of user operations and asynchronous Core event callbacks.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub operations: Vec<String>,
    /// Wire ids of `user` mode service operations. `recovery` mode is never
    /// gated: closing a payment must not stop its reconciliation.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub service_operations: Vec<String>,
    /// Ids of client contributions the catalog leaves out.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub contributions: Vec<String>,
    /// A boolean top-level property of `configurationSchema` marked
    /// client-visible. Its value follows the switch; the plugin enforces it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub configuration: Option<String>,
}

impl FeatureGates {
    fn is_empty(&self) -> bool {
        self.operations.is_empty()
            && self.service_operations.is_empty()
            && self.contributions.is_empty()
            && self.configuration.is_none()
    }
}

/// One file of a package's `assets/`. The table is part of the signed
/// manifest, so changing a file fails verification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PluginAsset {
    /// Package path below `assets/`.
    pub path: String,
    /// `sha256:<hex>` of the file.
    pub digest: String,
    /// File size in bytes.
    pub size: u64,
}

/// How a plugin is presented and governed, derived from what it declares
/// ([`PluginManifest::kind`]), never declared by the publisher.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum PluginKind {
    /// Reads conversation or business resources, or renders inside messages.
    Im,
    /// Everything else: Core only forwards its opaque data.
    Business,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ClientExtensions {
    #[serde(default)]
    pub platforms: Vec<ClientPlatform>,
    #[serde(default)]
    pub contributions: Vec<UiContribution>,
    #[serde(default)]
    pub native_capabilities: Vec<crate::ui::NativeCapability>,
    /// Web bundles (L3) of this version, at most
    /// [`crate::bundle::MAX_WEB_BUNDLES`]: the manifest signs each one's
    /// digest (D-08). In the client catalog Core lists only the bundles a
    /// selected variant opens, with their addresses and approved bridge
    /// permissions.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[schemars(length(max = crate::bundle::MAX_WEB_BUNDLES))]
    pub web_bundles: Vec<crate::bundle::WebBundleDecl>,
}

impl ClientExtensions {
    /// The web bundle declared with `id`.
    pub fn web_bundle(&self, id: &str) -> Option<&crate::bundle::WebBundleDecl> {
        self.web_bundles.iter().find(|bundle| bundle.id == id)
    }
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "lowercase")]
pub enum ClientPlatform {
    Web,
    Tauri,
    Android,
    Ios,
    Flutter,
    Harmonyos,
}

/// Kit icon registry names: kebab-case, starting with a letter (`red-packet`).
pub const UI_ICON_PATTERN: &str = r"^[a-z][a-z0-9]*(-[a-z0-9]+)*$";
pub const UI_ICON_MAX_LEN: usize = 32;
/// Host action names a composer entry can stand for: lowerCamelCase (`audioCall`).
pub const UI_CLIENT_ACTION_PATTERN: &str = r"^[a-z][A-Za-z0-9]*$";
pub const UI_CLIENT_ACTION_MAX_LEN: usize = 32;

/// Whether `name` is a valid [`UiContribution::client_action`].
pub fn is_ui_client_action(name: &str) -> bool {
    let mut chars = name.chars();
    name.len() <= UI_CLIENT_ACTION_MAX_LEN
        && chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_alphanumeric())
}
mod contributions;
pub use contributions::*;
mod checks;
mod surfaces;
mod validation;
impl PluginManifest {
    /// Display text only; plugin identity and authorization always use `plugin_id`.
    /// Resolve an exact locale (case insensitive), then its language, then the
    /// publisher's default. The final ID fallback also handles unvalidated values.
    pub fn localized_display_name(&self, locale: &str) -> &str {
        let language = |tag: &str| tag.split('-').next().unwrap_or(tag).to_ascii_lowercase();
        self.display_name_i18n
            .iter()
            .find(|(tag, text)| tag.eq_ignore_ascii_case(locale) && !text.trim().is_empty())
            .or_else(|| {
                self.display_name_i18n.iter().find(|(tag, text)| {
                    !locale.is_empty()
                        && language(tag) == language(locale)
                        && !text.trim().is_empty()
                })
            })
            .map(|(_, text)| text.as_str())
            .unwrap_or_else(|| {
                if self.display_name.trim().is_empty() {
                    &self.plugin_id
                } else {
                    &self.display_name
                }
            })
    }

    pub fn service_operation_ids(&self) -> BTreeSet<String> {
        self.service_operations
            .iter()
            .map(|s| s.operation.clone())
            .collect()
    }
    /// Whether an installed service target matches a declared dependency.
    /// `optional` controls installation requirements; it does not forbid using
    /// a present target. This match never replaces either plugin's grants or
    /// the target's declared service-operation authorization.
    pub fn requires(&self, plugin_id: &str, version: &str) -> bool {
        self.dependencies.iter().any(|d| {
            d.plugin_id == plugin_id
                && semver::VersionReq::parse(&d.version_range)
                    .ok()
                    .zip(semver::Version::parse(version).ok())
                    .is_some_and(|(r, v)| r.matches(&v))
        })
    }

    pub fn from_json(bytes: &[u8]) -> Result<Self> {
        if bytes.len() > MAX_MANIFEST_BYTES {
            return Err(ProtocolError::ManifestTooLarge(MAX_MANIFEST_BYTES));
        }
        let manifest: Self =
            serde_json::from_slice(bytes).map_err(|_| ProtocolError::InvalidJson)?;
        manifest.validate()?;
        Ok(manifest)
    }

    /// Derived from the manifest, never declared: [`PluginKind::Im`] when an
    /// operation declares a conversation-bound host capability (any but
    /// `plugin.service.dispatch`) or a contribution renders inside a message,
    /// otherwise [`PluginKind::Business`].
    pub fn kind(&self) -> PluginKind {
        let host_access = self
            .capabilities
            .iter()
            .flat_map(|capability| &capability.operations)
            .flat_map(|operation| &operation.host_capabilities)
            .any(|capability| *capability != crate::resource::HostCapability::ServiceDispatch);
        let message_content = self
            .client_extensions
            .contributions
            .iter()
            .any(|contribution| contribution.kind == UiContributionKind::MessageContent);
        if host_access || message_content {
            PluginKind::Im
        } else {
            PluginKind::Business
        }
    }

    /// Operations a user ticket may invoke: everything declared but the admin
    /// operations, the service operations and the entity lifecycle callbacks.
    pub fn user_operation_ids(&self) -> BTreeSet<String> {
        let restricted: BTreeSet<String> = self
            .admin_operations()
            .into_iter()
            .chain(self.service_operation_ids())
            .chain(self.event_subscriptions.iter().map(|s| s.operation.clone()))
            .chain(
                self.client_extensions
                    .contributions
                    .iter()
                    .filter_map(|c| c.entity_lifecycle.as_ref().map(|l| l.unbound.clone())),
            )
            .collect();
        self.operation_ids()
            .into_iter()
            .filter(|operation| !restricted.contains(operation))
            .collect()
    }

    /// User operations an application's feature states close. `features` maps
    /// [`PluginFeature::id`] to its state; a missing key is an unpublished
    /// feature and counts as closed. A feature with only a configuration gate
    /// closes nothing here: the plugin enforces it.
    pub fn closed_operations(&self, features: &BTreeMap<String, bool>) -> BTreeSet<String> {
        self.closed_by(features, |gates| gates.operations.as_slice())
    }

    /// `user` mode service operations closed by `features`, as
    /// [`Self::closed_operations`].
    pub fn closed_service_operations(&self, features: &BTreeMap<String, bool>) -> BTreeSet<String> {
        self.closed_by(features, |gates| gates.service_operations.as_slice())
    }

    /// Contributions closed by `features`, as [`Self::closed_operations`].
    pub fn closed_contributions(&self, features: &BTreeMap<String, bool>) -> BTreeSet<String> {
        self.closed_by(features, |gates| gates.contributions.as_slice())
    }

    fn closed_by(
        &self,
        features: &BTreeMap<String, bool>,
        gated: impl Fn(&FeatureGates) -> &[String],
    ) -> BTreeSet<String> {
        self.features
            .iter()
            .filter(|feature| !features.get(&feature.id).copied().unwrap_or(false))
            .flat_map(|feature| gated(&feature.gates).iter().cloned())
            .collect()
    }

    /// Operations the client contributions use: action targets, rows sources,
    /// details, viewer states, summaries, page sources, QR refreshes and
    /// entity lifecycle callbacks of every presentation of every contribution
    /// (each variant expanded). No admin operation may be one of them.
    pub fn client_operation_refs(&self) -> BTreeSet<String> {
        use crate::ui::UiActionTarget;
        let mut operations = BTreeSet::new();
        let presentations = self
            .client_extensions
            .contributions
            .iter()
            .flat_map(UiContribution::expansions)
            .map(|(expanded, _)| expanded);
        for contribution in &presentations.collect::<Vec<_>>() {
            operations.extend(
                [
                    contribution.detail.as_ref().map(|d| &d.operation),
                    contribution.viewer_state.as_ref().map(|v| &v.operation),
                    contribution.summary.as_ref().map(|s| &s.operation),
                    contribution.availability.as_ref().map(|a| &a.operation),
                    contribution.entity_lifecycle.as_ref().map(|l| &l.unbound),
                    contribution.source.as_ref().map(|s| &s.operation),
                    contribution.scan.as_ref().map(|s| &s.resolve),
                ]
                .into_iter()
                .flatten()
                .cloned(),
            );
            for document in std::iter::once(&contribution.schema)
                .chain(contribution.detail.as_ref().map(|detail| &detail.document))
            {
                operations.extend(document.rows_sources().map(str::to_owned));
                for file in document
                    .inputs
                    .iter()
                    .filter_map(|input| input.file.as_ref())
                {
                    operations.insert(file.upload.prepare_operation.clone());
                    operations.insert(file.upload.complete_operation.clone());
                }
                operations.extend(document.actions.iter().filter_map(|a| match &a.target {
                    UiActionTarget::Operation { operation } => Some(operation.clone()),
                    _ => None,
                }));
                operations.extend(document.all_blocks().filter_map(|block| match block {
                    crate::ui::UiBlock::Qr(qr) => qr.refresh_operation.clone(),
                    _ => None,
                }));
            }
        }
        operations
    }

    /// Permanent registry claims, including approved scan routes. Keeping these
    /// claims after an upgrade prevents another plugin taking over printed links.
    pub fn claimed_namespaces(&self) -> BTreeSet<String> {
        self.capabilities
            .iter()
            .map(|c| c.id.clone())
            .chain(self.client_extensions.contributions.iter().filter_map(|c| {
                c.scan
                    .as_ref()
                    .map(|scan| format!("scan-route.{}", scan.route_key))
            }))
            .collect()
    }

    /// Non-fatal findings about a manifest that [`Self::validate`] accepts:
    /// a message-content card bound to an entity (`entityPath`) without
    /// `entityLifecycle.unbound` never learns that its card was recalled or
    /// never posted, so its entity can be left open (a poll still running, a
    /// red packet held until it expires).
    pub fn warnings(&self) -> Vec<ManifestWarning> {
        self.client_extensions
            .contributions
            .iter()
            .filter(|c| {
                c.kind == UiContributionKind::MessageContent
                    && c.entity_path.is_some()
                    && c.entity_lifecycle.is_none()
            })
            .map(|c| ManifestWarning {
                field: format!("clientExtensions.contributions[{}].entityLifecycle", c.id),
                reason: "entityPath without entityLifecycle.unbound: the plugin is not told when its card is recalled or never posted".to_owned(),
            })
            .collect()
    }

    pub fn contribution(&self, id: &str) -> Option<&UiContribution> {
        self.client_extensions
            .contributions
            .iter()
            .find(|c| c.id == id)
    }

    /// Wire operations staff may invoke through `dispatch_admin`: the
    /// `admin.operations`.
    pub fn admin_operations(&self) -> BTreeSet<String> {
        self.admin
            .as_ref()
            .map(crate::admin::PluginAdmin::operation_ids)
            .unwrap_or_default()
    }

    /// The staff permission code a staff ticket for the admin `operation`
    /// carries: the [`crate::invocation::plugin_permission`] code of the
    /// permission its `admin.operations` entry declares. `None` for any other
    /// operation.
    pub fn admin_permission_for(&self, operation: &str) -> Option<String> {
        let declared = self.admin.as_ref()?.operation(operation)?;
        crate::invocation::plugin_permission(&self.plugin_id, &declared.permission)
    }

    /// The subset of an application configuration that clients receive with the
    /// catalog: the top-level properties marked `x-flare-client-visible: true`.
    pub fn client_visible_configuration(
        &self,
        configuration: &Value,
    ) -> Result<serde_json::Map<String, Value>> {
        match &self.configuration_schema {
            Some(schema) => {
                crate::configuration::client_visible_configuration(schema, configuration)
            }
            None => Ok(Default::default()),
        }
    }

    /// Where this version's configuration holds secret values
    /// ([`crate::configuration::secret_paths`]).
    pub fn secret_configuration_paths(&self) -> Vec<crate::configuration::SecretPath> {
        crate::configuration::secret_paths(
            self.configuration_schema.as_ref(),
            self.admin
                .as_ref()
                .and_then(|admin| admin.settings.as_ref())
                .map(|settings| &settings.ui_hints),
        )
    }

    /// What the plugin runs with: `configuration` with every key a feature gates set to that
    /// feature's state. `features` is by feature id; a missing key is unpublished and closed.
    pub fn effective_configuration(
        &self,
        configuration: &Value,
        features: &BTreeMap<String, bool>,
    ) -> Value {
        let Some(values) = configuration.as_object() else {
            return configuration.clone();
        };
        let mut next = values.clone();
        for feature in &self.features {
            if let Some(name) = &feature.gates.configuration {
                let enabled = features.get(&feature.id).copied().unwrap_or(false);
                next.insert(name.clone(), Value::Bool(enabled));
            }
        }
        Value::Object(next)
    }

    pub fn operation(&self, wire_id: &str) -> Option<&PluginOperation> {
        self.capabilities.iter().find_map(|cap| {
            wire_id
                .strip_prefix(&format!("{}.", cap.id))
                .and_then(|id| cap.operations.iter().find(|op| op.id == id))
        })
    }

    pub fn operation_ids(&self) -> BTreeSet<String> {
        self.capabilities
            .iter()
            .flat_map(|cap| {
                cap.operations
                    .iter()
                    .map(|op| format!("{}.{}", cap.id, op.id))
            })
            .collect()
    }
}

pub fn is_sha256_digest(value: &str) -> bool {
    value.strip_prefix("sha256:").is_some_and(|hex| {
        hex.len() == 64
            && hex
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    })
}

/// A package path below `assets/`: relative, no empty, `.` or `..` segment,
/// portable file name characters only.
pub fn is_asset_path(value: &str) -> bool {
    value.len() <= MAX_ASSET_PATH_BYTES
        && value.strip_prefix("assets/").is_some_and(|rest| {
            rest.split('/').all(|part| {
                !part.is_empty()
                    && part != "."
                    && part != ".."
                    && part
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
            })
        })
}

fn identifier(value: &str, field: &str) -> Result<()> {
    ensure(
        !value.is_empty()
            && value.len() <= 192
            && value.split('.').all(|part| {
                part.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
                    && part.bytes().all(|b| {
                        b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_'
                    })
            }),
        field,
        "expected bounded lowercase namespaced identifier",
    )
}

fn bounded(value: &str, max: usize, field: &str) -> Result<()> {
    ensure(
        !value.trim().is_empty() && value.len() <= max && !value.chars().any(char::is_control),
        field,
        "empty, control character or too long",
    )
}

/// Text per locale: `0..=16` entries of [`bounded`] text.
fn localized(text: &BTreeMap<String, String>, max: usize, field: &str) -> Result<()> {
    ensure(text.len() <= 16, field, "too many locales")?;
    for (locale, value) in text {
        ensure(
            !locale.is_empty()
                && locale.len() <= 32
                && locale
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-'),
            field,
            "invalid locale",
        )?;
        bounded(value, max, field)?;
    }
    Ok(())
}

fn version_range(range: &str, field: &str) -> Result<()> {
    ensure(
        range.len() <= 128 && semver::VersionReq::parse(range).is_ok(),
        field,
        "invalid semantic version range",
    )
}

fn unique_identifiers(values: &[String], field: &str) -> Result<()> {
    let mut seen = BTreeSet::new();
    for value in values {
        identifier(value, field)?;
        ensure(seen.insert(value), field, "duplicate identifier")?;
    }
    Ok(())
}

fn permission_refs(values: &[String], declared: &BTreeSet<&str>, field: &str) -> Result<()> {
    unique_identifiers(values, field)?;
    ensure(
        values.iter().all(|id| declared.contains(id.as_str())),
        field,
        "undeclared permission",
    )
}

fn schema(value: &Value, field: &str) -> Result<()> {
    ensure(
        value.is_object()
            && (value.get("type").is_some()
                || value.get("$ref").is_some()
                || value.get("oneOf").is_some()),
        field,
        "expected typed JSON schema",
    )?;
    fn local_refs(value: &Value, field: &str, budget: &mut usize) -> Result<()> {
        ensure(*budget > 0, field, "schema complexity limit exceeded")?;
        *budget -= 1;
        match value {
            Value::Object(object) => {
                for (key, child) in object {
                    if key == "$ref" || key == "$dynamicRef" {
                        ensure(
                            child
                                .as_str()
                                .is_some_and(|reference| reference.starts_with('#')),
                            field,
                            "external schema references are forbidden",
                        )?;
                    }
                    local_refs(child, field, budget)?;
                }
            }
            Value::Array(array) => {
                for child in array {
                    local_refs(child, field, budget)?;
                }
            }
            _ => {}
        }
        Ok(())
    }
    local_refs(value, field, &mut 8192)
}

fn ensure(condition: bool, field: &str, reason: &str) -> Result<()> {
    if condition {
        Ok(())
    } else {
        Err(ProtocolError::InvalidManifest {
            field: field.to_owned(),
            reason: reason.to_owned(),
        })
    }
}
