//! Resolved blocks: what a kit renders, every value read and translated.
use super::*;

// ---- resolved blocks ----

// A resolved block is built per rendered page and serialized right away; boxing the choices
// variant (it carries its submit action) would only add an allocation.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ResolvedUiBlock {
    Text(ResolvedUiText),
    Fields(ResolvedUiFields),
    Choices(ResolvedUiChoices),
    Entries(ResolvedUiEntries),
    People(ResolvedUiPeople),
    Status(ResolvedUiStatus),
    Progress(ResolvedUiProgress),
    Time(ResolvedUiTime),
    Divider(ResolvedUiDivider),
    Note(ResolvedUiNote),
    Rows(ResolvedUiRows),
    #[serde(rename = "protected-media")]
    ProtectedMedia(ResolvedUiProtectedMedia),
    Section(ResolvedUiSection),
    Stats(ResolvedUiStats),
    Chart(ResolvedUiChart),
    Image(ResolvedUiImage),
    Qr(ResolvedUiQr),
    Hero(ResolvedUiHero),
    Steps(ResolvedUiSteps),
    Banner(ResolvedUiBanner),
    Timeline(ResolvedUiTimeline),
    Result(ResolvedUiResult),
}
kind_tagged! {
    ResolvedUiBlock = "ResolvedUiBlock" {
        "text" => Text(ResolvedUiText),
        "fields" => Fields(ResolvedUiFields),
        "choices" => Choices(ResolvedUiChoices),
        "entries" => Entries(ResolvedUiEntries),
        "people" => People(ResolvedUiPeople),
        "status" => Status(ResolvedUiStatus),
        "progress" => Progress(ResolvedUiProgress),
        "time" => Time(ResolvedUiTime),
        "divider" => Divider(ResolvedUiDivider),
        "note" => Note(ResolvedUiNote),
        "rows" => Rows(ResolvedUiRows),
        "protected-media" => ProtectedMedia(ResolvedUiProtectedMedia),
        "section" => Section(ResolvedUiSection),
        "stats" => Stats(ResolvedUiStats),
        "chart" => Chart(ResolvedUiChart),
        "image" => Image(ResolvedUiImage),
        "qr" => Qr(ResolvedUiQr),
        "hero" => Hero(ResolvedUiHero),
        "steps" => Steps(ResolvedUiSteps),
        "banner" => Banner(ResolvedUiBanner),
        "timeline" => Timeline(ResolvedUiTimeline),
        "result" => Result(ResolvedUiResult),
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResolvedUiSection {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub collapsed: bool,
    /// The blocks that resolved, in order (at least one).
    pub blocks: Vec<ResolvedUiBlock>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResolvedUiStats {
    pub items: Vec<ResolvedUiStat>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResolvedUiStat {
    pub label: String,
    /// The plain text, whatever `format` says.
    pub value: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<ResolvedUiFormat>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trend: Option<ResolvedUiTrend>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tone: Option<UiTone>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum UiTrendDirection {
    Up,
    Down,
    Flat,
}
/// How a figure moved: the text as sent and its direction (from the sign of
/// a number, or a leading `+`/`-` of a text; `flat` otherwise).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResolvedUiTrend {
    pub text: String,
    pub direction: UiTrendDirection,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResolvedUiChart {
    pub chart_kind: UiChartKind,
    /// `0..=3` series (one for a donut), each with at least one point.
    pub series: Vec<ResolvedUiChartSeries>,
    /// Present when no series has a point: kits show it instead of a chart.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub empty_text: Option<String>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResolvedUiChartSeries {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub points: Vec<ResolvedUiChartPoint>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResolvedUiChartPoint {
    pub label: String,
    /// The value drawn (finite).
    pub value: f64,
    /// The value as text, through the block's `format` when it fits.
    pub text: String,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResolvedUiImage {
    /// A package asset path, or
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    /// the id of a privately uploaded file of the plugin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_id: Option<String>,
    pub aspect: UiImageAspect,
    pub alt: String,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResolvedUiQr {
    pub value: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption: Option<String>,
    /// The `query` that returns a fresh code; absent on a read-only copy.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh_operation: Option<String>,
    /// Where `refreshOperation`'s result holds the value and the expiry
    /// (the block's own paths).
    pub value_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at_ms: Option<i64>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResolvedUiHero {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// The plain text, whatever `format` says.
    pub value: String,
    /// The value is an amount (`amountPath`).
    pub amount: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<ResolvedUiFormat>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<String>,
    pub tone: UiHeroTone,
    /// The viewer can hide the value ([`UiHeroBlock::maskable`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub maskable: bool,
    /// The visible owned actions, resolved; empty on a read-only copy.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub actions: Vec<UiAction>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResolvedUiSteps {
    pub items: Vec<ResolvedUiStep>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResolvedUiStep {
    pub label: String,
    pub state: UiStepState,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResolvedUiBanner {
    pub tone: UiBannerTone,
    pub text: String,
    /// The owned action while visible; absent on a read-only copy.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<UiAction>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResolvedUiTimeline {
    pub items: Vec<ResolvedUiTimelineItem>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub empty_text: Option<String>,
}
/// A resolved result block ([`UiResultBlock`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResolvedUiResult {
    /// The raw state (`pending` makes kits re-read the page for a while).
    pub state: String,
    /// The state's label, translated; the raw state when `unmapped`.
    pub title: String,
    pub tone: UiTone,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unmapped: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub amount: Option<String>,
    /// What the block's `format` adds to `amount`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<ResolvedUiFormat>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResolvedUiTimelineItem {
    pub at_ms: i64,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<ResolvedUiBadge>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResolvedUiText {
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_lines: Option<u8>,
    pub style: UiTextStyle,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResolvedUiFields {
    pub fields: Vec<super::super::ResolvedUiField>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResolvedUiChoices {
    pub options: Vec<ResolvedUiChoice>,
    pub multiple: bool,
    /// The viewer has a selection.
    pub voted: bool,
    pub closed: bool,
    /// Counts and percentages are present.
    pub show_results: bool,
    /// The percentage denominator, when results are shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total: Option<u64>,
    pub input_name: String,
    /// A multiple choice's limit (`1..=` option count), when the block
    /// declares one: kits stop further ticks at it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_selections: Option<u32>,
    /// The submit action, present while the viewer can choose (not closed, not
    /// hidden).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<UiAction>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResolvedUiChoice {
    pub index: u32,
    pub label: String,
    pub selected: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<u64>,
    /// `0..=100`, rounded half up.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub percent: Option<u8>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResolvedUiEntries {
    pub items: Vec<ResolvedUiEntry>,
    /// Show `index` before each entry; false: no numbers at all.
    pub numbered: bool,
    pub total: u64,
    /// More entries exist than shown and the contribution offers its detail
    /// (declared, not hidden by its `hiddenWhen`): offer "view all".
    pub more: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub empty_text: Option<String>,
    /// The block groups its entries: the first entry of each group carries
    /// [`ResolvedUiEntry::group`], and `index` counts within the group.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub grouped: bool,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResolvedUiEntry {
    /// 1-based position in the data; in a grouped block, within its group.
    pub index: u32,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_id: Option<String>,
    /// Grouped block only: present on the first entry of each group, the
    /// header kits render before it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<ResolvedUiEntryGroup>,
    /// The entry's badge, from the block's `valueLabels`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub badge: Option<ResolvedUiBadge>,
    /// When it happened ([`UiEntriesBlock::time_path`]), epoch milliseconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_ms: Option<i64>,
}
/// An item's enumerated value as words and a tone ([`UiValueLabels`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResolvedUiBadge {
    pub text: String,
    pub tone: UiTone,
    /// The value is not among the declared labels: `text` is the raw value,
    /// which a kit does not show as such.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unmapped: bool,
}
/// The header of a group of entries ("Option A · 5 votes · 42%").
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResolvedUiEntryGroup {
    /// The group key as text; equal keys are the same group across pages.
    pub key: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total: Option<u64>,
    /// `0..=100`, rounded half up, when both `count` and `total` are known (0
    /// when `total` is 0).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub percent: Option<u8>,
}
impl ResolvedUiEntries {
    /// Append a page's entries to a grouped block (see
    /// [`super::super::ResolvedPluginView::append_page`]).
    pub(crate) fn append_grouped(&mut self, page: Vec<ResolvedUiEntry>) {
        let last_header = self.items.iter().rposition(|item| item.group.is_some());
        let last_key =
            last_header.and_then(|i| self.items[i].group.as_ref().map(|g| g.key.clone()));
        let offset = self.items.last().map_or(0, |item| item.index);
        let mut continuing = true;
        for mut item in page {
            if let Some(group) = item.group.take() {
                if continuing && last_key.as_deref() == Some(group.key.as_str()) {
                    if let Some(header) = last_header.and_then(|i| self.items[i].group.as_mut()) {
                        header.count = group.count.or(header.count);
                        header.total = group.total.or(header.total);
                        header.percent = group.percent.or(header.percent);
                    }
                } else {
                    continuing = false;
                    item.group = Some(group);
                }
            }
            if continuing {
                item.index = item.index.saturating_add(offset);
            }
            self.items.push(item);
        }
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResolvedUiPeople {
    pub groups: Vec<ResolvedUiPeopleGroup>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResolvedUiPeopleGroup {
    pub label: String,
    /// At most the block's `max` ids, in data order.
    pub user_ids: Vec<String>,
    pub count: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tone: Option<UiTone>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResolvedUiStatus {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub text: String,
    pub tone: UiTone,
    /// The block maps its values and this one is not among them: `text` is
    /// the raw value, which a kit does not show as such.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unmapped: bool,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResolvedUiProgress {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub value: u64,
    pub total: u64,
    /// `0..=100`, rounded half up; 0 when the total is 0.
    pub percent: u8,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResolvedUiTime {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub at_ms: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_ms: Option<i64>,
    pub countdown: bool,
}
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResolvedUiDivider {}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResolvedUiNote {
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tone: Option<UiTone>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResolvedUiRows {
    /// The operation that returns pages (see [`UiRowsBlock::source_input`]).
    pub source: String,
    pub columns: Vec<ResolvedUiColumn>,
    pub rows: Vec<ResolvedUiRow>,
    /// Cursor of the next page; absent on the last page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
    /// The row actions, resolved once, with their targets (an operation to
    /// invoke or a page to open); each row lists the ones it offers.
    pub actions: Vec<UiAction>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub empty_text: Option<String>,
    /// The ids of the view's `inputs` shown as filters, as declared; absent:
    /// every input is a filter.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filters: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub presentation: UiRowsPresentation,
    /// Group the rows under day headings by the first `time` column
    /// ([`UiRowsBlock::group_by_day`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub group_by_day: bool,
    /// The record icon ([`UiRowsBlock::icon`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResolvedUiProtectedMedia {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub items: Vec<ResolvedUiProtectedItem>,
    /// The read, absent on a read-only copy.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<UiAction>,
    pub input_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason_input: Option<String>,
    pub url_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub empty_text: Option<String>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResolvedUiProtectedItem {
    pub id: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_type: Option<String>,
    /// The action's declared input, bound from the resolved data.
    pub input: Value,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResolvedUiColumn {
    pub label: String,
    pub format: UiColumnFormat,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResolvedUiRow {
    pub key: String,
    /// One per column.
    pub cells: Vec<ResolvedUiCell>,
    pub actions: Vec<ResolvedUiRowAction>,
    /// Input of the contribution's detail operation for this row, when the
    /// contribution declares a detail and the row binds it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail_input: Option<Value>,
    /// The row's badge, from the block's `valueLabels`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub badge: Option<ResolvedUiBadge>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResolvedUiCell {
    /// Empty when the row has no value.
    pub text: String,
    /// time columns: the instant to format.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_ms: Option<i64>,
    /// What the column's `valueFormat` adds to `text`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<ResolvedUiFormat>,
    /// The tone of the value's label when it declares one; neutral when
    /// `unmapped`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tone: Option<UiTone>,
    /// The column's values form an enumeration (a toned label) and this one
    /// is not among them.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unmapped: bool,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResolvedUiRowAction {
    pub id: String,
    /// The action's declared input bound from the row: the operation input,
    /// or for a page target the arguments of the page it opens.
    pub input: Value,
    /// The action's form starts from the row: by input id, the value the row
    /// holds at the input's `defaultPath` when it fits the input as the page
    /// resolves it. An input the row holds no such value for starts from its
    /// `default` as resolved over the page data, which reads the same
    /// `defaultPath` there: name a row form's paths apart from the page's.
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub values: Map<String, Value>,
}
