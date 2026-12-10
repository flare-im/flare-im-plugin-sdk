//! Table, media and layout blocks: rows, protected media, sections, stats, charts, images, QR, hero, steps, banners and timelines.
use super::*;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum UiColumnFormat {
    #[default]
    Text,
    /// Epoch milliseconds; the host formats it.
    Time,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiColumn {
    pub label: String,
    /// Inside a row.
    pub path: String,
    /// Labels for enumerated cell values (`0..=32`), words or words with a
    /// tone ([`UiValueLabel`]), translated through `texts`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub values: BTreeMap<String, UiValueLabel>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub format: UiColumnFormat,
    /// How the value reads, as for a field; its paths read the row. Takes the
    /// place of `format` and `values`, which stay at their defaults.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value_format: Option<UiFieldFormat>,
}

/// How a host draws a rows block. A host that cannot draw cards draws the table.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum UiRowsPresentation {
    #[default]
    Table,
    /// One card per row: the first column is the title, the second the
    /// description, the others its details, the row actions its control.
    Cards,
}

/// A list of rows. On an admin page the host calls `source` with the filter
/// values plus `cursor` (empty for the first page), resolves the document
/// against the result, and pages with the cursor at `cursorPath` until it is
/// empty or absent. On a page `source` is the page's source operation and the
/// rows page with the page ([`super::super::UiPageSource`]; no `cursorPath` of their
/// own); filter values join the source input. The filters are the inputs
/// listed in `filters`, or every document input when `filters` is absent; the
/// other inputs belong to action forms.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiRowsBlock {
    /// Wire operation declared by the plugin.
    pub source: String,
    /// Array of row objects; at most 100 are resolved.
    pub path: String,
    /// Inside a row: its stable key (scalar); rows without one are skipped.
    pub key_path: String,
    /// `1..=12`.
    pub columns: Vec<UiColumn>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor_path: Option<String>,
    /// `0..=4` ids of document actions with operation or page targets
    /// (`0..=8` on an admin page, [`UiDocumentLimits`]). Their
    /// `hiddenWhen` and declared input read the row; the block owns them. A
    /// page target opens that page with the row's bound input as its
    /// arguments (on an admin page: another admin page of the plugin, the
    /// bound input its filters).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub actions: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub empty_text: Option<String>,
    /// Ids of the document inputs that are filters (unique, at most
    /// [`super::super::MAX_UI_INPUTS`]). Absent:
    /// every input is a filter; `[]`: none is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filters: Option<Vec<String>>,
    /// A badge for each row, as for entries ([`UiValueLabels`], read inside
    /// the row).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value_labels: Option<UiValueLabels>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub presentation: UiRowsPresentation,
    /// Rows go under day headings (today, yesterday, a date) in the viewer's
    /// time zone, by the first `time` column; consecutive rows of one day
    /// share a heading, so the plugin sends them in time order. Requires a
    /// `time` column.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub group_by_day: bool,
    /// A kit icon name ([`crate::manifest::is_kit_icon`]) leading every
    /// row of a page list in a 36 circle, which makes each row a record laid
    /// out like a ledger line (docs/plugin-experience.md R2.3, 5.8): the
    /// first column is its value at the end, with the toned columns as tags
    /// under it; the second titles it and the others make the line under the
    /// title. Presentation only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "crate::manifest::kit_icon_schema")]
    pub icon: Option<String>,
    /// Not shown when any condition matches (`0..=4`). Unlike the row
    /// actions' conditions these read the page (the source result), not a row.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden_when: Vec<UiCondition>,
    /// See [`UiBlock::is_required`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub required: bool,
}

