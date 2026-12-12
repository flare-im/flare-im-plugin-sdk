//! Method parameters and results, and the event payloads the host sends.
use super::*;
use crate::manifest::SealedKind;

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
    /// The bridge methods authorized for this opening and supported by the host.
    pub methods: BTreeSet<BridgeMethod>,
    /// Secret input kinds the host's sealed panel supports.
    pub sealed_kinds: BTreeSet<SealedKind>,
    /// What the bundle saved with `ui.saveState` before the host destroyed
    /// it in the background.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saved_state: Option<Value>,
}

/// `sealed.run` parameters. The host supplies the sealed field itself.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SealedRunParams {
    pub operation: String,
    pub input: Map<String, Value>,
    pub command_id: String,
}

/// `flow.start` parameters.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FlowStartParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin_id: Option<String>,
    pub flow: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<Value>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FlowCompleteParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<Value>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum FlowStatus {
    Completed,
    Cancelled,
    Failed,
}

/// A journey's conclusion, delivered by `flow.start` or `flow.result`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FlowResult {
    pub status: FlowStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<Value>,
}

/// Open an owner-authorized image in the host using the bundle's protected slot.
/// Historical images can be opened after a restart or on another device.
/// PDFs and other non-image content cannot be previewed and return `unavailable`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiViewProtectedParams {
    pub file_id: String,
    /// The protected slot whose owner-scoped query authorizes this image.
    #[schemars(regex(pattern = r"^[A-Za-z0-9_]{1,64}$"))]
    pub upload: String,
}

/// `sealed.run` result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SealedRunResult {
    /// The operation's `data`. A `data.message` of a command is posted by
    /// the host as for a declarative action.
    pub data: Value,
    /// Commands: the id the host logged the command under.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command_id: Option<String>,
}

/// `ui.navigate` parameters: exactly one of `page` and `bundleRoute`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiNavigateParams {
    /// A page contribution id, or a relative page name for an alias target.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<String>,
    /// Omit for this plugin, or name a declared dependency or an `@alias`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin_id: Option<String>,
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

/// `host.capability` parameters, selected by the capability name.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HostCapabilityParams {
    pub name: NativeCapability,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub params: Option<Value>,
}

const MAX_HOST_CAPABILITY_PARAMS_BYTES: usize = 4096;
const MAX_REVISION_DECIMAL_BYTES: usize = 20;
const OPERATION_ID_PATTERN: &str = r"^[a-z][a-z0-9_-]*(?:\.[a-z][a-z0-9_-]*)+$";
const REVISION_PATTERN: &str = r"^[0-9]{1,20}$";

/// The bound input of a declarative reauthenticate action, sent by a web bundle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReauthenticateParams {
    #[schemars(length(min = 1, max = MAX_BRIDGE_ID_BYTES))]
    pub action: String,
    #[schemars(length(max = MAX_BRIDGE_ID_BYTES), regex(pattern = OPERATION_ID_PATTERN))]
    pub challenge_operation: String,
    #[schemars(length(max = MAX_BRIDGE_ID_BYTES), regex(pattern = OPERATION_ID_PATTERN))]
    pub complete_operation: String,
    /// An unsigned revision in decimal, as the declarative action receives it.
    #[schemars(regex(pattern = REVISION_PATTERN))]
    pub expected_revision: String,
    #[schemars(length(min = 1, max = MAX_BRIDGE_ID_BYTES))]
    pub purpose: String,
}

impl ReauthenticateParams {
    fn is_valid(&self) -> bool {
        let operation_ok = |id: &str| {
            id.len() <= MAX_BRIDGE_ID_BYTES
                && id.contains('.')
                && crate::manifest::is_identifier(id)
        };
        let text_ok = |text: &str| {
            !text.trim().is_empty()
                && text.len() <= MAX_BRIDGE_ID_BYTES
                && !text.chars().any(char::is_control)
        };
        text_ok(&self.action)
            && text_ok(&self.purpose)
            && operation_ok(&self.challenge_operation)
            && operation_ok(&self.complete_operation)
            && self.expected_revision.len() <= MAX_REVISION_DECIMAL_BYTES
            && self
                .expected_revision
                .bytes()
                .all(|byte| byte.is_ascii_digit())
            && self.expected_revision.parse::<u64>().is_ok()
    }
}

/// The signed upload slot used by a picker or capture capability.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BridgeUploadParams {
    #[schemars(regex(pattern = r"^[A-Za-z0-9_]{1,64}$"))]
    pub upload: String,
}

/// Capture uses the same slot plus an optional side for the host prompt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BridgeDocumentCaptureParams {
    #[schemars(regex(pattern = r"^[A-Za-z0-9_]{1,64}$"))]
    pub upload: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub side: Option<crate::ui::UiDocumentSide>,
}

