//! Journey declarations and references shared by actions, bundles and the bridge.
use super::*;

pub const MAX_FLOW_REF_BYTES: usize = 160;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FlowRef {
    /// Omit for this plugin, or name a declared dependency or an `@alias`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin_id: Option<String>,
    /// A relative journey id, `flow.<name>`.
    pub flow: String,
}

pub(crate) fn valid_plugin_target(target: &str) -> bool {
    match TargetRef::parse(target) {
        Some(TargetRef::Plugin(id)) => is_identifier(id),
        Some(TargetRef::Dependency(_)) => true,
        None => false,
    }
}

pub(crate) fn valid_flow_reference(plugin_id: Option<&str>, flow: &str) -> bool {
    plugin_id.is_none_or(valid_plugin_target)
        && flow.len() <= MAX_FLOW_REF_BYTES
        && flow.starts_with("flow.")
        && valid_relative_suffix(flow)
}

impl FlowRef {
    pub fn is_valid(&self) -> bool {
        valid_flow_reference(self.plugin_id.as_deref(), &self.flow)
    }
}

impl PluginManifest {
    /// Whether the source can refer to this journey. A dependency's availability
    /// and contribution are checked when its reference is resolved.
    pub fn declares_flow_target(&self, plugin_id: Option<&str>, flow: &str) -> bool {
        if !valid_flow_reference(plugin_id, flow) {
            return false;
        }
        match TargetRef::parse(plugin_id.unwrap_or(&self.plugin_id)) {
            Some(TargetRef::Dependency(alias)) => self.declares_relative_target(alias, flow),
            Some(TargetRef::Plugin(id)) if id != self.plugin_id => {
                self.declares_direct_dependency(id)
            }
            Some(TargetRef::Plugin(_)) => self
                .contribution(&format!("{}.{flow}", self.plugin_id))
                .is_some_and(|contribution| contribution.kind == UiContributionKind::Flow),
            None => false,
        }
    }

    pub fn is_flow_entry(&self, page: &str) -> bool {
        self.client_extensions
            .contributions
            .iter()
            .any(|contribution| {
                contribution.kind == UiContributionKind::Flow
                    && contribution.entry.as_deref() == Some(page)
            })
    }

    pub(super) fn validate_flow_contribution(&self, contribution: &UiContribution) -> Result<()> {
        let field = "clientExtensions.contributions";
        if contribution.kind != UiContributionKind::Flow {
            return ensure(
                contribution.entry.is_none()
                    && contribution.input_schema.is_none()
                    && contribution.output_schema.is_none(),
                field,
                "entry, inputSchema and outputSchema are flow-only",
            );
        }
        ensure(
            self.plugin_id.starts_with("plugin.")
                && contribution
                    .id
                    .strip_prefix(&format!("{}.", self.plugin_id))
                    .is_some_and(|flow| valid_flow_reference(None, flow)),
            field,
            "flow id must be plugin.<id>.flow.<name>",
        )?;
        ensure(
            contribution
                .entry
                .as_deref()
                .and_then(|id| self.contribution(id))
                .is_some_and(|entry| entry.kind == UiContributionKind::Page),
            field,
            "flow entry must name a page contribution of this plugin",
        )?;
        for schema in [&contribution.input_schema, &contribution.output_schema] {
            let schema = schema
                .as_ref()
                .filter(|schema| schema.is_object() || schema.is_boolean())
                .ok_or_else(|| ProtocolError::InvalidManifest {
                    field: field.to_owned(),
                    reason: "flow requires inputSchema and outputSchema as JSON Schemas".to_owned(),
                })?;
            schema_local_refs(schema, field)?;
        }
        ensure(
            contributions::is_empty_document(&contribution.schema)
                && contribution.variants.is_empty()
                && contribution.min_client.is_empty(),
            field,
            "flow presentation is defined on its entry page",
        )?;
        self.validate_contribution_surface(contribution)
    }
}
