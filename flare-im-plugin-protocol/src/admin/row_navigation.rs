//! Nested admin list presentation built on authorized same-plugin row links.
use super::{AdminLabel, AdminPage, AdminPageKind, PluginAdmin, label, unique};
use crate::{
    manifest::PluginManifest,
    ui::{UiAction, UiActionTarget},
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AdminRowNavigation {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expansion: Option<AdminExpandedRow>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picker: Option<AdminRowPicker>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AdminExpandedRow {
    pub link: String,
    /// Shared filters carried from the current parent read. Row bindings take precedence.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inherit_filters: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AdminRowPicker {
    pub link: String,
    /// Row command of the linked list that submits the selected record.
    pub action: String,
    pub label: AdminLabel,
    /// Optional bound filter whose user is shown above the picker.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subject_filter: Option<String>,
}

impl AdminRowNavigation {
    pub fn is_empty(&self) -> bool {
        self.expansion.is_none() && self.picker.is_none()
    }

    pub(super) fn valid_for(
        &self,
        parent: &AdminPage,
        admin: &PluginAdmin,
        manifest: &PluginManifest,
    ) -> bool {
        if self.is_empty() {
            return true;
        }
        if parent.kind != AdminPageKind::List {
            return false;
        }
        self.expansion.as_ref().is_none_or(|expand| {
            child_for(parent, admin, &expand.link).is_some_and(|(_, child)| {
                let parent_filters = parent.document.filter_inputs();
                let child_filters = child.document.filter_inputs();
                unique(expand.inherit_filters.iter().map(String::as_str))
                    && expand.inherit_filters.iter().all(|id| {
                        parent_filters.iter().any(|f| &f.id == id
                            && child_filters.iter().any(|target| &target.id == id && f.kind == target.kind))
                    })
            })
        }) && self.picker.as_ref().is_none_or(|picker| {
            self.expansion.as_ref().is_none_or(|expand| expand.link != picker.link)
                && label(&picker.label)
                && child_for(parent, admin, &picker.link).is_some_and(|(link, child)| {
                    picker.subject_filter.as_ref().is_none_or(|id| link.input.contains_key(id))
                        && child.document.rows().is_some_and(|rows| rows.actions.contains(&picker.action))
                        && child.document.actions.iter().find(|action| action.id == picker.action)
                            .is_some_and(|action| {
                                !action.form.is_empty()
                                    && matches!(&action.target, UiActionTarget::Operation { operation }
                                        if admin.operation(operation).is_some() && manifest.operation(operation).is_some_and(|op| op.is_command()))
                            })
                })
        })
    }
}

fn child_for<'a>(
    parent: &'a AdminPage,
    admin: &'a PluginAdmin,
    id: &str,
) -> Option<(&'a UiAction, &'a AdminPage)> {
    let rows = parent.document.rows()?;
    if !rows.actions.iter().any(|action| action == id)
        || parent
            .detail
            .as_ref()
            .is_some_and(|detail| detail.document.actions.iter().any(|action| action.id == id))
    {
        return None;
    }
    let link = parent
        .document
        .actions
        .iter()
        .find(|action| action.id == id)?;
    let UiActionTarget::Page {
        page,
        plugin_id: None,
    } = &link.target
    else {
        return None;
    };
    let child = admin.page(page)?;
    let target = child.document.rows()?;
    let same_scope = admin.operation(&rows.source)?.scope == admin.operation(&target.source)?.scope;
    (child.kind == AdminPageKind::List
        && child.row_navigation.is_empty()
        && same_scope
        && !link.input.is_empty())
    .then_some((link, child))
}