/// Private material a staff member reads one item at a time. Nothing about the
/// content is in the document: the list names the items, and reading one runs
/// `action`, an admin operation that requires a stated reason and names its
/// audit target, so each read is authorized, reasoned and audited like any
/// other admin action. Admin pages only.
///
/// The host asks for the reason, then runs the action with the item id in the
/// form input `inputName` and the reason in `reasonInput`, when the operation
/// wants it as input too. `urlPath` reads the action's result: the address the
/// host fetches for the viewer. A viewer who may not run the action does not
/// get the block.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiProtectedMediaBlock {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Array of item objects; at most 16 are resolved.
    pub items_path: String,
    /// Inside an item: its stable id (scalar); items without one are skipped.
    pub id_path: String,
    /// Inside an item: what the viewer reads it as.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label_path: Option<String>,
    /// Inside an item: its media type (`image/jpeg`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_type_path: Option<String>,
    /// Id of a document action with an operation target; the block owns it.
    pub action: String,
    /// One of the action's `form` inputs.
    pub input_name: String,
    /// One of the action's `form` inputs. Together with `inputName` they are
    /// all of its form: the host collects nothing else.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason_input: Option<String>,
    pub url_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub empty_text: Option<String>,
    /// Not shown when any condition (`0..=4`) matches the resolved data.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden_when: Vec<UiCondition>,
    /// See [`UiBlock::is_required`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub required: bool,
}

/// A group of blocks under an optional label, which a kit may let the viewer
/// fold. One level only: a section holds `1..=8` blocks of any kind but
/// `section`, `rows` and `protected-media`, and they count towards the
/// document's 24 blocks. A section none of whose blocks resolves is not shown.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiSectionBlock {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub blocks: Vec<UiBlock>,
    /// Shown folded at first (kits that cannot fold show it open).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub collapsed: bool,
    /// Not shown when any condition (`0..=4`) matches the resolved data.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden_when: Vec<UiCondition>,
    /// See [`UiBlock::is_required`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub required: bool,
}

/// Key figures side by side (a balance, today's count). `2..=6` items; an
/// item whose value is missing is not shown, and the block only when none is.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiStatsBlock {
    pub items: Vec<UiStatItem>,
    /// Not shown when any condition (`0..=4`) matches the resolved data.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden_when: Vec<UiCondition>,
    /// See [`UiBlock::is_required`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub required: bool,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiStatItem {
    pub label: String,
    /// A scalar in the data.
    pub value_path: String,
    /// How the value reads, as for a field; its paths read the data.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<UiFieldFormat>,
    /// A scalar saying how the value moved (`+12%`, `-3`), shown beside it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trend_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tone: Option<UiTone>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum UiChartKind {
    Bar,
    Line,
    /// One series, its points as slices.
    Donut,
}

/// A small chart drawn by the kit from data, no chart code involved.
///
/// `seriesPath` reads an array. Without `pointsPath` the array is the points
/// of one series. With `pointsPath` it is an array of series objects, each
/// holding its points at `pointsPath` and its name at `seriesLabelPath`. At
/// most 3 series (a donut draws the first only) of at most 60 points are
/// resolved. Inside a point, `labelPath` reads its label and `valuePath` its
/// value (a number, or a numeric string); a point without either is skipped.
/// With no point at all the chart shows `emptyText`, or is not shown.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiChartBlock {
    pub chart_kind: UiChartKind,
    pub series_path: String,
    /// Inside a series object: its points. Turns multiple series on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub points_path: Option<String>,
    /// Inside a series object: its name. Requires `pointsPath`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub series_label_path: Option<String>,
    pub label_path: String,
    pub value_path: String,
    /// How a point value reads; its paths read the point.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<UiFieldFormat>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub empty_text: Option<String>,
    /// Not shown when any condition (`0..=4`) matches the resolved data.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden_when: Vec<UiCondition>,
    /// See [`UiBlock::is_required`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub required: bool,
}

/// Where an image block takes its picture from: exactly one of the two.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiImageSource {
    /// A file of the package's `assets/`, listed in the manifest's signed
    /// `assets` table. No client can read package files yet (the engine keeps
    /// no copy of the package), so `flare-plugin check` refuses it; use
    /// `filePath` until clients serve package assets.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    /// JSON pointer to a [`super::super::UiFileReference`] (`{fileId}`) in the
    /// data: a file the plugin received through a private upload, which the
    /// host reads through the plugin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_path: Option<String>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum UiImageAspect {
    #[serde(rename = "1:1")]
    Square,
    #[serde(rename = "4:3")]
    Standard,
    #[serde(rename = "16:9")]
    Wide,
    #[serde(rename = "3:4")]
    Portrait,
}
/// One picture in a fixed frame. At most 4 per document. Never a URL: the
/// source is a signed package asset or a privately uploaded file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiImageBlock {
    pub source: UiImageSource,
    pub aspect: UiImageAspect,
    /// What the picture shows, for assistive technology (translated through
    /// `texts`).
    pub alt: String,
    /// Not shown when any condition (`0..=4`) matches the resolved data.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden_when: Vec<UiCondition>,
    /// See [`UiBlock::is_required`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub required: bool,
}

