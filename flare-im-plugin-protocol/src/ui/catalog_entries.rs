//! Resolving the catalog's entries for one client.
use super::*;

/// A summary that repeats one declared field label follows that field as the
/// card changes. Only labels from the document may replace the envelope text.
struct PreviewLabel<'a> {
    path: &'a str,
    key: &'a str,
    text: &'a str,
}

impl<'a> PreviewLabel<'a> {
    fn mapped(field: &'a UiField, data: &Value) -> Option<Self> {
        let raw = scalar_text(data.pointer(&field.path)?)?;
        let (key, label) = field.values.get_key_value(&raw)?;
        Some(Self {
            path: &field.path,
            key,
            text: label.label(),
        })
    }

    fn for_card(fields: &'a [UiField], message: &PluginMessage, data: &Value) -> Option<Self> {
        let summary = message.summary.trim();
        let bracketed = summary.strip_prefix('[').and_then(|s| s.strip_suffix(']'));
        let mut matches = fields.iter().filter_map(|field| {
            if field.values.is_empty() {
                return None;
            }
            let original = Self::mapped(field, &message.payload)?;
            (summary == original.text || bracketed == Some(original.text))
                .then_some((field, original))
        });
        let (field, original) = matches.next()?;
        if matches.next().is_some() {
            return None;
        }
        // A missing or unknown value must never expose raw state in the inbox.
        Some(Self::mapped(field, data).unwrap_or(original))
    }

    fn translated(&self, translation: Option<&UiTranslation>) -> String {
        translation
            .and_then(|t| t.values.get(self.path))
            .and_then(|values| values.get(self.key))
            .cloned()
            .unwrap_or_else(|| translate(translation, self.text))
    }
}

impl UiCatalog {
    /// Summary is inert text from message history. Never derive actions from it
    /// or from the historical payload, even when a newer plugin is installed.
    pub fn resolve_message(
        &self,
        app: &str,
        platform: ClientPlatform,
        message: &PluginMessage,
        now_ms: i64,
    ) -> ResolvedPluginView {
        self.resolve_with_context(
            message,
            UiRenderContext {
                app,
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
    /// The one-line conversation preview of a plugin message over its state
    /// layers, by language: one line per translation of its document and the
    /// declared one under `""`, for hosts to pick the reader's. A line is
    /// `[title] summary · status`: the document's title, the current label of a
    /// uniquely matched field or the translated summary, and the last visible status block
    /// whose value the block maps (a call's result, say), each left out when
    /// empty. Empty when the message does not resolve here; `context.locale`
    /// is not read.
    pub fn previews(
        &self,
        message: &PluginMessage,
        state: UiStateLayers<'_>,
        context: UiRenderContext<'_>,
    ) -> BTreeMap<String, String> {
        let Ok((plugin, contribution)) = self.contribution_for(message, &context) else {
            return BTreeMap::new();
        };
        let data = plugin.document_data(contribution, &message.payload, state);
        let label = PreviewLabel::for_card(&contribution.schema.fields, message, &data);
        let translations = &contribution.schema.translations;
        std::iter::once("")
            .chain(translations.keys().map(String::as_str))
            .map(|locale| {
                let view = contribution.resolve(&data, locale, context.viewer);
                let translation = translation_for(translations, locale);
                let summary = label.as_ref().map_or_else(
                    || translate(translation, message.summary.trim()),
                    |label| label.translated(translation),
                );
                let status = view.blocks.iter().rev().find_map(|block| match block {
                    ResolvedUiBlock::Status(status) if !status.unmapped => Some(status.text.trim()),
                    _ => None,
                });
                let title = view.title.trim();
                let head = [
                    (!title.is_empty()).then(|| format!("[{title}]")),
                    (!summary.trim().is_empty()).then(|| summary.trim().to_owned()),
                ];
                let mut line = head.into_iter().flatten().collect::<Vec<_>>().join(" ");
                if let Some(status) = status.filter(|status| !status.is_empty()) {
                    line = if line.is_empty() {
                        status.to_owned()
                    } else {
                        format!("{line} · {status}")
                    };
                }
                (locale.to_owned(), line)
            })
            .collect()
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
    /// - another application's message, or a plugin in neither `plugins` nor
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
        if self.app_id != context.app {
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
        app: &str,
        plugin_id: &str,
        contribution_id: &str,
        action_id: &str,
        platform: ClientPlatform,
        native_allowlist: &BTreeSet<NativeCapability>,
        user_gesture: bool,
        now_ms: i64,
    ) -> Result<UiActionTarget> {
        if app != self.app_id || now_ms >= self.valid_until_ms || !user_gesture {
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
        app: &str,
        plugin_id: &str,
        contribution_id: &str,
        platform: ClientPlatform,
        user_gesture: bool,
        now_ms: i64,
    ) -> Result<UiDetail> {
        if app != self.app_id || now_ms >= self.valid_until_ms || !user_gesture {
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
    /// - another application, or a plugin in neither `plugins` nor `unavailable`:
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
        if self.app_id != context.app {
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
