//! Resolving the catalog's entries for one client.
use super::*;

impl UiCatalog {
    /// Summary is inert text from message history. Never derive actions from it
    /// or from the historical payload, even when a newer plugin is installed.
    pub fn resolve_message(
        &self,
        tenant: &str,
        platform: ClientPlatform,
        message: &PluginMessage,
        now_ms: i64,
    ) -> ResolvedPluginView {
        self.resolve_with_context(
            message,
            UiRenderContext {
                tenant,
                platform,
                kind: UiContributionKind::MessageContent,
                locale: "",
                viewer: "",
                now_ms,
            },
        )
    }
    /// [`Self::resolve_with_state`] without state layers: the payload as sent.
    pub fn resolve_with_context(
        &self,
        message: &PluginMessage,
        context: UiRenderContext<'_>,
    ) -> ResolvedPluginView {
        self.resolve_with_state(message, UiStateLayers::default(), context)
    }
    /// The view of a plugin message over its state layers
    /// (`payload ← shared ← local`); a composer-action form resolves against
    /// the plugin's [`composer_data`] instead ([`ClientPlugin::document_data`]).
    /// Anything that cannot be rendered resolves to the inert summary with
    /// `available: false` and its [`UiUnavailableReason`] (see
    /// [`Self::unavailable_reason`]).
    pub fn resolve_with_state(
        &self,
        message: &PluginMessage,
        state: UiStateLayers<'_>,
        context: UiRenderContext<'_>,
    ) -> ResolvedPluginView {
        match self.contribution_for(message, &context) {
            Ok((plugin, contribution)) => contribution.resolve(
                &plugin.document_data(contribution, &message.payload, state),
                context.locale,
                context.viewer,
            ),
            Err(reason) => self.unavailable_view(message, reason),
        }
    }
    /// The inert view of `message` for `reason`, with the `minBuild` of its
    /// upgrade placeholder for `upgrade_required`.
    fn unavailable_view(
        &self,
        message: &PluginMessage,
        reason: UiUnavailableReason,
    ) -> ResolvedPluginView {
        if reason != UiUnavailableReason::UpgradeRequired {
            return ResolvedPluginView::unavailable(message, reason);
        }
        let min_build = self
            .plugins
            .iter()
            .find(|p| p.plugin_id == message.plugin_id)
            .and_then(|p| {
                p.extensions
                    .contributions
                    .iter()
                    .find(|c| c.id == message.contribution_id)
            })
            .and_then(|c| c.upgrade.as_ref())
            .and_then(|u| u.min_build);
        ResolvedPluginView::upgrade_required(message, min_build)
    }
    /// The detail view of a message, resolved against the result `data` of the
    /// detail operation ([`Self::detail`]).
    pub fn resolve_detail(
        &self,
        message: &PluginMessage,
        data: &Value,
        context: UiRenderContext<'_>,
    ) -> ResolvedPluginView {
        match self.contribution_for(message, &context) {
            Ok((_, c)) => c
                .resolve_detail(data, context.locale, context.viewer)
                .unwrap_or_else(|| {
                    ResolvedPluginView::unavailable(
                        message,
                        UiUnavailableReason::IncompatibleVersion,
                    )
                }),
            Err(reason) => self.unavailable_view(message, reason),
        }
    }
    /// Why `message` cannot be rendered in `context`, or `None` when it can:
    /// - another tenant's message, or a plugin in neither `plugins` nor
    ///   `unavailable`: `not_installed`;
    /// - a plugin in `unavailable`: its reason;
    /// - an expired catalog: `catalog_unreachable` (the host reads a fresh one);
    /// - a plugin that does not list the platform: `unsupported_platform`;
    /// - an upgrade placeholder ([`UiContribution::upgrade`]):
    ///   `upgrade_required`; an unsupported one ([`UiUpgrade::unsupported`]):
    ///   `unsupported_platform`;
    /// - an invalid envelope, an unknown contribution, schema version or kind,
    ///   or an invalid document: `incompatible_version`.
    pub fn unavailable_reason(
        &self,
        message: &PluginMessage,
        context: &UiRenderContext<'_>,
    ) -> Option<UiUnavailableReason> {
        self.contribution_for(message, context).err()
    }
    fn contribution_for(
        &self,
        message: &PluginMessage,
        context: &UiRenderContext<'_>,
    ) -> std::result::Result<(&ClientPlugin, &UiContribution), UiUnavailableReason> {
        if self.tenant_id != context.tenant {
            return Err(UiUnavailableReason::NotInstalled);
        }
        if self.valid_until_ms <= context.now_ms {
            return Err(UiUnavailableReason::CatalogUnreachable);
        }
        if message.validate().is_err() {
            return Err(UiUnavailableReason::IncompatibleVersion);
        }
        let Some(plugin) = self
            .plugins
            .iter()
            .find(|p| p.plugin_id == message.plugin_id)
        else {
            return Err(self
                .unavailable
                .iter()
                .find(|p| p.plugin_id == message.plugin_id)
                .map_or(UiUnavailableReason::NotInstalled, |p| p.reason));
        };
        if !plugin.extensions.platforms.contains(&context.platform) {
            return Err(UiUnavailableReason::UnsupportedPlatform);
        }
        plugin
            .extensions
            .contributions
            .iter()
            .find(|c| {
                c.id == message.contribution_id
                    && c.schema_version == message.schema_version
                    && c.kind == context.kind
            })
            .map_or(Ok(None), |c| match &c.upgrade {
                // An upgrade placeholder, or an unsupported one.
                Some(upgrade) => Err(upgrade.reason()),
                None => Ok(Some(c)),
            })?
            .filter(|contribution| {
                contribution.schema.validate().is_ok()
                    && contribution
                        .detail
                        .as_ref()
                        .is_none_or(|detail| detail.validate().is_ok())
            })
            .map(|contribution| (plugin, contribution))
            .ok_or(UiUnavailableReason::IncompatibleVersion)
    }
    /// This validates declaration and host consent, not server-side authorization.
    /// Invoke again through Core; it checks current grants, flags and actor policy.
    #[allow(clippy::too_many_arguments)]
    pub fn action(
        &self,
        tenant: &str,
        plugin_id: &str,
        contribution_id: &str,
        action_id: &str,
        platform: ClientPlatform,
        native_allowlist: &BTreeSet<NativeCapability>,
        user_gesture: bool,
        now_ms: i64,
    ) -> Result<UiActionTarget> {
        if tenant != self.tenant_id || now_ms >= self.valid_until_ms || !user_gesture {
            return Err(ProtocolError::Denied("UI action unavailable"));
        }
        let p = self
            .plugins
            .iter()
            .find(|p| p.plugin_id == plugin_id && p.extensions.platforms.contains(&platform))
            .ok_or(ProtocolError::Denied("UI plugin unavailable"))?;
        let c = p
            .extensions
            .contributions
            .iter()
            .find(|c| c.id == contribution_id && c.schema_version == 1)
            .ok_or(ProtocolError::Denied("UI contribution unavailable"))?;
        c.schema.validate()?;
        let a = c
            .schema
            .actions
            .iter()
            .find(|a| a.id == action_id)
            .ok_or(ProtocolError::Denied("UI action unavailable"))?;
        match &a.target {
            UiActionTarget::Operation { operation } if !p.operations.contains(operation) => {
                return Err(ProtocolError::Denied("UI operation unavailable"));
            }
            UiActionTarget::Page { page, plugin_id }
                if !self
                    .plugins
                    .iter()
                    .filter(|candidate| {
                        candidate.plugin_id == plugin_id.as_deref().unwrap_or(&p.plugin_id)
                            && candidate.extensions.platforms.contains(&platform)
                    })
                    .any(|target| {
                        target
                            .extensions
                            .contributions
                            .iter()
                            .any(|c| &c.id == page && c.kind == UiContributionKind::Page)
                    }) =>
            {
                return Err(ProtocolError::Denied("UI page unavailable"));
            }
            UiActionTarget::Native { capability, .. }
                if !native_allowlist.contains(capability)
                    || !p.extensions.native_capabilities.contains(capability) =>
            {
                return Err(ProtocolError::Denied("native capability unavailable"));
            }
            _ => {}
        }
        Ok(a.target.clone())
    }
    /// The detail of a contribution, when its operation is in the catalog. Like
    /// [`Self::action`] this checks declaration and gesture only; Core
    /// authorizes the invocation. Hosts offer it only while the resolved view
    /// has `detail: true` (see [`UiDetail::hidden_when`]).
    pub fn detail(
        &self,
        tenant: &str,
        plugin_id: &str,
        contribution_id: &str,
        platform: ClientPlatform,
        user_gesture: bool,
        now_ms: i64,
    ) -> Result<UiDetail> {
        if tenant != self.tenant_id || now_ms >= self.valid_until_ms || !user_gesture {
            return Err(ProtocolError::Denied("UI detail unavailable"));
        }
        let p = self
            .plugins
            .iter()
            .find(|p| p.plugin_id == plugin_id && p.extensions.platforms.contains(&platform))
            .ok_or(ProtocolError::Denied("UI plugin unavailable"))?;
        let detail = p
            .extensions
            .contributions
            .iter()
            .find(|c| c.id == contribution_id && c.schema_version == 1)
            .and_then(|c| c.detail.as_ref())
            .ok_or(ProtocolError::Denied("UI detail unavailable"))?;
        detail.validate()?;
        if !p.operations.contains(&detail.operation) {
            return Err(ProtocolError::Denied("UI operation unavailable"));
        }
        Ok(detail.clone())
    }
    /// The `page` contribution `page` of `plugin_id` with its plugin, or why
    /// it cannot be shown in `context` (its `kind` is ignored):
    /// - another tenant, or a plugin in neither `plugins` nor `unavailable`:
    ///   `not_installed`; a plugin in `unavailable`: its reason;
    /// - an expired catalog: `catalog_unreachable`;
    /// - a plugin that does not list the platform: `unsupported_platform`;
    /// - an upgrade placeholder ([`UiContribution::upgrade`]):
    ///   `upgrade_required` (show [`ResolvedPluginView::upgrade_required_entry`]);
    ///   an unsupported one ([`UiUpgrade::unsupported`]): `unsupported_platform`;
    /// - no such page, another schema version or an invalid document or
    ///   source: `incompatible_version`;
    /// - a source operation the catalog does not offer the viewer:
    ///   `no_permission`.
    ///
    /// Like [`Self::detail`] this checks declaration only; Core authorizes
    /// the source call.
    pub fn page(
        &self,
        plugin_id: &str,
        page: &str,
        context: &UiRenderContext<'_>,
    ) -> std::result::Result<(&ClientPlugin, &UiContribution), UiUnavailableReason> {
        if self.tenant_id != context.tenant {
            return Err(UiUnavailableReason::NotInstalled);
        }
        if self.valid_until_ms <= context.now_ms {
            return Err(UiUnavailableReason::CatalogUnreachable);
        }
        let Some(plugin) = self.plugins.iter().find(|p| p.plugin_id == plugin_id) else {
            return Err(self
                .unavailable
                .iter()
                .find(|p| p.plugin_id == plugin_id)
                .map_or(UiUnavailableReason::NotInstalled, |p| p.reason));
        };
        if !plugin.extensions.platforms.contains(&context.platform) {
            return Err(UiUnavailableReason::UnsupportedPlatform);
        }
        let contribution = plugin
            .extensions
            .contributions
            .iter()
            .find(|c| c.id == page && c.kind == UiContributionKind::Page && c.schema_version == 1)
            .map_or(Ok(None), |c| match &c.upgrade {
                // An upgrade placeholder, or an unsupported one.
                Some(upgrade) => Err(upgrade.reason()),
                None => Ok(Some(c)),
            })?
            .filter(|c| {
                c.schema.validate().is_ok()
                    && c.source.as_ref().is_none_or(|s| s.validate().is_ok())
            })
            .ok_or(UiUnavailableReason::IncompatibleVersion)?;
        if contribution
            .source
            .as_ref()
            .is_some_and(|source| !plugin.operations.contains(&source.operation))
        {
            return Err(UiUnavailableReason::NoPermission);
        }
        Ok((plugin, contribution))
    }
}
