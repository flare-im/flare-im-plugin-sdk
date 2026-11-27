//! Display blocks of a UI document (v2) and their resolution.
//!
//! Every path is a JSON pointer in the `valid_path` style (`/a/b/0`, segments
//! `[A-Za-z0-9_]`, at most 128 bytes). Top-level paths read the data the
//! document is resolved against: the merged card data (payload ← shared state
//! ← local state) for message-content, the source result for a page and an
//! admin page (`admin.pages`), the detail result for a detail document. Paths
//! named `*Path` inside an option, entry, row or column read that element
//! instead. A block whose data is
//! missing is not shown: a card says what it knows.
//!
//! Every block may also carry `hiddenWhen` (`0..=4` [`UiCondition`]s, like an
//! action's): the block is not shown when any of them matches the data the
//! document is resolved against. On a card that is the merged data, so a
//! condition can read the payload, the shared state or the viewer's local
//! state; a rows block's conditions read the page (the source result), never
//! a row. Hiding a block also hides the action it owns. Like every display
//! condition this is presentation only; plugins still authorize each call.
use super::{
    MAX_UI_INPUTS, ResolvedUiFormat, UiAction, UiActionTarget, UiCondition, UiDetail, UiField,
    UiFieldFormat, UiInput, UiTranslation, bind_inputs, resolve_action, resolve_fields,
    scalar_text, translate, valid_field, valid_long_text, valid_name, valid_path, valid_text,
};
use crate::{ProtocolError, Result, tagged::kind_tagged};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};

/// Options of a choices block.
pub const MAX_UI_CHOICE_OPTIONS: usize = 50;
/// Entries shown by an entries block (`limit` default and cap). The cap
/// covers a whole list of a hundred, such as every claim of a red packet.
pub const DEFAULT_UI_ENTRIES_LIMIT: u8 = 10;
pub const MAX_UI_ENTRIES_LIMIT: u8 = 100;
/// Groups of a people block, and avatars per group (`max` default and cap).
pub const MAX_UI_PEOPLE_GROUPS: usize = 4;
pub const DEFAULT_UI_PEOPLE_AVATARS: u8 = 5;
pub const MAX_UI_PEOPLE_AVATARS: u8 = 10;
/// Mapped values of a status block or a column.
pub const MAX_UI_VALUE_LABELS: usize = 32;
/// Fields of a fields block.
pub const MAX_UI_BLOCK_FIELDS: usize = 16;
/// Rows resolved per page and columns of a rows block.
pub const MAX_UI_ROWS: usize = 100;
pub const MAX_UI_COLUMNS: usize = 12;
/// Row actions of a rows block on a client surface (contributions and cards),
/// whose mobile renderers lay out a fixed few.
pub const MAX_UI_ROW_ACTIONS: usize = 4;
/// Row actions of a rows block on an admin page (`admin.pages`): the console
/// shows the first few on the row and folds the rest into a menu.
pub const MAX_ADMIN_UI_ROW_ACTIONS: usize = 8;

/// The bounds of a document that depend on the surface that draws it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UiDocumentLimits {
    /// Row actions of each rows block.
    pub row_actions: usize,
}

impl UiDocumentLimits {
    /// Client surfaces: contributions and cards.
    pub const CLIENT: Self = Self {
        row_actions: MAX_UI_ROW_ACTIONS,
    };
    /// Admin pages (`admin.pages`), drawn by the console.
    pub const ADMIN: Self = Self {
        row_actions: MAX_ADMIN_UI_ROW_ACTIONS,
    };
}
/// Characters of a text block value read from data (newlines kept).
pub const MAX_UI_TEXT_CHARS: usize = 4000;
/// Collapsed lines of a text block.
pub const MAX_UI_TEXT_LINES: u8 = 20;
/// Conditions of a choices block's `closedWhen`, of the `hiddenWhen` of a
/// block, an action or a detail, and of one `allOf`.
pub const MAX_UI_CONDITIONS: usize = 4;
/// Default action input name of a choices selection.
pub const DEFAULT_CHOICE_INPUT: &str = "selection";
/// Input name of the rows cursor sent to the rows source operation.
pub const ROWS_CURSOR_INPUT: &str = "cursor";
/// Bytes of a rows cursor.
pub const MAX_ROWS_CURSOR_BYTES: usize = 256;
/// Items resolved by a protected media block.
pub const MAX_UI_PROTECTED_MEDIA: usize = 16;

