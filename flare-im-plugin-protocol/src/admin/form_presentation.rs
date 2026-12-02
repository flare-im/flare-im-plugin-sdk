//! Presentation and exact integer constraints for declared management forms.
use super::{
    AdminLabel, AdminPage, MAX_ADMIN_DESCRIPTION_BYTES, label, segment, unique, valid_caption,
};
use crate::ui::UiInputKind;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AdminFormPresentation {
    /// Confirmation captions keyed by the id of an action on this page.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub submit_labels: BTreeMap<String, AdminLabel>,
    /// Optional groups of declared form inputs, in display order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[schemars(length(max = 12))]
    pub sections: Vec<AdminFormSection>,
    /// Exact positive integer bounds for text inputs of the page's inline form.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub positive_integer_fields: BTreeMap<String, AdminPositiveIntegerField>,
    /// Inline form references refreshed after success or these declared refusal codes.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub refresh_references: BTreeMap<String, Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AdminPositiveIntegerField {
    /// Canonical base-ten integer string so every host can compare it exactly.
    pub maximum: String,
    pub invalid: AdminLabel,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub not_above: Option<AdminIntegerFieldLimit>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AdminIntegerFieldLimit {
    pub field: String,
    pub message: AdminLabel,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AdminFormSection {
    pub id: String,
    pub title: AdminLabel,
    pub fields: Vec<String>,
}

impl AdminFormPresentation {
    pub fn is_empty(&self) -> bool {
        self.submit_labels.is_empty()
            && self.sections.is_empty()
            && self.positive_integer_fields.is_empty()
            && self.refresh_references.is_empty()
    }

    pub(super) fn valid_for(&self, page: &AdminPage) -> bool {
        if self.is_empty() {
            return true;
        }
        let forms: Vec<_> = page.form_actions().collect();
        let fields: BTreeSet<_> = forms.iter().flat_map(|action| &action.form).collect();
        let mut grouped = BTreeSet::new();
        self.submit_labels
            .iter()
            .all(|(id, caption)| label(caption) && forms.iter().any(|action| &action.id == id))
            && self.valid_inline_fields(page)
            && self.sections.len() <= 12
            && unique(self.sections.iter().map(|section| section.id.as_str()))
            && self.sections.iter().all(|section| {
                segment(&section.id)
                    && label(&section.title)
                    && !section.fields.is_empty()
                    && section
                        .fields
                        .iter()
                        .all(|field| fields.contains(field) && grouped.insert(field))
            })
    }
    fn valid_inline_fields(&self, page: &AdminPage) -> bool {
        let rules = &self.positive_integer_fields;
        if rules.is_empty() && self.refresh_references.is_empty() {
            return true;
        }
        let Some(action) = page.inline_form_action() else {
            return false;
        };
        rules.iter().all(|(id, rule)| {
            action.form.contains(id)
                && page
                    .document
                    .inputs
                    .iter()
                    .any(|input| &input.id == id && input.kind == UiInputKind::Text)
                && rule
                    .maximum
                    .parse::<u128>()
                    .is_ok_and(|n| n > 0 && n.to_string() == rule.maximum)
                && valid_caption(&rule.invalid, MAX_ADMIN_DESCRIPTION_BYTES)
                && rule.not_above.as_ref().is_none_or(|limit| {
                    &limit.field != id
                        && rules.contains_key(&limit.field)
                        && valid_caption(&limit.message, MAX_ADMIN_DESCRIPTION_BYTES)
                })
        }) && self.refresh_references.iter().all(|(id, codes)| {
            action.form.contains(id)
                && page
                    .document
                    .inputs
                    .iter()
                    .any(|input| &input.id == id && input.reference.is_some())
                && codes.len() <= 16
                && unique(codes.iter().map(String::as_str))
                && codes.iter().all(|code| {
                    code.len() <= 64
                        && code.as_bytes().first().is_some_and(u8::is_ascii_uppercase)
                        && code
                            .bytes()
                            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
                })
        })
    }
}
