//! Detail pages, page tabs and page sources.
use super::*;

/// The "view all" document of a message-content contribution or of an admin
/// page (`admin.pages`).
/// The host invokes `operation` with `input` bound from the card data (or, on
/// an admin page, from the row), then resolves `document` against the result
/// `data` and shows it in a sheet. A detail document has no rows block and no
/// detail of its own.
///
/// Paging (`cursorPath`): the first page is requested with the bound input
/// alone; the resolved view carries the cursor of the next page as
/// `nextCursor`, and the host requests that page with the same input plus
/// `cursor` ([`Self::page_input`]), resolves it against the same document and
/// appends it ([`ResolvedPluginView::append_page`]). No `nextCursor` means
/// the last page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiDetail {
    /// Wire operation declared by the plugin.
    pub operation: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub input: BTreeMap<String, String>,
    /// The detail is not offered while any condition matches (`0..=4`), read
    /// on the data the contribution's document is resolved against: the
    /// merged card data, or an admin page's source result (not a row). The
    /// resolved view then has `detail: false`, entries blocks report no
    /// `more` (as without a detail), and rows carry no `detailInput`.
    /// Presentation only: the detail operation still authorizes every call.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden_when: Vec<UiCondition>,
    /// The cursor of the next page in the detail result: a non-blank scalar of
    /// at most 256 bytes without control characters; anything else, or no
    /// value, ends paging. When set, `input` may not bind `cursor`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor_path: Option<String>,
    pub document: UiDocument,
}
/// A page cursor a host may send back: non-blank, at most 256 bytes, no
/// control characters.
fn valid_page_cursor(cursor: &str) -> bool {
    !cursor.trim().is_empty()
        && cursor.len() <= MAX_ROWS_CURSOR_BYTES
        && !cursor.chars().any(char::is_control)
}
impl UiDetail {
    pub fn validate(&self) -> Result<()> {
        if self.operation.is_empty()
            || self.operation.len() > 128
            || !valid_bindings(&self.input)
            || !blocks::valid_conditions(&self.hidden_when)
            || self.document.rows().is_some()
            || self.cursor_path.as_deref().is_some_and(|path| {
                !valid_path(path) || self.input.contains_key(DETAIL_CURSOR_INPUT)
            })
        {
            return Err(ProtocolError::Denied("invalid UI detail"));
        }
        self.document.validate()
    }
    /// The detail operation input, bound from `data`.
    pub fn bind_input(&self, data: &Value) -> Result<Value> {
        bind_inputs(&self.input, data)
    }
    /// The input of the page after `cursor` (a resolved view's `nextCursor`):
    /// `bound`, the first page's input ([`Self::bind_input`], or an admin
    /// row's `detailInput`), plus `cursor`. Only for a detail with
    /// `cursorPath`; the first page is requested without `cursor`.
    pub fn page_input(&self, bound: Value, cursor: &str) -> Result<Value> {
        let Value::Object(mut input) = bound else {
            return Err(ProtocolError::Denied("invalid UI detail page"));
        };
        if self.cursor_path.is_none()
            || !valid_page_cursor(cursor)
            || input.contains_key(DETAIL_CURSOR_INPUT)
        {
            return Err(ProtocolError::Denied("invalid UI detail page"));
        }
        input.insert(DETAIL_CURSOR_INPUT.into(), Value::from(cursor));
        bounded_input(input)
    }
    /// The next-page cursor in a detail result `data`, when it is one.
    pub(crate) fn next_cursor(&self, data: &Value) -> Option<String> {
        data.pointer(self.cursor_path.as_deref()?)
            .and_then(scalar_text)
            .filter(|cursor| valid_page_cursor(cursor))
    }
    /// Whether `hiddenWhen` hides the detail on a document resolved against
    /// `data` for `viewer`.
    pub fn is_hidden(&self, data: &Value, viewer: &str) -> bool {
        self.hidden_when.iter().any(|c| c.matches(data, viewer))
    }
}

