//! UI contributions and their kinds, scan handlers, data policy and the artifact.
use super::*;

/// Order of a contribution that declares none.
pub const DEFAULT_UI_ORDER: i32 = 1000;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiContribution {
    pub kind: UiContributionKind,
    pub id: String,
    #[serde(default, skip_serializing_if = "is_unversioned")]
    pub schema_version: u32,
    #[serde(default, skip_serializing_if = "is_empty_document")]
    pub schema: crate::ui::UiDocument,
    #[serde(default)]
    pub required_permissions: Vec<String>,
    /// Flow only: the id of a page contribution of this plugin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry: Option<String>,
    /// Flow only: the JSON Schema for the caller's input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_schema: Option<Value>,
    /// Flow only: the JSON Schema for the result's output.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_schema: Option<Value>,
    /// Name in the design kit's icon registry. Presentation only: a kit that
    /// does not know the name shows its generic plugin icon.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(length(max = UI_ICON_MAX_LEN), regex(pattern = UI_ICON_PATTERN))]
    pub icon: Option<String>,
    /// Ascending position among entries of the same kind (default 1000). Hosts
    /// list plugin entries after their built-in ones; ties sort by title.
    #[serde(
        default = "default_ui_order",
        skip_serializing_if = "is_default_ui_order"
    )]
    #[schemars(extend("default" = DEFAULT_UI_ORDER))]
    pub order: i32,
    /// composer-action only: position on the first screen of the default panel.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1))]
    pub first_screen_rank: Option<u16>,
    /// message-content only: JSON pointer into the card payload whose value
    /// (string or integer) is the plugin entity id, e.g. `/pollId`. Core binds
    /// `(application, pluginId, entity)` to the message when it is stored, which is
    /// what lets the plugin publish [`crate::state::SharedState`] for it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entity_path: Option<String>,
    /// message-content only: whether hosts offer "forward" on this card
    /// (default false: plugin cards are bound to their conversation).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub forwardable: bool,
    /// composer-action only: who sees the entry. Presentation only; the
    /// plugin still authorizes every invocation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audience: Option<crate::ui::UiAudience>,
    /// composer-action only: the host action the entry stands for, such as
    /// `audioCall`. A host lists the entry only while it offers that action
    /// for this plugin and runs it natively instead of opening the
    /// contribution; a host without it hides the entry. Presentation only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(length(max = UI_CLIENT_ACTION_MAX_LEN), regex(pattern = UI_CLIENT_ACTION_PATTERN))]
    pub client_action: Option<String>,
    /// message-content only: the "view all" document and the operation that
    /// returns its data.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<crate::ui::UiDetail>,
    /// message-content only: the viewer's own layer of the card, read in the
    /// background by the core SDK while the card is presented (see
    /// [`crate::ui::UiViewerState`]). Its operation must be a declared
    /// `query`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub viewer_state: Option<crate::ui::UiViewerState>,
    /// message-content only, with `entityPath`: the operation Core calls
    /// with a platform system ticket when the card bound to an entity goes
    /// away (see [`UiEntityLifecycle`]). A card with `entityPath` and no
    /// `unbound` operation is valid; [`PluginManifest::warnings`] reports it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entity_lifecycle: Option<UiEntityLifecycle>,
    /// account-entry only: a scalar read from a `query` operation result and
    /// shown as the entry's subtitle (a wallet balance). Hosts call it on
    /// demand; listing entries never calls it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<crate::ui::UiEntrySummary>,
    /// composer-action only: a `query` whose result says whether the entry
    /// can be used now (see [`crate::ui::UiEntryAvailability`]). Without it
    /// the entry is always listed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub availability: Option<crate::ui::UiEntryAvailability>,
    /// page only: the `query` operation whose result the page document is
    /// resolved against, its input bound from the page arguments, and its
    /// paging (see [`crate::ui::UiPageSource`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<crate::ui::UiPageSource>,
    /// page only: `2..=4` sibling pages of this plugin shown as tabs (this
    /// page among them, each declaring the same tabs), such as received and
    /// sent records. Presentation only; resolved as
    /// [`crate::ui::ResolvedPluginView::tabs`]. The same for every variant.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[schemars(length(max = crate::ui::MAX_UI_PAGE_TABS))]
    pub tabs: Vec<crate::ui::UiPageTab>,
    /// scan-handler only: the approved route, read-only resolver and pages.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scan: Option<UiScanHandler>,
    /// Sample data the marketplace renders this contribution with: an object
    /// of at most [`MAX_UI_PREVIEW_BYTES`]. Never read at run time; hosts
    /// leave it out of the client catalog.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview: Option<Value>,
    /// Ordered presentations of this contribution (at most
    /// [`crate::ui::MAX_UI_VARIANTS`]): Core sends a client the first one
    /// its descriptor satisfies ([`UiContribution::select`]). Without
    /// variants the contribution is its own single presentation. Never in
    /// the client catalog.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub variants: Vec<crate::ui::UiContributionVariant>,
    /// The lowest build per platform that shows this contribution; a lower
    /// build gets an upgrade placeholder. Platforms not listed have no
    /// floor. Never in the client catalog.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub min_client: BTreeMap<ClientPlatform, u64>,
    /// Catalog only, set by Core: the id of the variant this contribution
    /// was expanded from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variant: Option<String>,
    /// Catalog only, set by Core: this is an upgrade placeholder; the client
    /// shows it as `upgrade_required`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upgrade: Option<crate::ui::UiUpgrade>,
    /// Catalog only, from the selected variant: the web bundle that presents
    /// this contribution ([`crate::ui::UiBundleRef`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bundle: Option<crate::ui::UiBundleRef>,
}

