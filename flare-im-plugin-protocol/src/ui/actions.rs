//! Fields, actions, page commands and transitions, conditions, and the shared validators.
use super::*;
use crate::bridge::{FlowResult, FlowStatus};
use crate::manifest::{FlowRef, TargetRef, valid_flow_reference, valid_relative_suffix};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiField {
    pub label: String,
    pub path: String,
    /// Display labels for enumerated values (a status shown as words, not as
    /// its wire value): words, or words with a tone ([`UiValueLabel`]). In a
    /// map with a toned label a value outside it resolves `unmapped`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub values: BTreeMap<String, UiValueLabel>,
    /// How the value reads. The resolved field keeps its plain text either way.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<UiFieldFormat>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum UiActionStyle {
    Primary,
    Danger,
}
/// The list group a page draws a destination action in: `common` (everyday
/// destinations) or `records` (records and settings). Presentation only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum UiActionGroup {
    Common,
    Records,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiAction {
    pub id: String,
    pub label: String,
    pub target: UiActionTarget,
    #[serde(default)]
    pub input: BTreeMap<String, String>,
    /// Resolved admin page actions only ([`crate::admin::AdminPage::resolve`];
    /// never declared): by input name, the page data at its `input` path, null
    /// where the page holds none. The console holds no page data and sends
    /// these back as the action's input. A null reaches the operation as absent
    /// unless the root `required` of its input schema lists it (then refused).
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub values: Map<String, Value>,
    /// Presentation only: the action is omitted when any condition matches. The
    /// plugin still authorizes every invocation; hiding is never a permission.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden_when: Vec<UiCondition>,
    /// Presentation only: the action is drawn disabled, with `disabledReason`
    /// under it (docs/plugin-experience.md R2.5), when any condition matches
    /// (`0..=4`, read like `hiddenWhen`, which goes first). Disabling is never
    /// a permission either. Not on an action a rows block owns.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub disabled_when: Vec<UiCondition>,
    /// Why the action is unavailable (translated through `texts`): required
    /// with `disabledWhen` and only with it. A resolved action carries it only
    /// while a condition matches; kits read its presence as disabled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disabled_reason: Option<String>,
    /// Ids of document inputs the host collects first (at most
    /// [`MAX_UI_INPUTS`], operation or transient reauthenticate targets);
    /// their validated values join the action input under their ids, which
    /// must not repeat a declared input name.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub form: Vec<String>,
    /// Asked before invoking (translated through `texts`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirm: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<UiActionStyle>,
    /// Presentation only: the page list group the action is drawn in
    /// (docs/plugin-experience.md R2.1). Absent: one ungrouped list.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<UiActionGroup>,
    /// An optional [`crate::manifest::KIT_ICONS`] name beside the action label.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "crate::manifest::kit_icon_schema")]
    pub icon: Option<String>,
    /// Where the host shows the action: the button row (default) or the
    /// card's overflow menu (⋯). A resolved view lists them apart
    /// ([`ResolvedPluginView::actions`], [`ResolvedPluginView::menu_actions`]);
    /// `hiddenWhen` applies to both. An action a block owns (a choices
    /// submit, a row action) is never placed in the menu.
    #[serde(default, skip_serializing_if = "UiActionPlacement::is_buttons")]
    pub placement: UiActionPlacement,
    /// Page commands persist before dispatch. Retry/ack use the original
    /// authenticated journal record; a host cannot replace an unknown result.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<UiPageCommand>,
    /// Continue only after a verified successful operation or journey response.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub continuation: Option<UiActionContinuation>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiPageCommand {
    pub slot: String,
    #[serde(default)]
    pub mode: UiPageCommandMode,
    #[serde(default)]
    pub terminal_error_codes: Vec<String>,
}
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum UiPageCommandMode {
    #[default]
    Submit,
    Retry,
    Acknowledge,
    /// Query the immutable authenticated intent; never replay its write.
    Observe,
}
/// A page transition, or a journey followed by a page transition.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum UiActionContinuation {
    Page(UiPageTransition),
    Flow(UiFlowTransition),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiFlowTransition {
    /// Omit for this plugin, or name a declared dependency or `@alias`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin_id: Option<String>,
    /// Relative journey id, `flow.<name>`.
    pub flow: String,
    /// Input names and paths into the initiating operation's result data.
    #[serde(default)]
    pub input: BTreeMap<String, String>,
    /// Open this page after completion. Paths start in `/operation` (the
    /// initiating operation's result data) or `/output` (the journey output).
    /// The target is relative to the initiating plugin. `run` may name the
    /// page's action that finishes the work (a send after the payment): the
    /// completed journey is the viewer's approval. Never `actionId`.
    pub next: UiPageTransition,
}
impl UiFlowTransition {
    pub fn flow_ref(&self) -> FlowRef {
        FlowRef {
            plugin_id: self.plugin_id.clone(),
            flow: self.flow.clone(),
        }
    }

