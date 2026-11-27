//! PluginManifest::validate: every declaration checked against the bounds and against each other.
use super::*;

impl PluginManifest {
    pub fn validate(&self) -> Result<()> {
        ensure(
            self.manifest_version == MANIFEST_VERSION,
            "manifestVersion",
            "unsupported version",
        )?;
        ensure(
            self.api_version == PLUGIN_API_VERSION,
            "apiVersion",
            "unsupported API version",
        )?;
        identifier(&self.plugin_id, "pluginId")?;
        ensure(self.plugin_id.len() <= 128, "pluginId", "too long")?;
        ensure(
            self.version.len() <= 64 && semver::Version::parse(&self.version).is_ok(),
            "version",
            "expected semantic version",
        )?;
        bounded(&self.display_name, 160, "displayName")?;
        localized(&self.display_name_i18n, 160, "displayNameI18n")?;
        ensure(self.description.len() <= 4000, "description", "too long")?;
        identifier(&self.publisher.publisher_id, "publisher.publisherId")?;
        bounded(&self.publisher.display_name, 160, "publisher.displayName")?;
        if let Some(range) = &self.host_version_range {
            version_range(range, "hostVersionRange")?;
        }
        match &self.runtime {
            PluginRuntime::Grpc { service, protocol } => {
                bounded(service, 256, "runtime.service")?;
                ensure(
                    protocol == "flare.capability.v1",
                    "runtime.protocol",
                    "unsupported protocol",
                )?;
            }
            PluginRuntime::Wasm {
                module,
                abi_version,
                max_memory_pages,
                max_fuel,
            } => {
                bounded(module, 512, "runtime.module")?;
                ensure(
                    !module.starts_with('/')
                        && !module.contains('\\')
                        && module
                            .split('/')
                            .all(|part| !part.is_empty() && part != "." && part != ".."),
                    "runtime.module",
                    "expected relative artifact path",
                )?;
                bounded(abi_version, 32, "runtime.abiVersion")?;
                ensure(
                    (1..=65536).contains(max_memory_pages),
                    "runtime.maxMemoryPages",
                    "out of range",
                )?;
                ensure(*max_fuel > 0, "runtime.maxFuel", "must be positive")?;
            }
            PluginRuntime::Client => {}
        }
        if let Some(artifact) = &self.artifact {
            ensure(
                is_sha256_digest(&artifact.digest),
                "artifact.digest",
                "expected sha256 digest",
            )?;
            bounded(&artifact.signature_ref, 512, "artifact.signatureRef")?;
        } else {
            ensure(
                matches!(self.runtime, PluginRuntime::Client),
                "artifact",
                "server runtime requires signed artifact reference",
            )?;
        }
        ensure(
            self.dependencies.len() <= 64,
            "dependencies",
            "too many dependencies",
        )?;
        ensure(
            self.service_operations.len() <= 256,
            "serviceOperations",
            "too many service operations",
        )?;
        let client_ops = self.client_operation_refs();
        let mut service_ops = BTreeSet::new();
        for service in &self.service_operations {
            if !service_ops.insert(&service.operation)
                || self.operation(&service.operation).is_none()
                || self.admin_operations().contains(&service.operation)
                || client_ops.contains(&service.operation)
            {
                return Err(ProtocolError::Denied(
                    "invalid service operation declaration",
                ));
            }
        }
        let mut dependencies = BTreeSet::new();
        for dep in &self.dependencies {
            identifier(&dep.plugin_id, "dependencies.pluginId")?;
            ensure(
                dep.plugin_id != self.plugin_id && dependencies.insert(&dep.plugin_id),
                "dependencies",
                "duplicate or self dependency",
            )?;
            version_range(&dep.version_range, "dependencies.versionRange")?;
        }
        let mut permissions = BTreeSet::new();
        for permission in &self.permissions {
            identifier(&permission.id, "permissions.id")?;
            ensure(
                permissions.insert(permission.id.as_str()),
                "permissions",
                "duplicate permission",
            )?;
            bounded(&permission.description, 1000, "permissions.description")?;
            unique_identifiers(&permission.data_scopes, "permissions.dataScopes")?;
        }
        ensure(
            !self.capabilities.is_empty() && self.capabilities.len() <= 128,
            "capabilities",
            "expected 1..128 capabilities",
        )?;
        let mut capabilities = BTreeSet::new();
        let mut operation_ids = BTreeSet::new();
        for cap in &self.capabilities {
            identifier(&cap.id, "capabilities.id")?;
            ensure(
                capabilities.insert(&cap.id),
                "capabilities",
                "duplicate capability",
            )?;
            ensure(
                !cap.operations.is_empty() && cap.operations.len() <= 256,
                "capabilities.operations",
                "expected 1..256 operations",
            )?;
            for op in &cap.operations {
                identifier(&op.id, "operations.id")?;
                ensure(
                    operation_ids.insert(format!("{}.{}", cap.id, op.id)),
                    "operations",
                    "duplicate wire operation",
                )?;
                ensure(
                    cap.id.len() + 1 + op.id.len() <= 128,
                    "operations.id",
                    "wire operation exceeds 128 bytes",
                )?;
                schema(&op.input_schema, "operations.inputSchema")?;
                schema(&op.output_schema, "operations.outputSchema")?;
                permission_refs(&op.permission_ids, &permissions, "operations.permissionIds")?;
                let mut host_capabilities = BTreeSet::new();
                for capability in &op.host_capabilities {
                    ensure(
                        host_capabilities.insert(capability),
                        "operations.hostCapabilities",
                        "duplicate host capability",
                    )?;
                    ensure(
                        self.permissions.iter().any(|permission| {
                            op.permission_ids.contains(&permission.id)
                                && permission
                                    .data_scopes
                                    .iter()
                                    .any(|scope| scope == capability.id())
                        }),
                        "operations.hostCapabilities",
                        "host capability requires an explicit operation permission data scope",
                    )?;
                }
                ensure(
                    (1..=120000).contains(&op.timeout_ms),
                    "operations.timeoutMs",
                    "out of range",
                )?;
                ensure(
                    !op.owner_scoped || op.mode == OperationMode::Query,
                    "operations.ownerScoped",
                    "query operations only",
                )?;
                ensure(
                    !op.transient || op.mode == OperationMode::Command,
                    "operations.transient",
                    "command operations only",
                )?;
            }
        }
        ensure(
            operation_ids.len() <= 256,
            "capabilities.operations",
            "expected at most 256 total wire operations",
        )?;
        let mut event_ids = BTreeSet::new();
        for event in &self.events {
            identifier(&event.id, "events.id")?;
            ensure(event_ids.insert(&event.id), "events", "duplicate event")?;
            ensure(
                event.schema_version > 0,
                "events.schemaVersion",
                "must be positive",
            )?;
            schema(&event.schema, "events.schema")?;
        }
        ensure(
            self.event_subscriptions.len() <= MAX_EVENT_SUBSCRIPTIONS,
            "eventSubscriptions",
            "at most 32 subscriptions",
        )?;
        let mut subscriptions = BTreeSet::new();
        for subscription in &self.event_subscriptions {
            use crate::event::{MESSAGE_BODY_SCOPE, MESSAGE_CREATED, MESSAGE_EVENTS_SCOPE};
            ensure(
                subscription.event_type == MESSAGE_CREATED && subscription.schema_version == 1,
                "eventSubscriptions",
                "unsupported event type or schema",
            )?;
            ensure(
                subscriptions.insert((&subscription.event_type, &subscription.operation)),
                "eventSubscriptions",
                "duplicate subscription",
            )?;
            let operation = self
                .operation(&subscription.operation)
                .ok_or(ProtocolError::Denied("undeclared event operation"))?;
            ensure(
                operation.idempotent
                    && !self.admin_operations().contains(&subscription.operation)
                    && !self
                        .service_operation_ids()
                        .contains(&subscription.operation)
                    && !self.client_extensions.contributions.iter().any(|c| {
                        c.entity_lifecycle
                            .as_ref()
                            .is_some_and(|l| l.unbound == subscription.operation)
                    }),
                "eventSubscriptions.operation",
                "event callbacks must be idempotent and use a dedicated operation",
            )?;
            permission_refs(
                &subscription.permission_ids,
                &permissions,
                "eventSubscriptions.permissionIds",
            )?;
            ensure(
                !subscription.permission_ids.is_empty()
                    && subscription
                        .permission_ids
                        .iter()
                        .all(|id| operation.permission_ids.contains(id)),
                "eventSubscriptions.permissionIds",
                "event permissions must belong to the operation",
            )?;
            for scope in [
                Some(MESSAGE_EVENTS_SCOPE),
                subscription.include_body.then_some(MESSAGE_BODY_SCOPE),
            ]
            .into_iter()
            .flatten()
            {
                ensure(
                    self.permissions.iter().any(|permission| {
                        subscription.permission_ids.contains(&permission.id)
                            && permission.data_scopes.iter().any(|value| value == scope)
                    }),
                    "eventSubscriptions",
                    "event and body scopes require explicit permissions",
                )?;
            }
        }
        if let Some(configuration) = &self.configuration_schema {
            schema(configuration, "configurationSchema")?;
            crate::configuration::validate_client_visible_markers(configuration)?;
        }
        let mut contribution_ids = BTreeSet::new();
        ensure(
            self.client_extensions
                .contributions
                .iter()
                .filter(|c| c.kind == UiContributionKind::ScanHandler)
                .count()
                <= 1,
            "clientExtensions.contributions.scan",
            "at most one scan-handler per plugin",
        )?;
        for contribution in &self.client_extensions.contributions {
            identifier(&contribution.id, "clientExtensions.contributions.id")?;
            ensure(
                contribution_ids.insert(&contribution.id),
                "clientExtensions.contributions",
                "duplicate contribution",
            )?;
            ensure(
                contribution.schema_version == 1,
                "clientExtensions.schemaVersion",
                "must be positive",
            )?;
            contribution.schema.validate()?;
            contribution.validate_variants()?;
            ensure(
                contribution
                    .min_client
                    .keys()
                    .all(|platform| self.client_extensions.platforms.contains(platform)),
                "clientExtensions.contributions.minClient",
                "platforms must be declared",
            )?;
            ensure(
                contribution.icon.as_deref().is_none_or(is_ui_icon_name),
                "clientExtensions.contributions.icon",
                "expected kebab-case kit icon name of at most 32 bytes",
            )?;
            if let Some(preview) = &contribution.preview {
                ensure(
                    preview.is_object()
                        && serde_json::to_vec(preview)
                            .is_ok_and(|bytes| bytes.len() <= MAX_UI_PREVIEW_BYTES),
                    "clientExtensions.contributions.preview",
                    "expected an object of at most 8 KiB",
                )?;
            }
            ensure(
                contribution.id.starts_with(&format!("{}.", self.plugin_id)),
                "clientExtensions.id",
                "must belong to plugin",
            )?;
            let tabs = &contribution.tabs;
            let tab_pages: BTreeSet<&str> = tabs.iter().map(|tab| tab.page.as_str()).collect();
            ensure(
                tabs.is_empty()
                    || (contribution.kind == UiContributionKind::Page
                        && (crate::ui::MIN_UI_PAGE_TABS..=crate::ui::MAX_UI_PAGE_TABS)
                            .contains(&tabs.len())
                        && tab_pages.len() == tabs.len()
                        && tab_pages.contains(contribution.id.as_str())
                        && tabs.iter().all(|tab| {
                            crate::ui::valid_text(&tab.label)
                                && self.client_extensions.contributions.iter().any(|c| {
                                    c.id == tab.page
                                        && c.kind == UiContributionKind::Page
                                        && c.tabs == *tabs
                                })
                        })),
                "clientExtensions.contributions.tabs",
                "page only: 2..=4 sibling pages of this plugin, this one among them, each declaring the same tabs",
            )?;
            for (expanded, _) in contribution.expansions() {
                self.validate_presentation(&expanded)?;
            }
            permission_refs(
                &contribution.required_permissions,
                &permissions,
                "clientExtensions.requiredPermissions",
            )?;
        }
        ensure(
            self.client_extensions
                .platforms
                .iter()
                .collect::<BTreeSet<_>>()
                .len()
                == self.client_extensions.platforms.len(),
            "clientExtensions.platforms",
            "duplicate platform",
        )?;
        ensure(
            self.client_extensions
                .native_capabilities
                .iter()
                .collect::<BTreeSet<_>>()
                .len()
                == self.client_extensions.native_capabilities.len(),
            "clientExtensions.nativeCapabilities",
            "duplicate capability",
        )?;
        ensure(
            self.client_extensions.contributions.len() <= 64,
            "clientExtensions.contributions",
            "too many contributions",
        )?;
        self.validate_web_bundles()?;
        if let Some(admin) = &self.admin {
            admin.validate(self)?;
            for page in &admin.pages {
                for document in std::iter::once(&page.document)
                    .chain(page.detail.as_ref().map(|detail| &detail.document))
                {
                    ensure(
                        document.inputs.iter().all(|input| input.file.is_none()),
                        "admin.pages.inputs.file",
                        "file uploads require a client page main-document form",
                    )?;
                }
            }
        }
        self.validate_features()?;
        self.validate_assets()
    }
}
