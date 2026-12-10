//! Checks of a contribution's presentation and surface.
use super::*;

impl PluginManifest {
    /// One presentation of a contribution (the contribution itself, or one
    /// of its variants expanded): its documents, kind rules
    /// ([`Self::validate_contribution_surface`]), declared action targets and
    /// rows sources.
    pub(crate) fn validate_presentation(&self, contribution: &UiContribution) -> Result<()> {
        use crate::ui::UiActionTarget;
        contribution.schema.validate()?;
        self.validate_contribution_surface(contribution)?;
        let documents = std::iter::once(&contribution.schema)
            .chain(contribution.detail.as_ref().map(|detail| &detail.document));
        for document in documents {
            for action in &document.actions {
                let declared = match &action.target {
                    // A transient operation runs only through host reauthentication.
                    UiActionTarget::Operation { operation } => {
                        self.operation(operation).is_some_and(|op| !op.transient)
                    }
                    UiActionTarget::Page { page, plugin_id } => self.declares_page_target(
                        plugin_id.as_deref().unwrap_or(&self.plugin_id),
                        page,
                    ),
                    UiActionTarget::Flow {
                        plugin_id, flow, ..
                    } => self.declares_flow_target(plugin_id.as_deref(), flow),
                    UiActionTarget::Complete { .. } => {
                        contribution.kind == UiContributionKind::Page
                            && self.is_flow_entry(&contribution.id)
                    }
                    UiActionTarget::Native { capability, .. } => self
                        .client_extensions
                        .native_capabilities
                        .contains(capability),
                };
                ensure(
                    declared,
                    "clientExtensions.actions",
                    "target must be declared",
                )?;
            }
            for source in document.rows_sources() {
                ensure(
                    self.operation(source).is_some(),
                    "clientExtensions.blocks.rows.source",
                    "must be a declared operation",
                )?;
            }
            for block in document.all_blocks() {
                match block {
                    crate::ui::UiBlock::Image(image) => ensure(
                        image
                            .source
                            .asset
                            .as_ref()
                            .is_none_or(|asset| self.assets.iter().any(|a| &a.path == asset)),
                        "clientExtensions.blocks.image.source.asset",
                        "must be a declared asset",
                    )?,
                    crate::ui::UiBlock::Qr(qr) => ensure(
                        qr.refresh_operation.as_ref().is_none_or(|operation| {
                            self.operation(operation)
                                .is_some_and(|op| op.is_query())
                        }),
                        "clientExtensions.blocks.qr.refreshOperation",
                        "must be a declared query operation",
                    )?,
                    _ => {}
                }
            }
        }
        Ok(())
    }

    fn declares_page_target(&self, target: &str, page: &str) -> bool {
        match TargetRef::parse(target) {
            Some(TargetRef::Dependency(alias)) => self.declares_relative_target(alias, page),
            Some(TargetRef::Plugin(id)) if id != self.plugin_id => page
                .strip_prefix(id)
                .is_some_and(|rest| rest.starts_with('.')),
            Some(TargetRef::Plugin(_)) => self
                .client_extensions
                .contributions
                .iter()
                .any(|c| c.id == page && c.kind == UiContributionKind::Page),
            None => false,
        }
    }