    pub fn validate(&self) -> Result<()> {
        self.next.validate()?;
        if !valid_flow_reference(self.plugin_id.as_deref(), &self.flow)
            || !valid_bindings(&self.input)
            || !self
                .next
                .input
                .values()
                .all(|path| path.starts_with("/operation/") || path.starts_with("/output/"))
            || self.next.action_id.is_some()
        {
            return Err(ProtocolError::Denied("invalid flow transition"));
        }
        Ok(())
    }

    pub fn bind_input(&self, operation_data: &Value) -> Result<Value> {
        self.validate()?;
        bind_inputs(&self.input, operation_data)
    }

    pub fn resolve_next(
        &self,
        operation_data: &Value,
        result: &FlowResult,
    ) -> Result<Option<Value>> {
        self.validate()?;
        if result.status != FlowStatus::Completed {
            return Ok(None);
        }
        self.next.resolve(&serde_json::json!({
            "operation": operation_data,
            "output": result.output,
        }))
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiPageTransition {
    pub page: String,
    /// Execute this declared, form-free durable action after the initiating
    /// operation succeeds. Never executed when a page is read or opened.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin_id: Option<String>,
    #[serde(default)]
    pub input: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when: Option<UiCondition>,
    /// An action of the opened page the host runs once that page has loaded
    /// for this navigation, as if the viewer chose it: only when the
    /// resolved page lists it as a shown, enabled operation without a form
    /// or confirmation, and never on a refresh, a return or a later open.
    /// Not with `actionId`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<String>,
}
impl UiPageTransition {
    /// Apply the transition's condition and bind only its declared parameters.
    pub fn resolve_payload(&self, data: &Value) -> Result<Option<Value>> {
        self.validate()?;
        if self.when.as_ref().is_some_and(|c| !c.matches(data, "")) {
            return Ok(None);
        }
        bind_inputs(&self.input, data).map(Some)
    }

    pub fn resolve(&self, data: &Value) -> Result<Option<Value>> {
        let Some(payload) = self.resolve_payload(data)? else {
            return Ok(None);
        };
        let mut target = serde_json::json!({"kind":"page","page":self.page});
        if let Some(id) = &self.plugin_id {
            target["pluginId"] = Value::from(id.clone());
        }
        let mut next = serde_json::json!({"kind":"host","target":target,"payload":payload});
        if let Some(run) = &self.run {
            next["run"] = Value::from(run.clone());
        }
        Ok(Some(next))
    }
    pub fn validate(&self) -> Result<()> {
        if self.action_id.as_deref().is_some_and(|id| !valid_name(id))
            || self.run.as_deref().is_some_and(|id| {
                self.action_id.is_some()
                    || id.is_empty()
                    || id.len() > 64
                    || !id
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
            })
            || self.page.is_empty()
            || self.page.len() > 160
            || !valid_bindings(&self.input)
            || !valid_page_reference(self.plugin_id.as_deref(), &self.page)
            || self.when.as_ref().is_some_and(|c| !c.is_valid())
        {
            return Err(ProtocolError::Denied("invalid page transition"));
        }
        Ok(())
    }
}

pub(crate) fn valid_page_reference(plugin_id: Option<&str>, page: &str) -> bool {
    plugin_id.is_none_or(|id| match TargetRef::parse(id) {
        Some(TargetRef::Plugin(_)) => true,
        Some(TargetRef::Dependency(_)) => page.len() <= 160 && valid_relative_suffix(page),
        None => false,
    })
}
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum UiActionPlacement {
    #[default]
    Buttons,
    Menu,
}
impl UiActionPlacement {
    pub fn is_buttons(&self) -> bool {
        *self == Self::Buttons
    }
}
/// A data-only test on the data the document is resolved against (for a row
/// action, on the row). No expressions: a value list, the viewer, presence, or
/// all of a few such tests. Exactly one of `anyOf`, `viewer`, `exists` and
/// `allOf` is given.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiCondition {
    /// The value `anyOf`, `viewer` and `exists` test; required with them and
    /// absent with `allOf`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// Matches when the value (text, number or bool) is one of these.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub any_of: Vec<String>,
    /// Matches when the viewer is the value, or an element of an array value.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub viewer: bool,
    /// Matches when the value is present and not empty (null, "", [] and {}
    /// are empty; false and 0 are present).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub exists: bool,
    /// Matches when every one of these conditions matches (`1..=4`, each with
    /// its own `path`). One level only: they may not hold `allOf` themselves.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub all_of: Vec<UiCondition>,
    /// Inverts the match. For `anyOf` and `viewer` a missing value never
    /// matches either way, so older payloads without the path keep the action;
    /// a negated `exists` matches a missing value; a negated `allOf` matches
    /// when not every condition matches (each still follows its own rules).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub negate: bool,
}
pub(crate) fn scalar_text(value: &Value) -> Option<String> {
    match value {
        Value::String(v) => Some(v.chars().take(1024).collect()),
        Value::Number(v) => Some(v.to_string()),
        Value::Bool(v) => Some(v.to_string()),
        _ => None,
    }
}
impl UiCondition {
    pub(crate) fn is_valid(&self) -> bool {
        self.is_valid_at(true)
    }
    fn is_valid_at(&self, top_level: bool) -> bool {
        let one_test = [
            !self.any_of.is_empty(),
            self.viewer,
            self.exists,
            !self.all_of.is_empty(),
        ]
        .into_iter()
        .filter(|test| *test)
        .count()
            == 1;
        if !one_test {
            return false;
        }
        if !self.all_of.is_empty() {
            return top_level
                && self.path.is_none()
                && self.all_of.len() <= MAX_UI_CONDITIONS
                && self.all_of.iter().all(|c| c.is_valid_at(false));
        }
        self.path.as_deref().is_some_and(valid_path)
            && self.any_of.len() <= 16
            && self.any_of.iter().all(|v| !v.is_empty() && v.len() <= 64)
    }
    pub(crate) fn matches(&self, data: &Value, viewer: &str) -> bool {
        if !self.all_of.is_empty() {
            return self.all_of.iter().all(|c| c.matches(data, viewer)) != self.negate;
        }
        let value = self
            .path
            .as_deref()
            .and_then(|path| data.pointer(path))
            .filter(|v| !v.is_null());
        if self.exists {
            let present = value.is_some_and(|value| match value {
                Value::String(s) => !s.is_empty(),
                Value::Array(items) => !items.is_empty(),
                Value::Object(object) => !object.is_empty(),
                _ => true,
            });
            return present != self.negate;
        }
        let Some(value) = value else {
            return false;
        };
        let hit = (!self.any_of.is_empty()
            && scalar_text(value).is_some_and(|text| self.any_of.contains(&text)))
            || (self.viewer
                && !viewer.is_empty()
                && match value {
                    Value::Array(items) => items.iter().any(|item| item.as_str() == Some(viewer)),
                    other => other.as_str() == Some(viewer),
                });
        hit != self.negate
    }
}
/// JSON pointer of at most 128 bytes with non-empty `[A-Za-z0-9_]` segments.
pub(crate) fn valid_path(path: &str) -> bool {
    path.len() <= 128
        && path.starts_with('/')
        && path
            .split('/')
            .skip(1)
            .all(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'))
}
pub(crate) fn valid_text(s: &str) -> bool {
    !s.trim().is_empty() && s.len() <= MAX_UI_TEXT_BYTES && !s.chars().any(char::is_control)
}
pub(crate) fn valid_long_text(s: &str) -> bool {
    !s.trim().is_empty()
        && s.len() <= MAX_UI_LONG_TEXT_BYTES
        && !s.chars().any(|c| c.is_control() && c != '\n')
}
/// Action input names and input ids: `[A-Za-z0-9_]{1,64}`.
pub(crate) fn valid_name(s: &str) -> bool {
    !s.is_empty() && s.len() <= 64 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}
pub(crate) fn valid_field(field: &UiField) -> bool {
    valid_text(&field.label)
        && valid_path(&field.path)
        && field.values.len() <= 32
        && field
            .values
            .iter()
            .all(|(value, label)| !value.is_empty() && value.len() <= 64 && label.is_valid())
        && field.format.as_ref().is_none_or(UiFieldFormat::is_valid)
}
pub(crate) fn valid_bindings(input: &BTreeMap<String, String>) -> bool {
    input.len() <= 32
        && input
            .iter()
            .all(|(name, path)| valid_name(name) && valid_path(path))
}
/// Exact locale first, then the same language (`en`, `en-GB` → `en-US`).
pub(crate) fn translation_for<'a>(
    translations: &'a BTreeMap<String, UiTranslation>,
    locale: &str,
) -> Option<&'a UiTranslation> {
    if let Some(exact) = translations.get(locale) {
        return Some(exact);
    }
    let language = |tag: &str| {
        tag.split(['-', '_'])
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase()
    };
    let wanted = language(locale);
    (!wanted.is_empty())
        .then(|| {
            translations
                .iter()
                .find(|(tag, _)| language(tag) == wanted)
                .map(|(_, t)| t)
        })
        .flatten()
}
/// `source` in the view language, through the translation's `texts`.
pub(crate) fn translate(translation: Option<&UiTranslation>, source: &str) -> String {
    translation
        .and_then(|t| t.texts.get(source))
        .map_or(source, String::as_str)
        .to_owned()
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum UiActionTarget {
    Operation {
        operation: String,
    },
    Page {
        page: String,
        #[serde(rename = "pluginId", default, skip_serializing_if = "Option::is_none")]
        plugin_id: Option<String>,
    },
    /// Start a journey, optionally in a dependency.
    Flow {
        #[serde(rename = "pluginId", default, skip_serializing_if = "Option::is_none")]
        plugin_id: Option<String>,
        flow: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        input: Option<Value>,
    },
    /// Finish the journey opened at this page.
    Complete {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        output: Option<Value>,
    },
    /// A host capability. `params` has the fixed shape of the capability
    /// ([`NativeCapability::accepts`]); `into` names an input of the same
    /// document the result is written to ([`NativeCapability::into_kinds`]).
    Native {
        capability: NativeCapability,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        params: Option<NativeParams>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        into: Option<String>,
    },
}
kind_tagged! {
    UiActionTarget = "UiActionTarget", deny_unknown_fields {
        "operation" => Operation { operation: String },
        "page" => Page {
            page: String,
            #[serde(rename = "pluginId", default)]
            plugin_id: Option<String>,
        },
        "flow" => Flow {
            #[serde(rename = "pluginId", default)]
            plugin_id: Option<String>,
            flow: String,
            #[serde(default)]
            input: Option<Value>,
        },
        "complete" => Complete {
            #[serde(default)]
            output: Option<Value>,
        },
        "native" => Native {
            capability: NativeCapability,
            #[serde(default)]
            params: Option<NativeParams>,
            #[serde(default)]
            into: Option<String>,
        },
    }
}
impl UiActionTarget {
    /// A native target without parameters or `into`.
    pub fn native(capability: NativeCapability) -> Self {
        Self::Native {
            capability,
            params: None,
            into: None,
        }
    }
}
