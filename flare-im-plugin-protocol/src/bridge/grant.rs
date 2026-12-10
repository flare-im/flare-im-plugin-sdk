//! Authority for one open web bundle.
use super::*;
use crate::bundle::{BundleManifest, BundleUploadSlot, WebBundleDecl};
use crate::manifest::{FlowRef, SealedField, SealedKind, TargetRef};
use crate::ui::ClientPlugin;

/// What an open bundle may do: `bundle.json` intersected with what the
/// application approved and the catalog authorizes. The engine builds it once per
/// opening ([`Self::new`]) and checks every request with it
/// ([`Self::authorize`]); hosts do not repeat the check.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BridgeGrant {
    /// The opening plugin, used for targets that omit `pluginId`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub plugin_id: String,
    /// Dependency aliases resolved for the opening plugin in this application.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub dependency_aliases: BTreeMap<String, String>,
    /// `bundle.json` permissions ∩ the catalog entry's approved permissions.
    pub permissions: BTreeSet<BridgePermission>,
    /// `bundle.json` operations ∩ the catalog's `operations`, without the
    /// catalog's `transientOperations`.
    pub operations: BTreeSet<String>,
    /// Unsealed HTTP routes for this opening, keyed by approved operation.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub http_routes: BTreeMap<String, crate::manifest::HttpBinding>,
    /// Approved operations that require `sealed.run`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub sealed_operations: BTreeMap<String, SealedField>,
    /// `bundle.json` journeys authorized by the catalog.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub flows: BTreeSet<FlowRef>,
    /// Signed upload slots matching the approved catalog entry.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub uploads: Vec<BundleUploadSlot>,
    /// Other plugins and aliases authorized for navigation, plus the opening plugin.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub navigation_targets: BTreeSet<String>,
    /// Set by the engine only when opening this page as an active journey entry.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub flow_entry: bool,
    /// `bundle.json` capabilities ∩ the catalog's `nativeCapabilities` ∩
    /// what the host offers.
    pub capabilities: BTreeSet<NativeCapability>,
    /// Signed upload capabilities before intersecting with host availability.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub declared_upload_capabilities: BTreeSet<NativeCapability>,
    /// The opening plugin's granted transient commands, callable through reauthentication.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub reauth_operations: BTreeSet<String>,
}

impl BridgeGrant {
    /// The grant of `bundle` (read from the verified archive) as `entry`
    /// (the catalog's [`WebBundleDecl`], with its approved permissions) of
    /// `plugin` (the catalog plugin) allows it on a host offering
    /// `host_native` (the wire names of the descriptor's `native`).
    pub fn new(
        bundle: &BundleManifest,
        entry: &WebBundleDecl,
        plugin: &ClientPlugin,
        host_native: &BTreeSet<String>,
    ) -> Self {
        // Inserted one by one: collecting a set sorts first, a copy of the
        // sorting code for each element type.
        let mut grant = Self {
            plugin_id: plugin.plugin_id.clone(),
            dependency_aliases: plugin.dependency_aliases.clone(),
            ..Self::default()
        };
        if bundle.uploads == entry.uploads {
            grant.uploads.clone_from(&bundle.uploads);
        }
        for operation in &bundle.operations {
            if plugin.extensions.web_bundles.iter().any(|bundle| {
                bundle
                    .uploads
                    .iter()
                    .any(|slot| slot.read_operation == *operation)
            }) {
                continue;
            }
            if plugin.operations.contains(operation)
                && !plugin.transient_operations.contains(operation)
            {
                if let Some(sealed) = plugin.sealed_operations.get(operation) {
                    grant
                        .sealed_operations
                        .insert(operation.clone(), sealed.clone());
                } else if let Some(route) = plugin.user_http_route(operation) {
                    grant.http_routes.insert(operation.clone(), route.clone());
                }
                grant.operations.insert(operation.clone());
            }
        }
        for flow in &bundle.flows {
            if plugin.flow_targets.contains(flow) {
                grant.flows.insert(flow.clone());
            }
        }
        grant
            .navigation_targets
            .clone_from(&plugin.navigation_targets);
        grant.navigation_targets.insert(plugin.plugin_id.clone());
        for permission in &bundle.permissions {
            if entry.permissions.contains(permission) {
                grant.permissions.insert(*permission);
            }
        }
        for capability in &bundle.capabilities {
            if plugin.extensions.native_capabilities.contains(capability) {
                if matches!(
                    capability,
                    NativeCapability::Camera
                        | NativeCapability::SelectImage
                        | NativeCapability::SelectFile
                        | NativeCapability::DocumentCapture
                ) {
                    grant.declared_upload_capabilities.insert(*capability);
                }
                if host_native.contains(capability.name()) {
                    grant.capabilities.insert(*capability);
                }
            }
        }
        if grant
            .capabilities
            .contains(&NativeCapability::Reauthenticate)
        {
            for operation in &plugin.transient_operations {
                if plugin.operations.contains(operation)
                    && !plugin.query_operations.contains(operation)
                {
                    grant.reauth_operations.insert(operation.clone());
                }
            }
        }
        grant
    }

    /// Resolve an allowed journey's provider after [`Self::authorize`].
    /// An unresolved reference returns `None` for the host to report as `not_found`.
    pub fn resolve_flow_plugin_id<'a>(&'a self, reference: &'a FlowRef) -> Option<&'a str> {
        if !self.flows.contains(reference) {
            return None;
        }
        self.resolve_plugin_id(reference.plugin_id.as_deref())
    }

