//! Data-only UI protocol shared by every client. No HTML, URLs, script, SQL,
//! expression evaluator, or dynamic native code is accepted.
//!
//! Version 2 of the document is additive and keeps `schemaVersion: 1`: display
//! `blocks`, form `inputs`, action `form`/`confirm`/`style`, `exists`
//! conditions, `texts` translations, the contribution `detail`, and resolution
//! over two state layers ([`UiStateLayers`]). Blocks and the detail take
//! `hiddenWhen` conditions like actions. Later additions are optional in the
//! same way: `allOf` conditions, static choices `options`, entries
//! `userIdsPath`, rows `filters`, input `maxPath` and detail paging
//! (`cursorPath`). A composer-action document resolves against
//! [`composer_data`]. Older documents parse, validate and resolve exactly as
//! before. Plugin platform v2 adds, equally optional: the viewer layer
//! ([`UiViewerState`], [`PluginMessageState::based_on_version`] and the
//! versioned merge of [`UiStateLayers`]), grouped entries, menu actions
//! ([`UiActionPlacement`]), account-entry summaries ([`UiEntrySummary`]),
//! composer-entry availability ([`UiEntryAvailability`]),
//! the envelope's `displayName`, and why a view is inert
//! ([`UiUnavailableReason`]). Pages add a data source with paging
//! ([`UiPageSource`]) and rows on page documents; choices take a selection
//! limit (`maxSelectionsPath`), entries and rows a badge per item
//! ([`UiValueLabels`]). Console pages add, equally optional: field and column
//! formats ([`UiFieldFormat`]), input references ([`UiReference`]), rows cards
//! ([`UiRowsPresentation`]) and protected media ([`UiProtectedMediaBlock`]).
//!
//! Client hot delivery adds, equally optional: the client's UI capability
//! descriptor ([`ClientUiDescriptor`]) and the vocabulary it is made of
//! ([`UiVocabulary`]); contribution variants with their requirements
//! ([`UiContributionVariant`], [`UiRequires`]), the selection Core makes
//! with them ([`UiContribution::select`]) and the upgrade placeholder
//! ([`UiUpgrade`], [`UiUnavailableReason::UpgradeRequired`]); tolerant
//! reading of a catalog contribution ([`lenient::prepare_contribution`])
//! with `required` blocks; the blocks `section`, `stats`, `chart`, `image`,
//! `qr`, `hero`, `steps`, `banner` and `timeline`; the inputs `money`,
//! `image` and `document`; the formats `percent`, `duration`, `count` and
//! `bytes`; native capability parameters ([`NativeParams`]) and `into`.
//!
//! The plugin experience round adds, equally optional: field and column
//! values with a tone ([`UiValueLabel`]), action `group` ([`UiActionGroup`])
//! and `icon`, the `result` block ([`UiResultBlock`]), and `unmapped` on
//! resolved fields, cells, statuses and badges whose value the plugin did
//! not label.
mod blocks;
mod descriptor;
mod formats;
mod inputs;
pub mod lenient;
mod shown;
mod variants;
pub use blocks::*;
pub use descriptor::*;
pub use formats::*;
pub use inputs::*;
pub use shown::*;
pub use variants::*;

use crate::{
    ProtocolError, Result,
    manifest::{ClientExtensions, ClientPlatform, UiContribution, UiContributionKind},
    state::SharedState,
    tagged::kind_tagged,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};

