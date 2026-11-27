//! Content blocks: text, fields, choices, entries, people, status, result, progress, time, divider and note.
use super::*;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum UiTextStyle {
    #[default]
    Body,
    Title,
    Secondary,
}

/// Semantic color of a badge, note or people group; kits map it to tokens.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum UiTone {
    #[default]
    Neutral,
    Info,
    Success,
    Warning,
    Danger,
}

/// Text, multi-line and collapsible. Exactly one of `text` (literal, at most
/// 2000 bytes, translated through `texts`) and `path` (a scalar in the data,
/// shown up to 4000 characters).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiTextBlock {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// Lines shown collapsed (`1..=20`); the host offers "expand" beyond them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_lines: Option<u8>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub style: UiTextStyle,
    /// Not shown when any condition (`0..=4`) matches the resolved data.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden_when: Vec<UiCondition>,
    /// See [`UiBlock::is_required`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub required: bool,
}

/// Label/value rows, with the same rules as the document's `fields`
/// (`1..=16`); value labels are translated through `texts`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiFieldsBlock {
    pub fields: Vec<UiField>,
    /// Not shown when any condition (`0..=4`) matches the resolved data.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden_when: Vec<UiCondition>,
    /// See [`UiBlock::is_required`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub required: bool,
}

/// When a choices block shows counts.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum UiShowResults {
    /// Always (a public poll).
    Always,
    /// Once the viewer has chosen, or once closed.
    #[default]
    Voted,
    /// Only once closed.
    Closed,
}

/// A list of options, positional: option `i` has count `counts[i]`, and the
/// selection is a list of indices. Choosing binds `action`, whose input gets
/// `{<inputName>: [indices]}` in addition to its declared input. The options
/// come from the data (`optionsPath`) or are declared (`options`), exactly
/// one of the two.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiChoicesBlock {
    /// Array of option labels (scalars), or of objects read with `labelPath`.
    /// `1..=50` options, each with a non-blank label, or the block is not shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub options_path: Option<String>,
    /// Declared options (`1..=50`), such as accept / maybe / decline; labels
    /// are translated through `texts`. Counts and the selection are still read
    /// from their paths, by position.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<UiChoiceOption>,
    /// Inside an option object: its label (`optionsPath` only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label_path: Option<String>,
    /// Array of non-negative integers aligned with the options; missing items
    /// count 0.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub counts_path: Option<String>,
    /// The viewer's choice: an array of indices, or one index (usually local
    /// state, such as `/mySelection`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_path: Option<String>,
    /// Denominator of the percentages (such as voter count); the sum of counts
    /// when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_path: Option<String>,
    /// Truthy (true, non-zero, "true") for a multiple choice; single otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub multiple_path: Option<String>,
    /// A multiple choice's limit: the most options the viewer may choose, a
    /// positive integer (capped at the option count). Absent, zero or not a
    /// number: no limit beyond the options. Ignored on a single choice.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_selections_path: Option<String>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub show_results: UiShowResults,
    /// Closed when any condition matches (`0..=4`): results shown per
    /// `showResults`, no choosing.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub closed_when: Vec<UiCondition>,
    /// Id of a document action with an operation target. The action is not
    /// listed with the card's buttons; the block owns it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<String>,
    /// Action input name of the selection (default `selection`); must not
    /// collide with the action's declared input or form.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_name: Option<String>,
    /// Not shown when any condition (`0..=4`) matches the resolved data.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden_when: Vec<UiCondition>,
    /// See [`UiBlock::is_required`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub required: bool,
}
/// A declared option of a choices block.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiChoiceOption {
    pub label: String,
}