impl HostCapabilityParams {
    pub fn upload(&self) -> Option<BridgeDocumentCaptureParams> {
        let value = self.params.as_ref()?;
        let params = match self.name {
            NativeCapability::DocumentCapture => {
                BridgeDocumentCaptureParams::deserialize(value).ok()?
            }
            NativeCapability::Camera
            | NativeCapability::SelectImage
            | NativeCapability::SelectFile => {
                let params = BridgeUploadParams::deserialize(value).ok()?;
                BridgeDocumentCaptureParams {
                    upload: params.upload,
                    side: None,
                }
            }
            _ => return None,
        };
        crate::ui::valid_name(&params.upload).then_some(params)
    }

    /// Read the typed input of a reauthenticate request, with all field bounds checked.
    pub fn reauthenticate(&self) -> Option<ReauthenticateParams> {
        if self.name != NativeCapability::Reauthenticate {
            return None;
        }
        let params = ReauthenticateParams::deserialize(self.params.as_ref()?).ok()?;
        params.is_valid().then_some(params)
    }

    pub(super) fn is_valid(&self) -> bool {
        self.params.as_ref().is_none_or(|params| {
            params.is_object()
                && serde_json::to_vec(params)
                    .is_ok_and(|bytes| bytes.len() <= MAX_HOST_CAPABILITY_PARAMS_BYTES)
        }) && match self.name {
            NativeCapability::Reauthenticate => self.reauthenticate().is_some(),
            NativeCapability::Camera
            | NativeCapability::SelectImage
            | NativeCapability::SelectFile
            | NativeCapability::DocumentCapture => self.upload().is_some(),
            _ => true,
        }
    }
}

impl JsonSchema for HostCapabilityParams {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "HostCapabilityParams".into()
    }

    fn json_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        use NativeCapability::{Camera, DocumentCapture, Reauthenticate, SelectFile, SelectImage};
        let named_schema = |capability: NativeCapability, params: schemars::Schema| {
            schemars::json_schema!({
                "type": "object",
                "properties": {"name": {"const": capability.name()}, "params": params},
                "required": ["name", "params"],
                "additionalProperties": false
            })
        };
        let other_capabilities: Vec<_> = NativeCapability::ALL
            .iter()
            .copied()
            .filter(|name| {
                !matches!(
                    name,
                    Reauthenticate | Camera | DocumentCapture | SelectFile | SelectImage
                )
            })
            .map(NativeCapability::name)
            .collect();
        let upload = generator.subschema_for::<BridgeUploadParams>();
        schemars::json_schema!({
            "description": "Host capability parameters, selected by name.",
            "oneOf": [
                named_schema(Reauthenticate, generator.subschema_for::<ReauthenticateParams>()),
                named_schema(DocumentCapture, generator.subschema_for::<BridgeDocumentCaptureParams>()),
                named_schema(Camera, upload.clone()),
                named_schema(SelectImage, upload.clone()),
                named_schema(SelectFile, upload),
                {
                    "type": "object",
                    "properties": {
                        "name": {"enum": other_capabilities},
                        "params": {"type": ["object", "null"], "additionalProperties": true}
                    },
                    "required": ["name"],
                    "additionalProperties": false
                }
            ]
        })
    }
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

/// A completed slot upload. File bytes and URLs never reach the bundle here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BridgeUploadResult {
    pub file_id: String,
    pub content_type: String,
    pub size: u64,
}

/// The value returned by `host.capability`; the requested capability determines its shape.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum HostCapabilityResult {
    File(BridgeUploadResult),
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
    /// A `data:image/…` address: the host inlines the image, since a bundle's
    /// CSP loads only `data:` and `blob:` images.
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

/// Event topics.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
pub enum BridgeEvent {
    /// [`BridgeTheme`].
    #[serde(rename = "theme.changed")]
    ThemeChanged,
    /// [`LocaleChangedPayload`].
    #[serde(rename = "locale.changed")]
    LocaleChanged,
    /// [`VisibilityChangedPayload`].
    #[serde(rename = "visibility.changed")]
    VisibilityChanged,
    /// `{}`: the plugin's catalog entry changed; re-read what depends on it.
    #[serde(rename = "catalog.changed")]
    CatalogChanged,
    /// [`LifecycleRevokedPayload`]; always delivered, subscribed or not. The
    /// host closes the bundle right after.
    #[serde(rename = "lifecycle.revoked")]
    LifecycleRevoked,
    /// [`EntityStatePayload`]: shared state of one of this plugin's entities.
    #[serde(rename = "entity.state")]
    EntityState,
    /// The [`FlowResult`] of a journey recovered after an interruption.
    #[serde(rename = "flow.result")]
    FlowResult,
}

impl BridgeEvent {
    pub const ALL: &'static [Self] = &[
        Self::ThemeChanged,
        Self::LocaleChanged,
        Self::VisibilityChanged,
        Self::CatalogChanged,
        Self::LifecycleRevoked,
        Self::EntityState,
        Self::FlowResult,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Self::ThemeChanged => "theme.changed",
            Self::LocaleChanged => "locale.changed",
            Self::VisibilityChanged => "visibility.changed",
            Self::CatalogChanged => "catalog.changed",
            Self::LifecycleRevoked => "lifecycle.revoked",
            Self::EntityState => "entity.state",
            Self::FlowResult => "flow.result",
        }
    }
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|event| event.name() == name)
    }
}