/// A QR code the kit draws from the scalar at `valuePath` (at most 512
/// bytes). With `refreshOperation`, a declared `query` of the plugin, the
/// host offers to refresh the code: it calls the operation with an empty
/// input and reads `valuePath` and `expiresAtPath` in its result. With
/// `expiresAtPath` (epoch milliseconds) the kit marks the code expired once
/// that instant passes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiQrBlock {
    pub value_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh_operation: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at_path: Option<String>,
    /// Not shown when any condition (`0..=4`) matches the resolved data.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden_when: Vec<UiCondition>,
    /// See [`UiBlock::is_required`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub required: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum UiHeroTone {
    #[default]
    Neutral,
    Positive,
    Warning,
    Brand,
}
/// The head of a page: one large value (a balance, an amount received) with
/// a label, a subtitle and up to 3 actions it owns. At most one per
/// document. Exactly one of `amountPath` (the value is an amount: kits use
/// tabular figures) and `valuePath`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiHeroBlock {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub amount_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value_path: Option<String>,
    /// How the value reads, as for a field; its paths read the data.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<UiFieldFormat>,
    /// A scalar in the data shown under the value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtitle_path: Option<String>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub tone: UiHeroTone,
    /// The viewer can hide the value (a balance on a shared screen): the kit
    /// offers an eye toggle and draws the hidden value as dots. Starts shown.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub maskable: bool,
    /// Ids of document actions (`0..=3`, unique) the block owns and shows as
    /// its buttons; their `hiddenWhen` applies.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub actions: Vec<String>,
    /// Not shown when any condition (`0..=4`) matches the resolved data.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden_when: Vec<UiCondition>,
    /// See [`UiBlock::is_required`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub required: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum UiStepState {
    #[default]
    Pending,
    Current,
    Done,
    Failed,
}
/// A process in `2..=6` steps (submitted, in review, approved). Each step's
/// state is the scalar at its `statePath`, one of `pending`, `current`,
/// `done` and `failed`; any other value reads `pending`. The block is not
/// shown when no step has a state in the data.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiStepsBlock {
    pub items: Vec<UiStep>,
    /// Not shown when any condition (`0..=4`) matches the resolved data.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden_when: Vec<UiCondition>,
    /// See [`UiBlock::is_required`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub required: bool,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiStep {
    pub label: String,
    pub state_path: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum UiBannerTone {
    Info,
    Success,
    Warning,
    Danger,
}
/// A prominent message across the page (a rejection reason, a risk notice),
/// with an optional action it owns. At most 2 per document. Exactly one of
/// `text` and `path`, as for a text block.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiBannerBlock {
    pub tone: UiBannerTone,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// Id of a document action the block owns; its `hiddenWhen` applies.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action_id: Option<String>,
    /// Not shown when any condition (`0..=4`) matches the resolved data.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden_when: Vec<UiCondition>,
    /// See [`UiBlock::is_required`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub required: bool,
}

/// Dated items in data order (ledger lines, task activity), at most 50.
/// Inside an item: `timePath` (epoch milliseconds, integer or digit string)
/// and `titlePath` are required, or the item is skipped; `detailPath` adds a
/// line; `statusPath` a badge mapped through `values` like a status block
/// (an unmapped value is shown as sent, neutral).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiTimelineBlock {
    pub items_path: String,
    pub time_path: String,
    pub title_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_path: Option<String>,
    /// `0..=32` entries; keys `1..=64` bytes. Requires `statusPath`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub values: BTreeMap<String, UiStatusValue>,
    /// Shown when the list is present but empty.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub empty_text: Option<String>,
    /// Not shown when any condition (`0..=4`) matches the resolved data.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden_when: Vec<UiCondition>,
    /// See [`UiBlock::is_required`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub required: bool,
}