/// Entries (solitaire lines, comments, voters). The first `limit` are shown;
/// when the total is larger and the contribution offers its detail, the host
/// offers "view all", which opens that detail (`more`). Without a detail, with
/// the detail hidden by its `hiddenWhen`, and inside the detail document
/// itself, `more` is false.
///
/// Numbering: with `numbered` (the default) kits show each entry's `index`;
/// with `numbered: false` they show no position numbers at all.
///
/// Grouping (`groupPath`): entries are grouped by the scalar at `groupPath`
/// inside each entry, in data order: a new group starts wherever that key
/// differs from the previous entry's (so the plugin sends entries already
/// ordered by group, such as voters by option). The first entry of each group
/// carries the group header ([`ResolvedUiEntry::group`]): its key, its label
/// (`groupLabelPath`, else the key), and when given its count
/// (`groupCountPath`, such as the option's votes) and total
/// (`groupTotalPath`, such as all votes) with the percentage. In a grouped
/// block `index` restarts at 1 in each group, and an entry without a key at
/// `groupPath` is not shown. Kits render one flat list and put a header row
/// before every entry that has `group`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiEntriesBlock {
    /// Array of entries: objects read with the paths below, or strings. A
    /// string (or another scalar) is the entry text when `textPath` is
    /// absent, so a string array such as the latest lines kept in shared
    /// state renders as is.
    pub items_path: String,
    /// Inside an entry object: its text. When set, an entry that is not an
    /// object has nothing to show and is skipped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_path: Option<String>,
    /// Display name inside an entry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name_path: Option<String>,
    /// User id inside an entry; the host resolves avatar (and name, when
    /// `namePath` is absent).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_path: Option<String>,
    /// Array of user ids aligned with the entries by position (a top-level
    /// path, such as `/lineUserIds` beside `/lines`). An entry without a user
    /// of its own (a string entry, or no value at `userPath`) takes the id at
    /// its position, when that is a valid user id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_ids_path: Option<String>,
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub numbered: bool,
    /// `1..=100`, default 10.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u8>,
    /// Total number of entries when the data holds only the latest ones.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count_path: Option<String>,
    /// Shown when the list is present but empty.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub empty_text: Option<String>,
    /// Inside an entry: its group key (a scalar). Turns grouping on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_path: Option<String>,
    /// Inside an entry: its group's label (the key when absent or blank).
    /// Read from the first entry of each group; requires `groupPath`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_label_path: Option<String>,
    /// Inside an entry: its group's count, a non-negative integer. Requires
    /// `groupPath`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_count_path: Option<String>,
    /// Inside an entry: the denominator of the group percentages, a
    /// non-negative integer. Requires `groupPath`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_total_path: Option<String>,
    /// A badge for each entry: an enumerated value inside the entry mapped to
    /// a label and a tone (a ledger line's kind).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value_labels: Option<UiValueLabels>,
    /// Inside an entry: when it happened (epoch milliseconds, integer or digit
    /// string), shown beside it in the viewer's time zone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_path: Option<String>,
    /// Not shown when any condition (`0..=4`) matches the resolved data.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden_when: Vec<UiCondition>,
    /// See [`UiBlock::is_required`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub required: bool,
}

/// Labels for an enumerated value inside each entry or row, shown as that
/// item's badge: the scalar at `path` (inside the item) mapped to a label,
/// translated through `texts`, and a tone. An unmapped value is shown as
/// sent, neutral, as in a status block; an item without a value has no
/// badge. `1..=32` values, keys `1..=64` bytes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiValueLabels {
    pub path: String,
    pub values: BTreeMap<String, UiStatusValue>,
}

/// Avatar stacks with counts, optionally grouped by status (confirmed and not
/// yet confirmed).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiPeopleBlock {
    /// `1..=4` groups; a group whose paths are both missing is not shown.
    pub groups: Vec<UiPeopleGroup>,
    /// Avatars per group (`1..=10`, default 5).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<u8>,
    /// Not shown when any condition (`0..=4`) matches the resolved data.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden_when: Vec<UiCondition>,
    /// See [`UiBlock::is_required`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub required: bool,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiPeopleGroup {
    pub label: String,
    /// Array of user ids; the host resolves avatars.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub users_path: Option<String>,
    /// The group size when the data lists only some of its users; the length
    /// of the users array otherwise. At least one of the two paths is set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tone: Option<UiTone>,
}

