//! A list page drawn as a flow: its source result is the flow, and some of its
//! same-plugin page links open beside the flow instead of navigating away.
use super::{AdminPage, AdminPageKind, PluginAdmin, unique};
use crate::ui::{UiActionTarget, valid_name};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Pages a flow may open beside itself.
pub const MAX_FLOW_TOOLS: usize = 8;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AdminFlowPresentation {
    /// The filter naming the flow subject. The page's source result carries
    /// the same field, and a link opens a tool only while it binds this filter.
    pub subject_filter: String,
    /// The filter naming one node of the flow; a tool opened for a node is
    /// titled with that node.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub node_filter: Option<String>,
    /// Pages of this plugin opened beside the flow when a page link targets
    /// them (`1..=8`). Each is the target of one of this page's actions.
    pub tools: Vec<String>,
    /// One of `tools` whose source result is a trial run shown on the flow.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trial: Option<String>,
}

impl AdminFlowPresentation {
    pub(super) fn valid_for(&self, page: &AdminPage, admin: &PluginAdmin) -> bool {
        let linked = |tool: &str| {
            page.document.actions.iter().any(|action| {
                matches!(&action.target, UiActionTarget::Page { page, plugin_id: None } if page == tool)
            }) && admin.pages.iter().any(|candidate| candidate.id == tool)
        };
        let filters = page.document.filter_inputs();
        let filter = |id: &str| valid_name(id) && filters.iter().any(|input| input.id == id);
        page.kind == AdminPageKind::List
            && filter(&self.subject_filter)
            && self
                .node_filter
                .as_deref()
                .is_none_or(|id| valid_name(id) && id != self.subject_filter)
            && (1..=MAX_FLOW_TOOLS).contains(&self.tools.len())
            && unique(self.tools.iter().map(String::as_str))
            && self
                .tools
                .iter()
                .all(|tool| tool != &page.id && linked(tool))
            && self
                .trial
                .as_ref()
                .is_none_or(|trial| self.tools.contains(trial))
    }
}
