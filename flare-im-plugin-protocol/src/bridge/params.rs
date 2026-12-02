//! Method parameters and results, and the event payloads the host sends.
use super::*;

/// `host.hello` parameters.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HelloParams {
    /// The SDK and its version (`plugin-web-sdk/1.0.0`), for diagnostics.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sdk: Option<String>,
}

/// `host.hello` result: the context of this opening.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HelloResult {
    /// The bridge the host speaks.
    pub bridge: u32,
    pub plugin_id: String,
    pub version: String,
    pub contribution_id: String,
    /// The route opened ([`crate::ui::UiBundleRef::route`]).
    pub route: String,
    /// Page arguments, or the card payload of a detail.
    #[serde(default)]
    pub arguments: Map<String, Value>,
    pub locale: String,
    pub theme: BridgeTheme,
    pub presentation: BridgePresentation,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conversation: Option<BridgeConversation>,
    /// The granted permissions ([`BridgeGrant::permissions`]).
    pub permissions: BTreeSet<BridgePermission>,
    /// The granted capabilities ([`BridgeGrant::capabilities`]).
    #[serde(default)]
    pub capabilities: BTreeSet<NativeCapability>,
    /// What the bundle saved with `ui.saveState` before the host destroyed
    /// it in the background.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saved_state: Option<Value>,
}

/// `plugin.query` parameters.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PluginQueryParams {
    /// Wire id of a query operation of the plugin.
    pub operation: String,
    /// An object, at most [`MAX_UI_ACTION_INPUT_BYTES`] serialized.
    #[serde(default = "empty_object")]
    pub input: Value,
}

/// `plugin.command` parameters.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PluginCommandParams {
    pub operation: String,
    #[serde(default = "empty_object")]
    pub input: Value,
    /// The id of an earlier attempt whose result is unknown, to recover it
    /// from the host's command log; new commands leave it out and the host
    /// generates one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command_id: Option<String>,
}

/// `plugin.query` and `plugin.command` result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PluginOperationResult {
    /// The operation's `data`. A `data.message` of a command is posted by
    /// the host as for a declarative action.
    pub data: Value,
    /// Commands: the id the host logged the command under.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command_id: Option<String>,
}

pub(crate) fn empty_object() -> Value {
    Value::Object(Map::new())
}

/// `ui.navigate` parameters: exactly one of `page` and `bundleRoute`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiNavigateParams {
    /// A page contribution id of this plugin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<String>,
    /// Page arguments.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arguments: Option<Map<String, Value>>,
    /// A route of this bundle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bundle_route: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiCloseParams {
    /// A composer form: the operation result whose `data.message` the host
    /// posts. Ignored elsewhere.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiSetTitleParams {
    pub title: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum UiToastKind {
    #[default]
    Info,
    Success,
    Error,
}

impl UiToastKind {
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "info" => Some(Self::Info),
            "success" => Some(Self::Success),
            "error" => Some(Self::Error),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiToastParams {
    pub message: String,
    #[serde(default)]
    pub kind: UiToastKind,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiConfirmParams {
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirm_label: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub destructive: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiConfirmResult {
    pub confirmed: bool,
}

impl UiConfirmResult {
    /// Read as its derived `Deserialize` would.
    pub fn read(value: Value) -> Option<Self> {
        let mut f = Fields::new(value, &["confirmed"])?;
        match f.take("confirmed")? {
            Value::Bool(confirmed) => Some(Self { confirmed }),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiResizeParams {
    /// CSS pixels, `1..=MAX_BRIDGE_RESIZE_HEIGHT`; sheets only.
    pub height: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiOpenExternalParams {
    /// `https` only ([`is_https_url`]); the host asks the viewer first and
    /// opens the system browser (D-13).
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiSaveStateParams {
    /// At most [`MAX_BRIDGE_SAVED_STATE_BYTES`] serialized; returned in the
    /// next `host.hello` of the same opening.
    pub state: Value,
}

/// `host.capability` parameters: the capability and its parameters as a
/// declarative action gives them ([`crate::ui::NativeParams`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HostCapabilityParams {
    pub name: NativeCapability,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub params: Option<Value>,
}

/// A QR code captured by the host. The wire carries a format and bounded plain text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BridgeScanResult {
    pub format: BridgeScanFormat,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum BridgeScanFormat {
    Qr,
}

/// The value returned by `host.capability`; the requested capability determines its shape.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum HostCapabilityResult {
    File(crate::ui::UiFileReference),
    Scan(BridgeScanResult),
    Location {
        location: crate::ui::UiLocationValue,
    },
    Operation {
        data: Value,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PeopleResolveParams {
    /// At most [`MAX_BRIDGE_PEOPLE`].
    pub user_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BridgePerson {
    pub user_id: String,
    pub display_name: String,
    /// A `blob:` address.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar: Option<String>,
}

/// `people.resolve` result: the users the caller may see, others left out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PeopleResolveResult {
    pub people: Vec<BridgePerson>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MediaReadParams {
    /// A file the plugin uploaded privately.
    pub file_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MediaReadResult {
    /// The file as a `data:` address from the host, at most 4 MiB (the
    /// bundle file limit); the plugin web SDK hands the bundle a `blob:`
    /// address made from it.
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
}

/// `storage.get` and `storage.remove` parameters.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StorageKeyParams {
    pub key: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StorageGetResult {
    /// `null` when the key is not set.
    pub value: Value,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StorageSetParams {
    pub key: String,
    /// At most [`MAX_BRIDGE_STORAGE_VALUE_BYTES`] serialized.
    pub value: Value,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StorageKeysParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prefix: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StorageKeysResult {
    pub keys: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ClipboardWriteParams {
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EventsSubscribeParams {
    pub topics: BTreeSet<BridgeEvent>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum DiagLevel {
    Debug,
    Info,
    Warn,
    Error,
}

impl DiagLevel {
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "debug" => Some(Self::Debug),
            "info" => Some(Self::Info),
            "warn" => Some(Self::Warn),
            "error" => Some(Self::Error),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DiagLogParams {
    pub level: DiagLevel,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LocaleChangedPayload {
    pub locale: String,
}

impl LocaleChangedPayload {
    /// Read as its derived `Deserialize` would.
    pub fn read(value: Value) -> Option<Self> {
        Some(Self {
            locale: Fields::new(value, &["locale"])?.string("locale")?,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VisibilityChangedPayload {
    pub visible: bool,
}

impl VisibilityChangedPayload {
    /// Read as its derived `Deserialize` would.
    pub fn read(value: Value) -> Option<Self> {
        match Fields::new(value, &["visible"])?.take("visible")? {
            Value::Bool(visible) => Some(Self { visible }),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RevokeReason {
    /// The platform withdrew the bundle.
    Withdrawn,
    /// The platform suspended the plugin.
    Suspended,
    /// The application disabled or uninstalled the plugin.
    Disabled,
    /// The catalog no longer selects this bundle for the contribution (a
    /// version change, L3 turned off).
    Replaced,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LifecycleRevokedPayload {
    pub reason: RevokeReason,
}

/// `entity.state` payload: the shared state Core relays for an entity of
/// this plugin ([`crate::state::SharedState`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EntityStatePayload {
    pub entity: String,
    pub version: u64,
    pub values: Map<String, Value>,
}