    /// Contribution-kind rules for the v2 fields: entity binding, forwarding,
    /// viewer state and entity lifecycle on message-content, audience and
    /// availability on composer-action, detail on message-content, the single page action and
    /// summary of account-entry, the source of a page, rows on page documents
    /// (console pages live in the manifest's `admin` section).
    pub(super) fn validate_contribution_surface(
        &self,
        contribution: &UiContribution,
    ) -> Result<()> {
        use crate::ui::UiActionTarget;
        let kind = contribution.kind;
        ensure(
            (kind == UiContributionKind::ScanHandler) == contribution.scan.is_some(),
            "clientExtensions.contributions.scan",
            "scan-handler requires scan; other kinds may not declare scan",
        )?;
        if let Some(scan) = &contribution.scan {
            scan.validate()?;
            ensure(
                self.operation(&scan.resolve)
                    .is_some_and(|op| op.is_query()),
                "clientExtensions.contributions.scan.resolve",
                "must be a declared query operation",
            )?;
            ensure(
                scan.pages.iter().all(|page| {
                    self.client_extensions
                        .contributions
                        .iter()
                        .any(|c| c.id == *page && c.kind == UiContributionKind::Page)
                }),
                "clientExtensions.contributions.scan.pages",
                "must name page contributions of this plugin",
            )?;
            let document = &contribution.schema;
            ensure(
                document.fields.is_empty()
                    && document.blocks.is_empty()
                    && document.inputs.is_empty()
                    && document.actions.is_empty()
                    && document.presentation.is_none(),
                "clientExtensions.contributions.scan.schema",
                "scan-handler documents contain only provider title and translations",
            )?;
        }
        let message_content = kind == UiContributionKind::MessageContent;
        ensure(
            contribution
                .entity_path
                .as_deref()
                .is_none_or(|path| message_content && crate::ui::valid_path(path)),
            "clientExtensions.contributions.entityPath",
            "message-content only, expected payload path",
        )?;
        ensure(
            !contribution.forwardable || message_content,
            "clientExtensions.contributions.forwardable",
            "message-content only",
        )?;
        ensure(
            contribution
                .first_screen_rank
                .is_none_or(|rank| rank > 0 && kind == UiContributionKind::ComposerAction),
            "clientExtensions.contributions.firstScreenRank",
            "composer-action only, expected a positive rank",
        )?;
        if let Some(audience) = &contribution.audience {
            ensure(
                kind == UiContributionKind::ComposerAction,
                "clientExtensions.contributions.audience",
                "composer-action only",
            )?;
            audience.validate()?;
        }
        if let Some(action) = &contribution.client_action {
            ensure(
                kind == UiContributionKind::ComposerAction,
                "clientExtensions.contributions.clientAction",
                "composer-action only",
            )?;
            ensure(
                is_ui_client_action(action),
                "clientExtensions.contributions.clientAction",
                "lowerCamelCase, at most 32 characters",
            )?;
        }
        if let Some(availability) = &contribution.availability {
            ensure(
                kind == UiContributionKind::ComposerAction,
                "clientExtensions.contributions.availability",
                "composer-action only",
            )?;
            availability.validate()?;
            ensure(
                self.operation(&availability.operation)
                    .is_some_and(|op| op.is_query()),
                "clientExtensions.contributions.availability.operation",
                "must be a declared query operation",
            )?;
        }
        if let Some(detail) = &contribution.detail {
            ensure(
                message_content,
                "clientExtensions.contributions.detail",
                "message-content only",
            )?;
            detail.validate()?;
            ensure(
                self.operation(&detail.operation).is_some(),
                "clientExtensions.contributions.detail.operation",
                "must be a declared operation",
            )?;
        }
        if let Some(viewer) = &contribution.viewer_state {
            ensure(
                message_content,
                "clientExtensions.contributions.viewerState",
                "message-content only",
            )?;
            viewer.validate()?;
            ensure(
                self.operation(&viewer.operation)
                    .is_some_and(|op| op.is_query()),
                "clientExtensions.contributions.viewerState.operation",
                "must be a declared query operation",
            )?;
        }
        if let Some(lifecycle) = &contribution.entity_lifecycle {
            ensure(
                message_content && contribution.entity_path.is_some(),
                "clientExtensions.contributions.entityLifecycle",
                "message-content with entityPath only",
            )?;
            ensure(
                self.operation(&lifecycle.unbound).is_some(),
                "clientExtensions.contributions.entityLifecycle.unbound",
                "must be a declared operation",
            )?;
        }
        let account_entry = kind == UiContributionKind::AccountEntry;
        if account_entry {
            let document = &contribution.schema;
            ensure(
                document.fields.is_empty()
                    && document.blocks.is_empty()
                    && document.inputs.is_empty()
                    && contribution.detail.is_none()
                    && matches!(
                        document.actions.as_slice(),
                        [action] if matches!(action.target, UiActionTarget::Page { .. })
                            && action.form.is_empty()
                    ),
                "clientExtensions.contributions.schema",
                "account-entry document holds exactly one page action and nothing else",
            )?;
        }
        if let Some(summary) = &contribution.summary {
            ensure(
                account_entry,
                "clientExtensions.contributions.summary",
                "account-entry only",
            )?;
            summary.validate()?;
            ensure(
                self.operation(&summary.operation)
                    .is_some_and(|op| op.is_query()),
                "clientExtensions.contributions.summary.operation",
                "must be a declared query operation",
            )?;
        }
        let page = kind == UiContributionKind::Page;
        if let Some(source) = &contribution.source {
            ensure(page, "clientExtensions.contributions.source", "page only")?;
            source.validate()?;
            if source.refresh_ms.is_some() {
                ensure(
                    source.cursor_path.is_none()
                        && contribution.schema.filter_inputs().is_empty()
                        && contribution
                            .schema
                            .inputs
                            .iter()
                            .all(|input| input.kind != crate::ui::UiInputKind::Password),
                    "clientExtensions.contributions.source.refreshMs",
                    "automatic refresh cannot coexist with paging, filters or password inputs",
                )?;
            }
            ensure(
                source
                    .command_slot
                    .as_ref()
                    .is_none_or(|slot| slot.starts_with(&format!("{}.", self.plugin_id))),
                "clientExtensions.source.commandSlot",
                "journal slot must belong to plugin",
            )?;
            ensure(
                self.operation(&source.operation)
                    .is_some_and(|op| op.is_query()),
                "clientExtensions.contributions.source.operation",
                "must be a declared query operation",
            )?;
            ensure(
                contribution.schema.rows().is_none()
                    || contribution.schema.filter_inputs().iter().all(|input| {
                        input.id != crate::ui::DETAIL_CURSOR_INPUT
                            && !source.input.contains_key(&input.id)
                    }),
                "clientExtensions.inputs",
                "a page filter input may not repeat a source input name or `cursor`",
            )?;
        }
        let documents = std::iter::once(&contribution.schema)
            .chain(contribution.detail.as_ref().map(|detail| &detail.document));
        for (index, document) in documents.enumerate() {
            for input in &document.inputs {
                if let Some(file) = &input.file {
                    let owners: Vec<_> = document
                        .actions
                        .iter()
                        .filter(|action| action.form.contains(&input.id))
                        .collect();
                    ensure(
                        page && index == 0
                            && !owners.is_empty()
                            && owners.iter().all(|action| {
                                !document.blocks.iter().any(|block| {
                                    block.owned_actions().contains(&action.id.as_str())
                                })
                            })
                            && (document.rows().is_none()
                                || !document
                                    .filter_inputs()
                                    .iter()
                                    .any(|filter| filter.id == input.id)),
                        "clientExtensions.inputs.file",
                        "file uploads require root action forms of a page main document, not rows or filters",
                    )?;
                    for operation in [
                        &file.upload.prepare_operation,
                        &file.upload.complete_operation,
                    ] {
                        ensure(
                            operation.starts_with(&format!("{}.", self.plugin_id))
                                && self.user_operation_ids().contains(operation)
                                && self
                                    .operation(operation)
                                    .is_some_and(|op| op.is_command()),
                            "clientExtensions.inputs.file.upload",
                            "file uploads require command operations declared by the same plugin",
                        )?;
                    }
                }
            }
            for action in &document.actions {
                ensure(
                    (action.command.is_none() && action.continuation.is_none())
                        || (page && index == 0),
                    "clientExtensions.actions.command",
                    "durable commands and continuations require a page document",
                )?;
                ensure(
                    action.command.is_none()
                        || !document.inputs.iter().any(|i| {
                            action.form.contains(&i.id)
                                && i.kind == crate::ui::UiInputKind::Password
                        }),
                    "clientExtensions.actions.form",
                    "password inputs cannot enter durable commands",
                )?;
                if let UiActionTarget::Operation { operation } = &action.target
                    && let Some(sealed) =
                        self.operation(operation).and_then(|op| op.sealed.as_ref())
                {
                    ensure(
                        action.command.is_none()
                            && !action.form.contains(&sealed.field)
                            && !action.input.contains_key(&sealed.field)
                            && !document.all_blocks().any(|block| {
                                matches!(block, crate::ui::UiBlock::Choices(choices)
                                    if choices.action.as_deref() == Some(&action.id)
                                        && choices.input_name() == sealed.field)
                            }),
                        "clientExtensions.actions.form",
                        "sealed fields forbid form inputs, bindings and durable commands",
                    )?;
                }
                if let Some(command) = &action.command {
                    ensure(
                        command.slot.starts_with(&format!("{}.", self.plugin_id)),
                        "clientExtensions.actions.command.slot",
                        "journal slot must belong to plugin",
                    )?;
                    if command.mode == crate::ui::UiPageCommandMode::Observe {
                        ensure(
                            matches!(&action.target, UiActionTarget::Operation { operation }
                                if self.operation(operation).is_some_and(|op| op.is_query())),
                            "clientExtensions.actions.command",
                            "observe requires a declared query operation",
                        )?;
                    }
                }
                if let Some(t) = &action.continuation {
                    let t = match t {
                        crate::ui::UiActionContinuation::Page(page) => page,
                        crate::ui::UiActionContinuation::Flow(flow) => {
                            ensure(
                                self.declares_flow_target(flow.plugin_id.as_deref(), &flow.flow),
                                "clientExtensions.actions.continuation.flow",
                                "target flow must be declared",
                            )?;
                            &flow.next
                        }
                    };
                    let target = t.plugin_id.as_deref().unwrap_or(&self.plugin_id);
                    ensure(
                        self.declares_page_target(target, &t.page)
                            && (target != self.plugin_id
                                || t.page.starts_with(&format!("{target}."))),
                        "clientExtensions.actions.continuation",
                        "target page must be declared",
                    )?;
                    // Another plugin's page is checked by the host when it lands.
                    ensure(
                        t.run.as_deref().is_none_or(|run| {
                            target != self.plugin_id
                                || self.client_extensions.contributions.iter().any(|c| {
                                    c.id == t.page && c.schema.actions.iter().any(|a| a.id == run)
                                })
                        }),
                        "clientExtensions.actions.continuation.run",
                        "the action to run must be declared on the target page",
                    )?;
                }
            }
            let rows = document.rows_sources().count();
            ensure(
                rows == 0 || (page && index == 0 && rows == 1),
                "clientExtensions.blocks.rows",
                "one rows block, on a page document only",
            )?;
            ensure(
                document.is_client_surface(),
                "clientExtensions.inputs.reference",
                "input references are for admin pages only",
            )?;
            for block in &document.blocks {
                let crate::ui::UiBlock::ProtectedMedia(media) = block else {
                    continue;
                };
                // A user page reads the viewer's own material only: through
                // an owner-scoped query the plugin checks per call.
                let owner_read = document
                    .actions
                    .iter()
                    .find(|action| action.id == media.action)
                    .and_then(|action| match &action.target {
                        UiActionTarget::Operation { operation } => self.operation(operation),
                        _ => None,
                    })
                    .is_some_and(|op| op.is_query() && op.owner_scoped);
                ensure(
                    page && index == 0 && owner_read,
                    "clientExtensions.blocks.protected-media",
                    "a page's main document reads protected media through an owner-scoped query",
                )?;
            }
        }
        if page && let Some(rows) = contribution.schema.rows() {
            // A page's rows are its source's data and page with it.
            ensure(
                contribution
                    .source
                    .as_ref()
                    .is_some_and(|source| source.operation == rows.source)
                    && rows.cursor_path.is_none(),
                "clientExtensions.blocks.rows",
                "page rows read the page source and page with its cursorPath",
            )?;
        }
        Ok(())
    }
}