    /// Resolve an allowed navigation target after [`Self::authorize`].
    /// An unresolved reference returns `None` for the host to report as `not_found`.
    pub fn resolve_navigation_plugin_id<'a>(&'a self, target: Option<&'a str>) -> Option<&'a str> {
        if target.is_some_and(|id| !self.navigation_targets.contains(id)) {
            return None;
        }
        self.resolve_plugin_id(target)
    }

    fn resolve_plugin_id<'a>(&'a self, target: Option<&'a str>) -> Option<&'a str> {
        let resolved = match TargetRef::parse(target.unwrap_or(&self.plugin_id))? {
            TargetRef::Plugin(id) => id,
            TargetRef::Dependency(alias) => self.dependency_aliases.get(alias)?.as_str(),
        };
        (!resolved.starts_with('@') && valid_plugin_target(resolved)).then_some(resolved)
    }

    /// Methods to report in `host.hello` for this opening. The host lists only
    /// the methods it implements and the sealed kinds its panel can collect.
    pub fn available_methods(
        &self,
        host_methods: &BTreeSet<BridgeMethod>,
        sealed_kinds: &BTreeSet<SealedKind>,
    ) -> BTreeSet<BridgeMethod> {
        host_methods
            .iter()
            .copied()
            .filter(|&method| self.method_has_grant(method, sealed_kinds))
            .collect()
    }

    fn method_has_grant(&self, method: BridgeMethod, sealed_kinds: &BTreeSet<SealedKind>) -> bool {
        if let BridgeMethodNeed::Permission(permission) = method.need()
            && !self.permissions.contains(&permission)
        {
            return false;
        }
        match method {
            BridgeMethod::PluginHttp => !self.http_routes.is_empty(),
            BridgeMethod::PluginBatch => self
                .http_routes
                .values()
                .any(|route| route.method == crate::manifest::HttpMethod::Get),
            BridgeMethod::SealedRun => self.sealed_operations.iter().any(|(op, sealed)| {
                self.operations.contains(op) && sealed_kinds.contains(&sealed.kind)
            }),
            BridgeMethod::FlowStart => !self.flows.is_empty(),
            BridgeMethod::FlowComplete => self.flow_entry,
            BridgeMethod::HostCapability => !self.capabilities.is_empty(),
            _ => true,
        }
    }

    /// Resolve only a route approved for this bundle. The host still validates
    /// the composed input against the signed operation schema before dispatch.
    pub fn resolve_http(
        &self,
        params: &PluginHttpParams,
    ) -> Result<(&str, &crate::manifest::HttpBinding), BridgeErrorCode> {
        if !self.permissions.contains(&BridgePermission::PluginHttp) {
            return Err(BridgeErrorCode::PermissionDenied);
        }
        params.validate()?;
        let mut matches = self.http_routes.iter().filter(|(operation, route)| {
            self.operations.contains(*operation)
                && !self.sealed_operations.contains_key(*operation)
                && route.audience == crate::manifest::HttpAudience::User
                && route.method == params.method
                && route.path_params(&params.path).is_some()
        });
        let (operation, route) = matches.next().ok_or(BridgeErrorCode::NotFound)?;
        if matches.next().is_some() {
            return Err(BridgeErrorCode::NotFound);
        }
        Ok((operation, route))
    }

    /// Step 5 of the check order: permission, operation or capability scope,
    /// declared journey or navigation target, and active entry for completion.
    pub fn authorize(&self, request: &BridgeRequest) -> Result<(), BridgeErrorCode> {
        let allowed = match request.method().need() {
            BridgeMethodNeed::Nothing => true,
            BridgeMethodNeed::Permission(permission) => self.permissions.contains(&permission),
            BridgeMethodNeed::Capability => match request {
                BridgeRequest::HostCapability(params) => {
                    self.capabilities.contains(&params.name)
                        || self.declared_upload_capabilities.contains(&params.name)
                }
                _ => false,
            },
        } && match request {
            BridgeRequest::PluginHttp(params) => {
                self.resolve_http(params)?;
                true
            }
            BridgeRequest::SealedRun(params) => {
                self.operations.contains(&params.operation)
                    && self.sealed_operations.contains_key(&params.operation)
            }
            BridgeRequest::FlowStart(params) => self.flows.contains(&FlowRef {
                plugin_id: params.plugin_id.clone(),
                flow: params.flow.clone(),
            }),
            BridgeRequest::FlowComplete(_) => self.flow_entry,
            BridgeRequest::UiNavigate(params) => params
                .plugin_id
                .as_ref()
                .is_none_or(|id| self.navigation_targets.contains(id)),
            _ => true,
        };
        if !allowed {
            return Err(BridgeErrorCode::PermissionDenied);
        }
        if let BridgeRequest::HostCapability(params) = request
            && params.name == NativeCapability::Reauthenticate
        {
            let params = params
                .reauthenticate()
                .ok_or(BridgeErrorCode::InvalidParams)?;
            if !self.reauth_operations.contains(&params.challenge_operation)
                || !self.reauth_operations.contains(&params.complete_operation)
            {
                return Err(BridgeErrorCode::PermissionDenied);
            }
        }
        if let BridgeRequest::SealedRun(params) = request
            && let Some(sealed) = self.sealed_operations.get(&params.operation)
            && params.input.get(&sealed.field).is_some()
        {
            return Err(BridgeErrorCode::InvalidParams);
        }
        Ok(())
    }
}