/// Fewest and most tabs of a page ([`crate::manifest::UiContribution::tabs`]).
pub const MIN_UI_PAGE_TABS: usize = 2;
pub const MAX_UI_PAGE_TABS: usize = 4;
/// One tab of a page: a sibling `page` contribution of the same plugin and
/// its label (translated through `texts`). Kits draw a page's tabs as a
/// segmented control under its header; choosing one replaces the shown page
/// with that page (no new back step), opened with the same arguments.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiPageTab {
    pub page: String,
    pub label: String,
}
/// A page's tab as kits get it: the label translated, `selected` on the
/// tab naming the page resolved.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResolvedUiPageTab {
    pub page: String,
    pub label: String,
    pub selected: bool,
}

/// The data a `page` contribution is resolved against: the result `data` of
/// a declared `query` operation. A page is opened with arguments, the input
/// the opening action bound (a page target's payload; `{}` from an account
/// entry). `input` names operation inputs and the JSON pointers into those
/// arguments they are read from; one whose pointer finds nothing is left
/// out, so an argument is optional.
///
/// Paging follows the detail convention ([`UiDetail`]): with `cursorPath`
/// the resolved page carries `nextCursor`, the next page is requested with
/// the same input plus `cursor` ([`Self::page_input`]) and appended with
/// [`ResolvedPluginView::append_page`]. A page without a source resolves
/// against its arguments.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiPageSource {
    /// Wire operation declared by the plugin with `mode: "query"`.
    pub operation: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub input: BTreeMap<String, String>,
    /// The cursor of the next page in the result, as for a detail. When set,
    /// `input` may not bind `cursor`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor_path: Option<String>,
    /// SDK-local journal projection, merged under `journal` after the source
    /// query. Scoped to the signed-in application/user; never supplied by a server.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command_slot: Option<String>,
    /// Visible, idle pages may refresh this often. No input is submitted by a tick.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 3000, max = 60000))]
    pub refresh_ms: Option<u32>,
}
impl UiPageSource {
    pub fn validate(&self) -> Result<()> {
        if self.operation.is_empty()
            || self
                .refresh_ms
                .is_some_and(|ms| !(3000..=60000).contains(&ms))
            || self.operation.len() > 128
            || !valid_bindings(&self.input)
            || self.input.contains_key(DETAIL_CURSOR_INPUT)
            || self
                .command_slot
                .as_ref()
                .is_some_and(|s| s.is_empty() || s.len() > 128)
            || self
                .cursor_path
                .as_deref()
                .is_some_and(|path| !valid_path(path))
        {
            return Err(ProtocolError::Denied("invalid UI page source"));
        }
        Ok(())
    }
    /// The first page's input: each declared input whose pointer finds a
    /// value in `arguments`, plus `filters`, the validated filter values of
    /// the page's rows block ([`UiDocument::validate_inputs`]). A filter may
    /// not repeat an input name or `cursor`.
    pub fn bind_input(&self, arguments: &Value, filters: Map<String, Value>) -> Result<Value> {
        let mut input: Map<String, Value> = self
            .input
            .iter()
            .filter_map(|(name, path)| Some((name.clone(), arguments.pointer(path)?.clone())))
            .collect();
        for (name, value) in filters {
            if name == DETAIL_CURSOR_INPUT || input.contains_key(&name) {
                return Err(ProtocolError::Denied("UI input collision"));
            }
            input.insert(name, value);
        }
        bounded_input(input)
    }
    /// The input of the page after `cursor` (a resolved page's `nextCursor`):
    /// `bound`, the first page's input ([`Self::bind_input`]), plus `cursor`.
    /// Only for a source with `cursorPath`.
    pub fn page_input(&self, bound: Value, cursor: &str) -> Result<Value> {
        let Value::Object(mut input) = bound else {
            return Err(ProtocolError::Denied("invalid UI page request"));
        };
        if self.cursor_path.is_none()
            || !valid_page_cursor(cursor)
            || input.contains_key(DETAIL_CURSOR_INPUT)
        {
            return Err(ProtocolError::Denied("invalid UI page request"));
        }
        input.insert(DETAIL_CURSOR_INPUT.into(), Value::from(cursor));
        bounded_input(input)
    }
    /// The next-page cursor in a source result `data`, when it is one.
    pub(crate) fn next_cursor(&self, data: &Value) -> Option<String> {
        data.pointer(self.cursor_path.as_deref()?)
            .and_then(scalar_text)
            .filter(|cursor| valid_page_cursor(cursor))
    }
}