/// What Core tells a plugin about the card bound to one of its entities.
///
/// Core invokes `unbound` with a platform system ticket (its own call domain,
/// verified by the plugin host; never a user ticket) and the input
/// `{entity, reason, serverMsgId?}`, `reason` one of
/// [`UNBOUND_REASON_RECALLED`] (the bound card was recalled) and
/// [`UNBOUND_REASON_POST_FAILED`] (the platform could not post the card).
/// Delivery is at least once: plugins handle it idempotently per entity (a
/// poll is cancelled, a red packet refunded at once).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiEntityLifecycle {
    /// Wire operation declared by the plugin.
    pub unbound: String,
}
/// [`UiEntityLifecycle::unbound`] reason: the bound card was recalled.
pub const UNBOUND_REASON_RECALLED: &str = "recalled";
/// [`UiEntityLifecycle::unbound`] reason: the platform's post of the card
/// failed for good.
pub const UNBOUND_REASON_POST_FAILED: &str = "post_failed";

/// A non-fatal finding of [`PluginManifest::warnings`]: publishing proceeds,
/// tooling shows it to the author.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ManifestWarning {
    pub field: String,
    pub reason: String,
}

fn is_unversioned(version: &u32) -> bool {
    *version == 0
}

pub(super) fn is_empty_document(document: &crate::ui::UiDocument) -> bool {
    document == &crate::ui::UiDocument::default()
}

fn default_ui_order() -> i32 {
    DEFAULT_UI_ORDER
}

fn is_default_ui_order(order: &i32) -> bool {
    *order == DEFAULT_UI_ORDER
}

impl UiContribution {
    /// The entity id of a card payload: the string or integer at
    /// [`Self::entity_path`], when it is a valid entity id.
    pub fn entity_of(&self, payload: &Value) -> Option<String> {
        let id = match payload.pointer(self.entity_path.as_deref()?)? {
            Value::String(id) => id.clone(),
            Value::Number(n) if n.is_u64() || n.is_i64() => n.to_string(),
            _ => return None,
        };
        crate::state::valid_entity_id(&id).then_some(id)
    }
}

/// Whether `value` is a well-formed kit icon name (see [`UI_ICON_PATTERN`]).
pub fn is_ui_icon_name(value: &str) -> bool {
    value.len() <= UI_ICON_MAX_LEN
        && value.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
        && value.split('-').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum UiContributionKind {
    MessageContent,
    MessageAction,
    ConversationMenu,
    ComposerAction,
    Page,
    /// An entry of the "Me" (account) screen, such as a wallet: its title,
    /// translations and target come from its document, which holds no fields,
    /// blocks or inputs and exactly one action targeting a `page`
    /// contribution of the same plugin. `icon` and `order` place it; an
    /// optional `summary` names a `query` whose result gives a subtitle.
    AccountEntry,
    /// An exact, approved scan route resolved by this plugin's query.
    ScanHandler,
    /// A user journey launched through one of this plugin's pages.
    Flow,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiScanHandler {
    #[schemars(regex(pattern = "^[a-z][a-z0-9]{1,4}$"))]
    pub route_key: String,
    pub resolve: String,
    #[schemars(length(min = 1, max = 8))]
    pub pages: Vec<String>,
    /// Empty means every source. This narrows presentation, never authorization.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sources: Vec<UiScanSource>,
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "lowercase")]
pub enum UiScanSource {
    Camera,
    Album,
    Link,
    Chat,
    Paste,
}

impl UiScanHandler {
    pub fn validate(&self) -> Result<()> {
        ensure(
            (2..=5).contains(&self.route_key.len())
                && self.route_key.as_bytes()[0].is_ascii_lowercase()
                && self
                    .route_key
                    .bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()),
            "clientExtensions.contributions.scan.routeKey",
            "expected 2 to 5 lowercase ASCII letters or digits, starting with a letter",
        )?;
        ensure(
            (1..=8).contains(&self.pages.len())
                && self.pages.iter().collect::<BTreeSet<_>>().len() == self.pages.len()
                && self.sources.iter().collect::<BTreeSet<_>>().len() == self.sources.len(),
            "clientExtensions.contributions.scan",
            "expected 1 to 8 unique pages and unique sources",
        )
    }
}
impl UiContributionKind {
    /// Every kind, in declaration order: the vocabulary source of
    /// [`crate::ui::engine_vocabulary`].
    pub const ALL: &'static [Self] = &[
        Self::MessageContent,
        Self::MessageAction,
        Self::ConversationMenu,
        Self::ComposerAction,
        Self::Page,
        Self::AccountEntry,
        Self::ScanHandler,
        Self::Flow,
    ];
    /// The wire name (`message-content`, ...).
    pub fn name(self) -> &'static str {
        match self {
            Self::MessageContent => "message-content",
            Self::MessageAction => "message-action",
            Self::ConversationMenu => "conversation-menu",
            Self::ComposerAction => "composer-action",
            Self::Page => "page",
            Self::AccountEntry => "account-entry",
            Self::ScanHandler => "scan-handler",
            Self::Flow => "flow",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DataPolicy {
    #[serde(default)]
    pub app_isolation: AppIsolation,
    #[serde(default)]
    pub uninstall_behavior: UninstallBehavior,
    #[serde(default)]
    pub migration_policy: MigrationPolicy,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum AppIsolation {
    #[default]
    Required,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum UninstallBehavior {
    #[default]
    Retain,
    ExportThenRetain,
    DeleteByRequest,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum MigrationPolicy {
    /// The version runs on the previous version's database as it is.
    #[default]
    None,
    /// The version migrates the database; the previous version no longer starts on it.
    Versioned,
}

/// The server program a grpc or wasm plugin runs: the package's `server/plugin` entry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PluginArtifact {
    /// `sha256:<hex>` of the `server/plugin` entry.
    pub digest: String,
}