/// A badge: the scalar at `path` mapped to a label and a tone; an unmapped
/// value is shown as sent, neutral.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiStatusBlock {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub path: String,
    /// `0..=32` entries; keys `1..=64` bytes.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub values: BTreeMap<String, UiStatusValue>,
    /// Not shown when any condition (`0..=4`) matches the resolved data.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden_when: Vec<UiCondition>,
    /// See [`UiBlock::is_required`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub required: bool,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiStatusValue {
    pub label: String,
    #[serde(default, skip_serializing_if = "is_default")]
    pub tone: UiTone,
}

/// A field's or a column's label for one enumerated value: words
/// (`"已完成"`, drawn as text) or words with a tone
/// (`{"label": "已完成", "tone": "success"}`, drawn as a tag). Both
/// translate like the plain form.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum UiValueLabel {
    Text(String),
    Toned(UiStatusValue),
}
impl UiValueLabel {
    pub fn label(&self) -> &str {
        match self {
            Self::Text(label) => label,
            Self::Toned(value) => &value.label,
        }
    }
    /// The declared tone; none for the plain form.
    pub fn tone(&self) -> Option<UiTone> {
        match self {
            Self::Text(_) => None,
            Self::Toned(value) => Some(value.tone),
        }
    }
    pub(crate) fn is_valid(&self) -> bool {
        valid_text(self.label())
    }
}
impl From<&str> for UiValueLabel {
    fn from(label: &str) -> Self {
        Self::Text(label.to_owned())
    }
}
impl From<String> for UiValueLabel {
    fn from(label: String) -> Self {
        Self::Text(label)
    }
}

/// The outcome of a flow (a payment, a submission): the state at
/// `statePath` mapped to a title and a tone (`1..=32` values), with an
/// optional amount and description. At most one per document; kits draw it
/// as the result layout (docs/plugin-experience.md R7). An unmapped state
/// resolves `unmapped`, neutral.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiResultBlock {
    pub state_path: String,
    /// Keys `1..=64` bytes; labels translated through `texts`.
    pub values: BTreeMap<String, UiStatusValue>,
    /// An amount shown large under the title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub amount_path: Option<String>,
    /// How the amount reads, as for a field; its paths read the data.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<UiFieldFormat>,
    /// A scalar in the data shown as the explanation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description_path: Option<String>,
    /// Not shown when any condition (`0..=4`) matches the resolved data.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden_when: Vec<UiCondition>,
    /// See [`UiBlock::is_required`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub required: bool,
}

/// Done out of total (non-negative integers), with the percentage.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiProgressBlock {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub value_path: String,
    pub total_path: String,
    /// Not shown when any condition (`0..=4`) matches the resolved data.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden_when: Vec<UiCondition>,
    /// See [`UiBlock::is_required`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub required: bool,
}

/// An instant or a range in epoch milliseconds (integer or digit string). The
/// host formats it in the viewer's locale and time zone; with `countdown` it
/// counts down to the end (or to the instant) while that is in the future.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiTimeBlock {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_path: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub countdown: bool,
    /// Not shown when any condition (`0..=4`) matches the resolved data.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden_when: Vec<UiCondition>,
    /// See [`UiBlock::is_required`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub required: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiDividerBlock {
    /// Not shown when any condition (`0..=4`) matches the resolved data.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden_when: Vec<UiCondition>,
    /// See [`UiBlock::is_required`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub required: bool,
}

/// Secondary text (an anonymity notice). Exactly one of `text` and `path`, as
/// for a text block.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiNoteBlock {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tone: Option<UiTone>,
    /// Not shown when any condition (`0..=4`) matches the resolved data.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden_when: Vec<UiCondition>,
    /// See [`UiBlock::is_required`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub required: bool,
}
