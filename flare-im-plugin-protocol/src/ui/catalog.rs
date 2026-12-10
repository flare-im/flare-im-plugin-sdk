//! The client catalog: plugins, unavailable plugins and plugin messages.
use super::*;

/// A conditional catalog read. The first read sends an explicit null digest.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiCatalogRequest {
    #[serde(deserialize_with = "deserialize_descriptor")]
    pub descriptor: ClientUiDescriptor,
    #[serde(deserialize_with = "deserialize_catalog_digest")]
    pub digest: Option<String>,
}

fn deserialize_descriptor<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> std::result::Result<ClientUiDescriptor, D::Error> {
    ClientUiDescriptor::from_value(&Value::deserialize(deserializer)?)
        .map_err(serde::de::Error::custom)
}

fn deserialize_catalog_digest<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> std::result::Result<Option<String>, D::Error> {
    let digest = Option::<String>::deserialize(deserializer)?;
    if digest
        .as_deref()
        .is_some_and(|digest| !crate::manifest::is_sha256_digest(digest))
    {
        return Err(serde::de::Error::custom("invalid catalog digest"));
    }
    Ok(digest)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum UiCatalogResponse {
    Unchanged(UiCatalogUnchanged),
    Full(UiCatalogFull),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiCatalogFull {
    pub digest: String,
    pub catalog: UiCatalog,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiCatalogUnchanged {
    #[serde(deserialize_with = "deserialize_unchanged")]
    unchanged: bool,
    pub version: u64,
    pub valid_until_ms: i64,
}

impl UiCatalogUnchanged {
    pub fn new(version: u64, valid_until_ms: i64) -> Self {
        Self {
            unchanged: true,
            version,
            valid_until_ms,
        }
    }
}

fn deserialize_unchanged<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> std::result::Result<bool, D::Error> {
    if bool::deserialize(deserializer)? {
        Ok(true)
    } else {
        Err(serde::de::Error::custom("expected unchanged: true"))
    }
}

/// A plugin as clients read it in the [`UiCatalog`].
///
/// New presentation abilities use a new contribution kind. Optional authority
/// metadata is emitted only for plugins declaring the corresponding new surface;
/// older strict readers drop that plugin rather than infer missing authority.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ClientPlugin {
    pub plugin_id: String,
    pub version: String,
    pub manifest_digest: String,
    pub grant_revision: u64,
    pub extensions: ClientExtensions,
    pub operations: BTreeSet<String>,
    /// Signed HTTP bindings of approved operations, keyed by wire operation.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub http_routes: BTreeMap<String, crate::manifest::HttpBinding>,
    /// Public error declarations from this plugin's approved manifest.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub errors: Vec<crate::manifest::PluginErrorDeclaration>,
    /// Authorized operations whose signed descriptor is read-only. Missing
    /// metadata from an older Core never grants command-observation authority.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub query_operations: BTreeSet<String>,
    /// Authorized operations only a native host flow may call, never a
    /// bundle command: the operations the signed manifest marks `transient`
    /// (reauthentication uses this set), and, for
    /// a plugin that declares the
    /// `reauthenticate` capability, its approved commands whose signed input
    /// schema has no command identity. Missing from an older Core: no order
    /// can be confirmed and no reauthentication can run.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub transient_operations: BTreeSet<String>,
    /// Confidential fields of authorized commands, from the signed manifest.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub sealed_operations: BTreeMap<String, crate::manifest::SealedField>,
    /// Journey references this plugin may use in this catalog. Keep the caller's
    /// reference spelling (including aliases and omitted self plugin ids).
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub flow_targets: BTreeSet<crate::manifest::FlowRef>,
    /// Reachable dependency plugin IDs and resolved aliases for navigation.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub navigation_targets: BTreeSet<String>,
    /// Bindings that resolved in this application's catalog. Keys omit the
    /// leading `@` and values are concrete plugin IDs.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub dependency_aliases: BTreeMap<String, String>,
    /// The client-visible subset of the application configuration
    /// ([`crate::PluginManifest::client_visible_configuration`]).
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub configuration: Map<String, Value>,
}
/// The data a composer-action document is resolved against, and its form
/// validated and its action input bound over: `{"config": configuration}`,
/// the plugin's client-visible configuration under [`COMPOSER_CONFIG_KEY`]
/// (`{"config": {}}` when there is none). So an input's `defaultPath` or
/// `maxPath` reads `/config/<key>`, and falls back to the declared value while
/// the application has not configured that key. No message payload or state layer
/// takes part.
pub fn composer_data(configuration: &Map<String, Value>) -> Value {
    let mut data = Map::new();
    data.insert(
        COMPOSER_CONFIG_KEY.into(),
        Value::Object(configuration.clone()),
    );
    Value::Object(data)
}
impl ClientPlugin {
    /// The signed user route of an operation approved in this projection.
    pub fn user_http_route(&self, operation: &str) -> Option<&crate::manifest::HttpBinding> {
        self.http_routes.get(operation).filter(|route| {
            route.audience == crate::manifest::HttpAudience::User
                && self.operations.contains(operation)
        })
    }

    /// The catalog entry of the web bundle `id`
    /// ([`ClientExtensions::web_bundles`]: listed only when a selected
    /// variant opens it, with `urls`, `files` and the approved bridge
    /// `permissions`).
    pub fn web_bundle(&self, id: &str) -> Option<&crate::bundle::WebBundleDecl> {
        self.extensions.web_bundle(id)
    }
    /// [`composer_data`] of this plugin's configuration.
    pub fn composer_data(&self) -> Value {
        composer_data(&self.configuration)
    }
    /// The data `contribution` (one of this plugin's) is resolved against:
    /// [`Self::composer_data`] for a composer-action, otherwise the payload
    /// under its state layers ([`UiStateLayers::merge`]).
    pub fn document_data(
        &self,
        contribution: &UiContribution,
        payload: &Value,
        layers: UiStateLayers<'_>,
    ) -> Value {
        if contribution.kind == UiContributionKind::ComposerAction {
            self.composer_data()
        } else {
            layers.merge(contribution, payload)
        }
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiCatalog {
    pub app_id: String,
    pub version: u64,
    pub valid_until_ms: i64,
    pub plugins: Vec<ClientPlugin>,
    /// Plugins of this application the viewer cannot use, with the reason, so a
    /// card of one says why it is inert ("plugin disabled") instead of
    /// nothing. A plugin in neither list resolves as `not_installed`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unavailable: Vec<UiUnavailablePlugin>,
}

impl UiCatalog {
    /// The visible content of this application can stay identical across lease or version changes.
    pub fn digest(&self) -> Result<String> {
        let content = serde_json::to_vec(&(&self.app_id, &self.plugins, &self.unavailable))
            .map_err(|_| ProtocolError::InvalidJson)?;
        Ok(crate::runtime::digest_bytes(&content))
    }
}

/// A plugin listed in [`UiCatalog::unavailable`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiUnavailablePlugin {
    pub plugin_id: String,
    pub reason: UiUnavailableReason,
}
/// Why a plugin view is inert ([`ResolvedPluginView::unavailable_reason`]).
/// Kits show a reason text and the envelope's
/// [`PluginMessage::display_name`] with the summary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum UiUnavailableReason {
    /// Installed but disabled for the app.
    Disabled,
    /// Not installed for the application (or uninstalled).
    NotInstalled,
    /// This client build cannot show the contribution: its `minClient` is
    /// above the build, no variant fits the client's descriptor, or the
    /// client could not read it. The view carries `minBuild` when the
    /// plugin names one; hosts offer the update when that build exists.
    UpgradeRequired,
    /// Installed and enabled, but not for this viewer.
    NoPermission,
    /// The plugin does not support this client platform.
    UnsupportedPlatform,
    /// The card's contribution, schema version or document is not one the
    /// installed version understands (an upgrade of this client would not
    /// help: see `upgrade_required`).
    IncompatibleVersion,
    /// The catalog could not be read; the card shows its summary until it can.
    CatalogUnreachable,
    /// A copy of a card that is not the one bound to its entity (forged or
    /// forwarded): its content is shown, read-only. The only reason with
    /// `available: true`.
    UnboundCopy,
}
/// A plugin card in a conversation. Besides cards the host builds itself, an
/// operation result may carry one as `data.message` (see [`Self::from_result`]):
/// the host then sends it to the conversation the action ran in as a plugin
/// message, with a client message id that is stable for that action, and every
/// receiver renders it through the plugin's message-content contribution.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PluginMessage {
    pub plugin_id: String,
    pub contribution_id: String,
    pub schema_version: u32,
    pub summary: String,
    pub payload: Value,
    /// The plugin's name, written by the platform when it posts the card (in
    /// the application's default language), for inert cards to say whose card it
    /// is. Display text only, at most [`MAX_PLUGIN_DISPLAY_NAME_BYTES`] bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
}
/// Bytes of [`PluginMessage::display_name`].
pub const MAX_PLUGIN_DISPLAY_NAME_BYTES: usize = 64;
impl PluginMessage {
    /// The message a successful operation result of `plugin_id` asks the host to
    /// post: `data.message`, only when it is a valid message of that same plugin.
    /// Anything else (absent, malformed, another plugin's card) posts nothing.
    pub fn from_result(plugin_id: &str, data: &Value) -> Option<Self> {
        let message: Self = crate::json::from_value(data.get("message")?.clone()).ok()?;
        (message.plugin_id == plugin_id && message.validate().is_ok()).then_some(message)
    }
    pub fn validate(&self) -> Result<()> {
        let identifier = |id: &str| {
            !id.is_empty()
                && id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
        };
        if !identifier(&self.plugin_id)
            || self.plugin_id.len() > 128
            || !identifier(&self.contribution_id)
            || self.contribution_id.len() > 160
            || !self
                .contribution_id
                .starts_with(&format!("{}.", self.plugin_id))
            || self.schema_version != 1
            || self.summary.len() > 1024
            || self.summary.chars().any(char::is_control)
            || self.display_name.as_deref().is_some_and(|name| {
                name.trim().is_empty()
                    || name.len() > MAX_PLUGIN_DISPLAY_NAME_BYTES
                    || name.chars().any(char::is_control)
            })
            || !self.payload.is_object()
            || serde_json::to_vec(self).map_or(true, |v| v.len() > 65536)
        {
            return Err(ProtocolError::Denied("invalid plugin message"));
        }
        Ok(())
    }
}
/// The viewer's own state of a card: what a plugin returns for the message an
/// action came from (`data.messageState`), and what a contribution's
/// [`UiViewerState`] read returns. Clients keep the highest version per
/// message and overlay `values` on the payload before resolving: it is the
/// local layer of [`UiStateLayers`]. It grants nothing: every action is still
/// authorized by the plugin.
///
/// At most 16 keys `[A-Za-z0-9_]{1,64}` and 4 KiB; values are scalars (strings
/// up to 1024 bytes, such as the viewer's own entry text), or arrays of up to
/// 100 strings (each up to 256 bytes) or of up to 100 numbers (such as the
/// indices of `mySelection`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PluginMessageState {
    pub version: u64,
    /// The shared-state version (of the card's entity) these values were
    /// computed from. While it is at least the applied shared version, local
    /// keys replace shared keys of the same name; once the shared layer is
    /// newer they do not (see [`UiStateLayers`]). Absent counts as 0: stale
    /// against any shared layer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub based_on_version: Option<u64>,
    pub values: Map<String, Value>,
}
impl PluginMessageState {
    pub const MAX_KEYS: usize = 16;
    pub const MAX_BYTES: usize = 4096;
    /// Bytes of a string value.
    pub const MAX_STRING_BYTES: usize = 1024;
    /// Bytes of a string inside an array value.
    pub const MAX_ITEM_BYTES: usize = 256;
    pub fn validate(&self) -> Result<()> {
        let text = |s: &str, max: usize| s.len() <= max && !s.chars().any(char::is_control);
        let valid_value = |value: &Value| match value {
            Value::Null | Value::Bool(_) | Value::Number(_) => true,
            Value::String(s) => text(s, Self::MAX_STRING_BYTES),
            Value::Array(items) => {
                items.len() <= 100
                    && (items
                        .iter()
                        .all(|i| i.as_str().is_some_and(|s| text(s, Self::MAX_ITEM_BYTES)))
                        || items.iter().all(Value::is_number))
            }
            Value::Object(_) => false,
        };
        if self.values.len() > Self::MAX_KEYS
            || self.based_on_version.is_some_and(|v| v > i64::MAX as u64)
            || self
                .values
                .iter()
                .any(|(key, value)| !crate::state::valid_state_key(key) || !valid_value(value))
            || serde_json::to_vec(self).map_or(true, |v| v.len() > Self::MAX_BYTES)
        {
            return Err(ProtocolError::Denied("invalid plugin message state"));
        }
        Ok(())
    }
    /// Whether these values were computed from `shared_version` or a newer
    /// one (always, when there is no shared layer: version 0).
    pub fn is_fresh_against(&self, shared_version: u64) -> bool {
        self.based_on_version.unwrap_or(0) >= shared_version
    }
    /// This layer with `basedOnVersion` at most `latest_shared_version`, the
    /// newest shared version the caller knows of for the card. The version
    /// comes from the plugin; capped, a plugin cannot pin its local layer
    /// fresh against shared layers it has not published yet.
    pub fn capped_at(mut self, latest_shared_version: u64) -> Self {
        if let Some(based_on) = &mut self.based_on_version {
            *based_on = (*based_on).min(latest_shared_version);
        }
        self
    }
    /// Shallow overlay: a value replaces the top-level payload key, null removes it.
    pub fn merge_into(&self, payload: &Value) -> Value {
        crate::state::overlay(payload, &self.values)
    }
}
