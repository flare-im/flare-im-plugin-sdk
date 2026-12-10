//! Checks of web bundles, features and assets.
use super::*;

impl PluginManifest {
    /// The web bundle declarations: at most
    /// [`crate::bundle::MAX_WEB_BUNDLES`], unique ids, each valid
    /// ([`crate::bundle::WebBundleDecl::validate_declared`]); every bundle a
    /// variant opens or requires is declared, and every declared bundle is
    /// opened by some variant.
    pub(crate) fn validate_web_bundles(&self) -> Result<()> {
        let bundles = &self.client_extensions.web_bundles;
        ensure(
            bundles.len() <= crate::bundle::MAX_WEB_BUNDLES,
            "clientExtensions.webBundles",
            "too many web bundles",
        )?;
        let mut ids = BTreeSet::new();
        for bundle in bundles {
            if let Err(error) = bundle.validate_declared() {
                return Err(ProtocolError::InvalidManifest {
                    field: "clientExtensions.webBundles".to_owned(),
                    reason: error.to_string(),
                });
            }
            ensure(
                bundle.validate_upload_routes(self),
                "clientExtensions.webBundles.uploads",
                "upload slots require local prepare and complete commands and an owner-scoped read query with the private file contract",
            )?;
            ensure(
                ids.insert(bundle.id.as_str()),
                "clientExtensions.webBundles.id",
                "duplicate web bundle",
            )?;
            ensure(
                bundle.flows.iter().all(|reference| {
                    self.declares_flow_target(reference.plugin_id.as_deref(), &reference.flow)
                }),
                "clientExtensions.webBundles.flows",
                "must reference a declared journey of this plugin or a declared dependency or alias",
            )?;
        }
        let mut opened = BTreeSet::new();
        for variant in self
            .client_extensions
            .contributions
            .iter()
            .flat_map(|contribution| &contribution.variants)
        {
            let referenced = variant
                .bundle
                .as_ref()
                .map(|bundle| bundle.id.as_str())
                .into_iter()
                .chain(variant.requires.bundle.as_ref().map(|b| b.id.as_str()));
            for id in referenced {
                ensure(
                    ids.contains(id),
                    "clientExtensions.contributions.variants.bundle",
                    "web bundle is not declared in clientExtensions.webBundles",
                )?;
                opened.insert(id);
            }
        }
        if let Some(admin) = &self.admin {
            for (page, bundle) in &admin.page_bundles {
                ensure(
                    admin.page(page).is_some()
                        && bundles
                            .iter()
                            .any(|decl| decl.id == *bundle && decl.flows.is_empty() && decl.uploads.is_empty())
                        && opened.insert(bundle),
                    "admin.pageBundles",
                    "a staff bundle belongs to one declared staff page and cannot request app journeys or open in an app variant",
                )?;
            }
        }
        ensure(
            opened.len() == ids.len(),
            "clientExtensions.webBundles",
            "a declared web bundle is opened by no app variant or staff page",
        )
    }