pub const UI_CATALOG_OPERATION: &str = "flare.plugin.ui.catalog";
/// Document bounds.
pub const MAX_UI_FIELDS: usize = 32;
pub const MAX_UI_ACTIONS: usize = 16;
pub const MAX_UI_BLOCKS: usize = 24;
pub const MAX_UI_INPUTS: usize = 32;
/// Labels, titles, placeholders and confirmations: bytes, no control characters.
pub const MAX_UI_TEXT_BYTES: usize = 256;
/// Literal text of text and note blocks: bytes, newlines allowed.
pub const MAX_UI_LONG_TEXT_BYTES: usize = 2000;
/// Entries of one translation's `texts`.
pub const MAX_UI_TRANSLATED_TEXTS: usize = 256;
/// Serialized size of an action input (declared input plus collected values).
pub const MAX_UI_ACTION_INPUT_BYTES: usize = 16384;
/// Bounded inert props for a compiled-in design-kit presentation.
pub const MAX_UI_PRESENTATION_BYTES: usize = 65536;
/// Key of the client-visible configuration in the data of a composer-action
/// document (see [`composer_data`]).
pub const COMPOSER_CONFIG_KEY: &str = "config";
/// Input name of the page cursor sent to a paged detail operation.
pub const DETAIL_CURSOR_INPUT: &str = "cursor";

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiDocument {
    pub title: String,
    /// Optional compiled-in design-kit renderer. Contains inert display data
    /// and references to this document's actions, never executable code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub presentation: Option<UiPresentation>,
    #[serde(default)]
    pub fields: Vec<UiField>,
    #[serde(default)]
    pub actions: Vec<UiAction>,
    /// Display blocks, in order: at most [`MAX_UI_BLOCKS`], the blocks of
    /// sections included.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub blocks: Vec<UiBlock>,
    /// Form inputs referenced by action forms, and the filters of the rows
    /// block of a page or an admin page (`admin.pages`): its `filters`, or
    /// every input when it lists none (at most [`MAX_UI_INPUTS`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inputs: Vec<UiInput>,
    #[serde(default)]
    pub translations: BTreeMap<String, UiTranslation>,
    /// What a refusal of one of this document's actions means to the
    /// viewer, by the plugin's refusal code (at most [`MAX_UI_ERROR_TEXTS`]
    /// codes), translated through
    /// `texts` ([`Self::refusal_text`]). The engine hands the host these
    /// words with a refusal of that code; without them the host says its
    /// own generic line (docs/plugin-experience.md R8).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub errors: BTreeMap<String, String>,
}
/// Refusal codes one document words ([`UiDocument::errors`]).
pub const MAX_UI_ERROR_TEXTS: usize = 32;
/// A declared plugin error code or a refusal code from the document vocabulary.
pub fn is_refusal_code(code: &str) -> bool {
    is_namespaced_error_code(code)
        || (code.len() <= 64
            && code.as_bytes().first().is_some_and(u8::is_ascii_uppercase)
            && code
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_'))
}

fn is_namespaced_error_code(code: &str) -> bool {
    code.strip_prefix("plugin.")
        .is_some_and(|rest| rest.contains('.'))
        && crate::manifest::is_identifier(code)
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiPresentation {
    pub renderer: String,
    #[serde(default)]
    pub labels: BTreeMap<String, String>,
    #[serde(default)]
    pub bindings: BTreeMap<String, String>,
    #[serde(default)]
    pub actions: BTreeMap<String, String>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResolvedUiPresentation {
    pub renderer: String,
    pub props: BTreeMap<String, Value>,
    pub actions: BTreeMap<String, String>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiTranslation {
    pub title: String,
    /// One label per document field, in order (empty when the document has
    /// no fields).
    #[serde(default)]
    pub fields: Vec<String>,
    #[serde(default)]
    pub actions: BTreeMap<String, String>,
    /// Display labels for enumerated field values, keyed by field path.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub values: BTreeMap<String, BTreeMap<String, String>>,
    /// Every other text of the document, keyed by its source text: block
    /// labels and literals, value labels of blocks and columns, input labels,
    /// placeholders and choices, action confirmations. A text without an entry
    /// is shown as declared.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub texts: BTreeMap<String, String>,
}
mod context;
pub use context::*;
mod actions;
pub use actions::*;
mod native;
pub use native::*;
mod pages;
pub use pages::*;
mod catalog;
mod document;
pub use catalog::*;
mod resolve;
pub use resolve::*;
mod catalog_entries;
fn bind_map(input: &BTreeMap<String, String>, payload: &Value) -> Result<Map<String, Value>> {
    input
        .iter()
        .map(|(name, path)| {
            let value = payload
                .pointer(path)
                .ok_or(ProtocolError::Denied("UI input unavailable"))?;
            Ok((name.clone(), value.clone()))
        })
        .collect()
}
fn bounded_input(output: Map<String, Value>) -> Result<Value> {
    let output = Value::Object(output);
    if serde_json::to_vec(&output).map_or(true, |v| v.len() > MAX_UI_ACTION_INPUT_BYTES) {
        return Err(ProtocolError::Denied("UI input limit"));
    }
    Ok(output)
}
pub(crate) fn bind_inputs(input: &BTreeMap<String, String>, payload: &Value) -> Result<Value> {
    bounded_input(bind_map(input, payload)?)
}

/// Copy only manifest-declared input fields. Historical data cannot inject
/// application/actor/permissions or extra parameters into a capability command.
pub fn bind_action_input(action: &UiAction, payload: &Value) -> Result<Value> {
    bind_inputs(&action.input, payload)
}

/// [`bind_action_input`] plus host-collected values: validated form values
/// ([`UiDocument::validate_form`]) or a choices selection
/// ([`UiChoicesBlock::selection_input`]). A name may not repeat a declared
/// input, so collected values never replace bound ones.
pub fn bind_action_input_with(
    action: &UiAction,
    payload: &Value,
    extra: Map<String, Value>,
) -> Result<Value> {
    let mut output = bind_map(&action.input, payload)?;
    for (name, value) in extra {
        if !valid_name(&name) || output.contains_key(&name) {
            return Err(ProtocolError::Denied("UI input collision"));
        }
        output.insert(name, value);
    }
    bounded_input(output)
}