fn is_default<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}
fn yes() -> bool {
    true
}
fn is_true(value: &bool) -> bool {
    *value
}

/// Blocks of a section (`1..=8`); they count towards [`super::MAX_UI_BLOCKS`].
pub const MAX_UI_SECTION_BLOCKS: usize = 8;
/// Items of a stats block.
pub const MIN_UI_STATS: usize = 2;
pub const MAX_UI_STATS: usize = 6;
/// Series of a chart (a donut draws one) and points per series.
pub const MAX_UI_CHART_SERIES: usize = 3;
pub const MAX_UI_CHART_POINTS: usize = 60;
/// Image blocks of one document.
pub const MAX_UI_IMAGES: usize = 4;
/// Bytes of a QR code value.
pub const MAX_UI_QR_VALUE_BYTES: usize = 512;
/// Hero blocks of one document, and actions of a hero.
pub const MAX_UI_HEROES: usize = 1;
pub const MAX_UI_HERO_ACTIONS: usize = 3;
/// Items of a steps block.
pub const MIN_UI_STEPS: usize = 2;
pub const MAX_UI_STEPS: usize = 6;
/// Banner blocks of one document.
pub const MAX_UI_BANNERS: usize = 2;
/// Result blocks of one document.
pub const MAX_UI_RESULTS: usize = 1;
/// Items resolved by a timeline block.
pub const MAX_UI_TIMELINE_ITEMS: usize = 50;

/// A display block, tagged by `kind`. Every kind may carry `hiddenWhen`
/// conditions that leave it out of the resolved view, and `required`
/// ([`Self::is_required`]).
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum UiBlock {
    Text(UiTextBlock),
    Fields(UiFieldsBlock),
    Choices(UiChoicesBlock),
    Entries(UiEntriesBlock),
    People(UiPeopleBlock),
    Status(UiStatusBlock),
    Progress(UiProgressBlock),
    Time(UiTimeBlock),
    Divider(UiDividerBlock),
    Note(UiNoteBlock),
    /// Page and admin page (`admin.pages`) documents only.
    Rows(UiRowsBlock),
    /// Admin page (`admin.pages`) documents, and the main document of a page
    /// whose read is an owner-scoped `query`.
    #[serde(rename = "protected-media")]
    ProtectedMedia(UiProtectedMediaBlock),
    Section(UiSectionBlock),
    Stats(UiStatsBlock),
    Chart(UiChartBlock),
    Image(UiImageBlock),
    Qr(UiQrBlock),
    Hero(UiHeroBlock),
    Steps(UiStepsBlock),
    Banner(UiBannerBlock),
    Timeline(UiTimelineBlock),
    Result(UiResultBlock),
}
kind_tagged! {
    UiBlock = "UiBlock" {
        "text" => Text(UiTextBlock),
        "fields" => Fields(UiFieldsBlock),
        "choices" => Choices(UiChoicesBlock),
        "entries" => Entries(UiEntriesBlock),
        "people" => People(UiPeopleBlock),
        "status" => Status(UiStatusBlock),
        "progress" => Progress(UiProgressBlock),
        "time" => Time(UiTimeBlock),
        "divider" => Divider(UiDividerBlock),
        "note" => Note(UiNoteBlock),
        "rows" => Rows(UiRowsBlock),
        "protected-media" => ProtectedMedia(UiProtectedMediaBlock),
        "section" => Section(UiSectionBlock),
        "stats" => Stats(UiStatsBlock),
        "chart" => Chart(UiChartBlock),
        "image" => Image(UiImageBlock),
        "qr" => Qr(UiQrBlock),
        "hero" => Hero(UiHeroBlock),
        "steps" => Steps(UiStepsBlock),
        "banner" => Banner(UiBannerBlock),
        "timeline" => Timeline(UiTimelineBlock),
        "result" => Result(UiResultBlock),
    }
}

mod content;
pub use content::*;
mod layout;
pub use layout::*;
mod resolved;
pub use resolved::*;
mod validation;
pub(crate) use validation::*;
mod resolution;
pub(crate) use resolution::*;
mod block_resolution;