    /// What a publisher may declare as a feature: unique ids, bounded texts,
    /// at least one gate, gates that name what they may close, and `requires`
    /// that resolve. A plugin with user operations has at least one feature.
    pub(crate) fn validate_features(&self) -> Result<()> {
        ensure(
            self.features.len() <= MAX_PLUGIN_FEATURES,
            "features",
            "too many features",
        )?;
        let user_operations = self.user_operation_ids();
        ensure(
            user_operations.is_empty() || !self.features.is_empty(),
            "features",
            "a plugin with user operations declares at least one feature",
        )?;
        let mut ids = BTreeSet::new();
        for feature in &self.features {
            identifier(&feature.id, "features.id")?;
            ensure(feature.id.len() <= 64, "features.id", "too long")?;
            ensure(
                ids.insert(feature.id.as_str()),
                "features",
                "duplicate feature",
            )?;
        }
        for feature in &self.features {
            ensure(!feature.label.is_empty(), "features.label", "required")?;
            localized(&feature.label, MAX_FEATURE_LABEL_BYTES, "features.label")?;
            localized(
                &feature.description,
                MAX_FEATURE_DESCRIPTION_BYTES,
                "features.description",
            )?;
            let gates = &feature.gates;
            ensure(
                !gates.is_empty(),
                "features.gates",
                "a feature gates at least one thing",
            )?;
            unique_identifiers(&gates.operations, "features.gates.operations")?;
            ensure(
                gates.operations.iter().all(|operation| {
                    user_operations.contains(operation)
                        || self
                            .event_subscriptions
                            .iter()
                            .any(|s| &s.operation == operation)
                }),
                "features.gates.operations",
                "must be declared user or event operations",
            )?;
            unique_identifiers(
                &gates.service_operations,
                "features.gates.serviceOperations",
            )?;
            ensure(
                gates.service_operations.iter().all(|operation| {
                    self.service_operations.iter().any(|service| {
                        &service.operation == operation
                            && service.mode == crate::service::ServiceMode::User
                    })
                }),
                "features.gates.serviceOperations",
                "must be service operations declared with mode user",
            )?;
            unique_identifiers(&gates.contributions, "features.gates.contributions")?;
            ensure(
                gates
                    .contributions
                    .iter()
                    .all(|contribution| self.contribution(contribution).is_some()),
                "features.gates.contributions",
                "must be declared contributions",
            )?;
            ensure(
                gates
                    .configuration
                    .as_deref()
                    .is_none_or(|key| self.is_client_visible_boolean(key)),
                "features.gates.configuration",
                "must be a boolean client-visible configurationSchema property",
            )?;
            let mut requirements = BTreeSet::new();
            ensure(
                feature.requires.iter().all(|reference| {
                    requirements.insert(reference) && self.resolves_feature(reference, &ids)
                }),
                "features.requires",
                "must be a unique feature of this plugin, a declared dependency or a declared alias",
            )?;
        }
        Ok(())
    }

    /// A `requires` reference: an existing feature of this plugin, or a
    /// feature of a declared dependency. A dependency's features are checked
    /// when it is resolved, not here.
    fn resolves_feature(&self, reference: &str, own: &BTreeSet<&str>) -> bool {
        if let Some((target, feature)) = reference.split_once('.')
            && let Some(TargetRef::Dependency(alias)) = TargetRef::parse(target)
        {
            return reference.len() <= 192
                && is_identifier(feature)
                && self.dependency_choice(alias).is_some();
        }
        if !is_identifier(reference) {
            return false;
        }
        let of = |plugin_id: &str| {
            reference
                .strip_prefix(plugin_id)
                .and_then(|id| id.strip_prefix('.'))
                .filter(|id| !id.is_empty())
        };
        of(&self.plugin_id).is_some_and(|id| own.contains(id))
            || self
                .dependencies
                .iter()
                .any(|dependency| of(&dependency.plugin_id).is_some())
    }

    fn is_client_visible_boolean(&self, key: &str) -> bool {
        self.configuration_schema.as_ref().is_some_and(|schema| {
            crate::configuration::client_visible_keys(schema).contains(key)
                && schema
                    .get("properties")
                    .and_then(|properties| properties.get(key))
                    .and_then(|property| property.get("type"))
                    .and_then(Value::as_str)
                    == Some("boolean")
        })
    }

    pub(crate) fn validate_assets(&self) -> Result<()> {
        ensure(
            self.assets.len() <= MAX_PLUGIN_ASSETS,
            "assets",
            "too many assets",
        )?;
        let mut paths = BTreeSet::new();
        let mut total = 0u64;
        for asset in &self.assets {
            ensure(
                is_asset_path(&asset.path),
                "assets.path",
                "expected a relative path below assets/",
            )?;
            ensure(paths.insert(&asset.path), "assets", "duplicate asset")?;
            ensure(
                is_sha256_digest(&asset.digest),
                "assets.digest",
                "expected sha256 digest",
            )?;
            ensure(asset.size > 0, "assets.size", "must be positive")?;
            total = total.saturating_add(asset.size);
            ensure(
                total <= crate::package::MAX_PACKAGE_BYTES,
                "assets.size",
                "assets exceed the package limit",
            )?;
        }
        Ok(())
    }
}
