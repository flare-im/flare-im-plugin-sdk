//! Manifest declaration of an operation's confidential input.
use super::*;
use crate::ui::MAX_UI_TEXT_BYTES;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SealedField {
    pub field: String,
    pub kind: SealedKind,
    /// The title shown by the host's sealed input panel.
    #[schemars(length(min = 1, max = MAX_UI_TEXT_BYTES))]
    pub prompt: String,
    /// Publisher-owned overrides by locale.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[schemars(extend(
        "maxProperties" = 16,
        "propertyNames" = serde_json::json!({"pattern": "^[A-Za-z0-9-]{1,32}$"}),
        "additionalProperties" = serde_json::json!({"type": "string", "minLength": 1, "maxLength": MAX_UI_TEXT_BYTES}),
    ))]
    pub prompt_i18n: BTreeMap<String, String>,
    /// An independently entered confirmation for a reauthentication completion.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirmation: Option<SealedConfirmation>,
}

impl SealedField {
    /// The exact locale's prompt, then a prompt in its language, then the default.
    pub fn localized_prompt(&self, locale: &str) -> &str {
        localized_text(&self.prompt_i18n, locale).unwrap_or(&self.prompt)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SealedConfirmation {
    pub field: String,
    #[schemars(length(min = 1, max = MAX_UI_TEXT_BYTES))]
    pub prompt: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub prompt_i18n: BTreeMap<String, String>,
}

impl SealedConfirmation {
    pub fn localized_prompt(&self, locale: &str) -> &str {
        localized_text(&self.prompt_i18n, locale).unwrap_or(&self.prompt)
    }
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "lowercase")]
pub enum SealedKind {
    Pin,
    Password,
}

impl PluginOperation {
    pub(super) fn validate_sealed(&self) -> Result<()> {
        let Some(sealed) = &self.sealed else {
            return Ok(());
        };
        ensure(
            self.is_command() && (!self.transient || sealed.confirmation.is_some()),
            "operations.sealed",
            "sealed fields require a command, and transient commands require confirmation",
        )?;
        let valid_field = |field: &str| {
            !matches!(field, "" | "commandId" | "command_id")
                && self
                    .input_schema
                    .get("properties")
                    .and_then(Value::as_object)
                    .and_then(|properties| properties.get(field))
                    .and_then(|property| property.get("type"))
                    .and_then(Value::as_str)
                    == Some("string")
        };
        ensure(
            valid_field(&sealed.field),
            "operations.sealed.field",
            "must name a top-level string property of inputSchema",
        )?;
        bounded(
            &sealed.prompt,
            MAX_UI_TEXT_BYTES,
            "operations.sealed.prompt",
        )?;
        localized(
            &sealed.prompt_i18n,
            MAX_UI_TEXT_BYTES,
            "operations.sealed.promptI18n",
        )?;
        if let Some(confirmation) = &sealed.confirmation {
            ensure(
                self.transient
                    && confirmation.field != sealed.field
                    && valid_field(&confirmation.field),
                "operations.sealed.confirmation.field",
                "must name a different top-level string property of a transient command",
            )?;
            bounded(
                &confirmation.prompt,
                MAX_UI_TEXT_BYTES,
                "operations.sealed.confirmation.prompt",
            )?;
            localized(
                &confirmation.prompt_i18n,
                MAX_UI_TEXT_BYTES,
                "operations.sealed.confirmation.promptI18n",
            )?;
        }
        Ok(())
    }
}
