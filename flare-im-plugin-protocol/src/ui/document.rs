//! UiDocument validation, translation and block retention.
use super::*;

fn validate_action_target(target: &UiActionTarget) -> Result<()> {
    let bounded = |value: &Option<Value>| {
        value.as_ref().is_none_or(|value| {
            serde_json::to_vec(value).is_ok_and(|bytes| bytes.len() <= MAX_UI_ACTION_INPUT_BYTES)
        })
    };
    match target {
        UiActionTarget::Page { page, plugin_id }
            if !valid_page_reference(plugin_id.as_deref(), page) =>
        {
            Err(ProtocolError::Denied("invalid UI page target"))
        }
        UiActionTarget::Flow {
            plugin_id,
            flow,
            input,
        } if !crate::manifest::valid_flow_reference(plugin_id.as_deref(), flow)
            || !bounded(input) =>
        {
            Err(ProtocolError::Denied("invalid UI flow target"))
        }
        UiActionTarget::Complete { output } if !bounded(output) => {
            Err(ProtocolError::Denied("invalid UI flow output"))
        }
        _ => Ok(()),
    }
}

impl UiDocument {
    /// The title in `locale`, with the same language fallback as resolved views
    /// (exact tag, then same language); the declared title otherwise.
    pub fn localized_title(&self, locale: &str) -> &str {
        translation_for(&self.translations, locale).map_or(&self.title, |t| &t.title)
    }
    /// The words this document gives a refusal of `code` ([`Self::errors`]),
    /// in `locale` through the translation's `texts` (same language fallback
    /// as resolved views), else as declared; `None` when it gives none.
    pub fn refusal_text(&self, code: &str, locale: &str) -> Option<String> {
        let text = self.errors.get(code)?;
        Some(translate(translation_for(&self.translations, locale), text))
    }
    /// Validate as a client surface ([`UiDocumentLimits::CLIENT`]).
    pub fn validate(&self) -> Result<()> {
        self.validate_within(UiDocumentLimits::CLIENT)
    }
    /// Validate within the bounds of the surface that draws it:
    /// [`UiDocumentLimits::ADMIN`] for an admin page.
    pub fn validate_within(&self, limits: UiDocumentLimits) -> Result<()> {
        if !valid_text(&self.title)
            || self.fields.len() > MAX_UI_FIELDS
            || self.actions.len() > MAX_UI_ACTIONS
            || self.all_blocks().count() > MAX_UI_BLOCKS
            || self.inputs.len() > MAX_UI_INPUTS
        {
            return Err(ProtocolError::Denied("invalid UI document bounds"));
        }
        if let Some(p) = &self.presentation
            && (p.renderer.is_empty()
                || p.renderer.len() > 96
                || !p
                    .renderer
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
                || !valid_bindings(&p.bindings)
                || p.actions.len() > 16
                || p.labels.len() > 32
                || p.labels.iter().any(|(name, text)| {
                    !valid_name(name) || !valid_text(text) || p.bindings.contains_key(name)
                })
                || p.actions.iter().any(|(name, id)| {
                    !valid_name(name) || !self.actions.iter().any(|a| a.id == *id)
                }))
        {
            return Err(ProtocolError::Denied("invalid UI presentation"));
        }
        if self.translations.len() > 32
            || self.translations.iter().any(|(locale, t)| {
                locale.is_empty()
                    || locale.len() > 32
                    || !locale
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-')
                    || !valid_text(&t.title)
                    || t.fields.len() != self.fields.len()
                    || t.fields.iter().any(|label| !valid_text(label))
                    || t.actions.len() > self.actions.len()
                    || t.actions.iter().any(|(id, label)| {
                        !valid_text(label) || !self.actions.iter().any(|a| &a.id == id)
                    })
                    || t.values.len() > self.fields.len()
                    || t.values.iter().any(|(path, labels)| {
                        !self
                            .fields
                            .iter()
                            .any(|f| &f.path == path && !f.values.is_empty())
                            || labels.len() > 32
                            || labels.iter().any(|(value, label)| {
                                value.is_empty() || value.len() > 64 || !valid_text(label)
                            })
                    })
                    || t.texts.len() > MAX_UI_TRANSLATED_TEXTS
                    || t.texts
                        .iter()
                        .any(|(source, text)| !valid_long_text(source) || !valid_long_text(text))
            })
        {
            return Err(ProtocolError::Denied("invalid UI translation"));
        }
        if self.errors.len() > MAX_UI_ERROR_TEXTS
            || self
                .errors
                .iter()
                .any(|(code, text)| !is_refusal_code(code) || !valid_text(text))
        {
            return Err(ProtocolError::Denied("invalid UI error texts"));
        }
        if !self.fields.iter().all(valid_field) {
            return Err(ProtocolError::Denied("invalid UI field"));
        }
        let mut input_ids = BTreeSet::new();
        for input in &self.inputs {
            input.validate()?;
            if !input_ids.insert(input.id.as_str()) {
                return Err(ProtocolError::Denied("invalid UI input"));
            }
        }
        validate_input_conditions(&self.inputs.iter().collect::<Vec<_>>())?;
        validate_input_conditions(&self.filter_inputs())?;
        let known_input = |id: &String| self.inputs.iter().any(|input| &input.id == id);
        if self.inputs.iter().any(|input| {
            input
                .reference
                .as_ref()
                .is_some_and(|r| !r.parents.values().all(known_input))
        }) {
            return Err(ProtocolError::Denied("invalid UI input"));
        }
        let mut ids = BTreeSet::new();
        for action in &self.actions {
            validate_action_target(&action.target)?;
            if !valid_bindings(&action.input) || !action.values.is_empty() {
                return Err(ProtocolError::Denied("invalid UI action bindings"));
            }
            if action.hidden_when.len() > 4
                || !action.hidden_when.iter().all(UiCondition::is_valid)
                || action.disabled_when.len() > 4
                || !action.disabled_when.iter().all(UiCondition::is_valid)
                || action.disabled_when.is_empty() != action.disabled_reason.is_none()
                || action
                    .disabled_reason
                    .as_deref()
                    .is_some_and(|r| !valid_text(r))
            {
                return Err(ProtocolError::Denied("invalid UI action condition"));
            }
            let mut form = BTreeSet::new();
            if action.form.len() > MAX_UI_INPUTS
                || action.form.iter().any(|id| {
                    !input_ids.contains(id.as_str())
                        || !form.insert(id)
                        || action.input.contains_key(id)
                })
                || (!action.form.is_empty()
                    && !matches!(
                        action.target,
                        UiActionTarget::Operation { .. }
                            | UiActionTarget::Native {
                                capability: NativeCapability::Reauthenticate,
                                ..
                            }
                    ))
            {
                return Err(ProtocolError::Denied("invalid UI action form"));
            }
            validate_input_conditions(&self.form_inputs(action))?;
            if !valid_text(&action.label)
                || action.command.as_ref().is_some_and(|c| {
                    c.slot.is_empty()
                        || c.slot.len() > 128
                        || !c
                            .slot
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"_.:-".contains(&b))
                        || c.terminal_error_codes.len() > 32
                        || c.terminal_error_codes.iter().any(|code| {
                            code.is_empty()
                                || code.len() > 128
                                || (!is_namespaced_error_code(code)
                                    && !code.bytes().all(|b| {
                                        b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_'
                                    }))
                        })
                        || (c.mode == UiPageCommandMode::Observe
                            && (!action.form.is_empty()
                                || action.confirm.is_some()
                                || !c.terminal_error_codes.is_empty()))
                        || !matches!(action.target, UiActionTarget::Operation { .. })
                })
                || action.continuation.as_ref().is_some_and(|t| match t {
                    UiActionContinuation::Page(next) => {
                        next.validate().is_err()
                            || !matches!(
                                action.target,
                                UiActionTarget::Operation { .. } | UiActionTarget::Flow { .. }
                            )
                    }
                    UiActionContinuation::Flow(next) => {
                        next.validate().is_err()
                            || !matches!(action.target, UiActionTarget::Operation { .. })
                    }
                })
                || action.confirm.as_deref().is_some_and(|c| !valid_text(c))
                || action
                    .icon
                    .as_deref()
                    .is_some_and(|icon| !crate::manifest::is_ui_icon_name(icon))
                || !self.valid_native_target(&action.target)
                || action.id.is_empty()
                || action.id.len() > 64
                || !action
                    .id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
                || !ids.insert(&action.id)
            {
                return Err(ProtocolError::Denied("invalid UI action"));
            }
        }
        let mut owned = BTreeSet::new();
        for block in &self.blocks {
            block.validate(&self.actions, &self.inputs, limits)?;
            if !block.owned_actions().into_iter().all(|id| owned.insert(id)) {
                return Err(ProtocolError::Denied("invalid UI block"));
            }
        }
        let (mut images, mut heroes, mut banners, mut results) = (0, 0, 0, 0);
        for block in self.all_blocks() {
            match block {
                UiBlock::Image(_) => images += 1,
                UiBlock::Hero(_) => heroes += 1,
                UiBlock::Banner(_) => banners += 1,
                UiBlock::Result(_) => results += 1,
                _ => {}
            }
        }
        if images > MAX_UI_IMAGES
            || heroes > MAX_UI_HEROES
            || banners > MAX_UI_BANNERS
            || results > MAX_UI_RESULTS
        {
            return Err(ProtocolError::Denied("invalid UI block count"));
        }
        if self
            .actions
            .iter()
            .any(|a| a.placement == UiActionPlacement::Menu && owned.contains(a.id.as_str()))
        {
            return Err(ProtocolError::Denied("invalid UI action placement"));
        }
        Ok(())
    }
    /// Every block, those of sections included, in document order (a
    /// section before the blocks it holds).
    pub fn all_blocks(&self) -> impl Iterator<Item = &UiBlock> {
        self.blocks.iter().flat_map(UiBlock::with_children)
    }
    /// A native target fits its capability ([`NativeCapability::accepts`])
    /// and its `into` names an input of this document of a kind the
    /// capability writes, of the same side for `documentCapture` and the
    /// same precision for `locationOnce`. Any other target passes.
    fn valid_native_target(&self, target: &UiActionTarget) -> bool {
        let UiActionTarget::Native {
            capability,
            params,
            into,
        } = target
        else {
            return true;
        };
        capability.accepts(params.as_ref(), into.as_deref())
            && into.as_deref().is_none_or(|id| {
                self.inputs.iter().any(|input| {
                    input.id == id
                        && capability.into_kinds().contains(&input.kind)
                        && match params {
                            Some(NativeParams::DocumentCapture(p)) => input.side == Some(p.side),
                            Some(NativeParams::LocationOnce(p)) => {
                                input.precision == Some(p.precision)
                            }
                            _ => true,
                        }
                })
            })
    }
    /// The document holds no input reference, which only a console can
    /// serve. (Protected media is checked with the contribution: a page may
    /// hold it over an owner-scoped read.)
    pub(crate) fn is_client_surface(&self) -> bool {
        self.inputs.iter().all(|input| input.reference.is_none())
    }
    /// Inputs that read a [`UiReference`], in order.
    pub fn references(&self) -> impl Iterator<Item = (&str, &UiReference)> {
        self.inputs
            .iter()
            .filter_map(|input| Some((input.id.as_str(), input.reference.as_ref()?)))
    }
    /// The rows block, if any (page and admin page documents hold at most one).
    pub fn rows(&self) -> Option<&UiRowsBlock> {
        self.blocks.iter().find_map(|block| match block {
            UiBlock::Rows(rows) => Some(rows),
            _ => None,
        })
    }
    pub(crate) fn rows_sources(&self) -> impl Iterator<Item = &str> {
        self.blocks.iter().filter_map(|block| match block {
            UiBlock::Rows(rows) => Some(rows.source.as_str()),
            _ => None,
        })
    }
    /// The choices block that owns `action_id`, for its selection input
    /// (inside a section too).
    pub fn choices_for(&self, action_id: &str) -> Option<&UiChoicesBlock> {
        self.all_blocks().find_map(|block| match block {
            UiBlock::Choices(choices) if choices.action.as_deref() == Some(action_id) => {
                Some(choices)
            }
            _ => None,
        })
    }
    pub(crate) fn owned_actions(&self) -> BTreeSet<&str> {
        self.blocks
            .iter()
            .flat_map(UiBlock::owned_actions)
            .collect()
    }
    /// The inputs of `action`'s form, in form order.
    pub fn form_inputs(&self, action: &UiAction) -> Vec<&UiInput> {
        action
            .form
            .iter()
            .filter_map(|id| self.inputs.iter().find(|input| &input.id == id))
            .collect()
    }
    /// Validate the form values submitted for `action` (see [`validate_form_values`]).
    pub fn validate_form(
        &self,
        action: &UiAction,
        values: &Value,
    ) -> std::result::Result<Map<String, Value>, Vec<UiFormError>> {
        validate_form_values(&self.form_inputs(action), values)
    }
    /// [`Self::validate_form`] against the inputs as resolved over `data`, the
    /// data the document is shown with: `maxPath` and `defaultPath` read
    /// there, as in the form the host rendered. A composer-action form passes
    /// [`composer_data`].
    pub fn validate_form_over(
        &self,
        action: &UiAction,
        data: &Value,
        values: &Value,
    ) -> std::result::Result<Map<String, Value>, Vec<UiFormError>> {
        let inputs: Vec<UiInput> = self
            .form_inputs(action)
            .into_iter()
            .map(|input| input.resolve(data, None))
            .collect();
        validate_form_values(&inputs.iter().collect::<Vec<_>>(), values)
    }
    /// The filter inputs of the rows block (admin page or page), in document
    /// order: those it lists in `filters`, or every input when it declares no
    /// `filters`.
    pub fn filter_inputs(&self) -> Vec<&UiInput> {
        match self.rows().and_then(|rows| rows.filters.as_ref()) {
            Some(filters) => self
                .inputs
                .iter()
                .filter(|input| filters.contains(&input.id))
                .collect(),
            None => self.inputs.iter().collect(),
        }
    }
    /// Validate rows filter values: the [`Self::filter_inputs`] only. A
    /// value for any other input (a row action's form) is `unknown` here.
    pub fn validate_inputs(
        &self,
        values: &Value,
    ) -> std::result::Result<Map<String, Value>, Vec<UiFormError>> {
        validate_form_values(&self.filter_inputs(), values)
    }
    /// Keep named actions and prune all references to removed actions.
    pub fn retain_actions(&mut self, keep: &mut dyn FnMut(&str) -> bool) {
        self.actions.retain(|action| keep(&action.id));
        self.retain_target_references(&mut |_| true);
    }

    /// Drop rejected targets and prune all references to the removed actions.
    pub fn retain_targets(&mut self, keep: &mut dyn FnMut(&UiActionTarget) -> bool) {
        self.retain_targets_with_pages(keep, &mut |_, _| true);
    }

    pub(crate) fn retain_targets_with_pages(
        &mut self,
        keep: &mut dyn FnMut(&UiActionTarget) -> bool,
        map_page: &mut impl FnMut(&mut Option<String>, &mut String) -> bool,
    ) {
        self.actions.retain_mut(|action| {
            if let UiActionTarget::Page { page, plugin_id } = &mut action.target
                && !map_page(plugin_id, page)
            {
                return false;
            }
            keep(&action.target)
                && action.continuation.as_mut().is_none_or(|next| {
                    let page = match next {
                        UiActionContinuation::Page(page) => page,
                        UiActionContinuation::Flow(flow) => {
                            if !keep(&UiActionTarget::Flow {
                                plugin_id: flow.plugin_id.clone(),
                                flow: flow.flow.clone(),
                                input: None,
                            }) {
                                return false;
                            }
                            &mut flow.next
                        }
                    };
                    map_page(&mut page.plugin_id, &mut page.page)
                })
        });
        self.retain_target_references(keep);
    }

    fn retain_target_references(&mut self, keep: &mut dyn FnMut(&UiActionTarget) -> bool) {
        let ids: BTreeSet<String> = self.actions.iter().map(|a| a.id.clone()).collect();
        if let Some(p) = &mut self.presentation {
            p.actions.retain(|_, id| ids.contains(id));
        }
        retain_blocks(&mut self.blocks, &ids, keep);
        for translation in self.translations.values_mut() {
            translation.actions.retain(|id, _| ids.contains(id));
        }
    }
}
/// [`UiDocument::retain_targets`] over `blocks`, given the action `ids` that
/// remain: references to other actions go, and so does a block that cannot
/// do without what went (a rows block whose source `keep` rejects, protected
/// media without its read, a section left empty).
fn retain_blocks(
    blocks: &mut Vec<UiBlock>,
    ids: &BTreeSet<String>,
    keep: &mut dyn FnMut(&UiActionTarget) -> bool,
) {
    blocks.retain_mut(|block| match block {
        UiBlock::Choices(choices) => {
            if choices.action.as_ref().is_some_and(|id| !ids.contains(id)) {
                choices.action = None;
            }
            true
        }
        UiBlock::Rows(rows) => {
            rows.actions.retain(|id| ids.contains(id));
            keep(&UiActionTarget::Operation {
                operation: rows.source.clone(),
            })
        }
        // Without its read a viewer has nothing to do with the block.
        UiBlock::ProtectedMedia(media) => ids.contains(&media.action),
        UiBlock::Hero(hero) => {
            hero.actions.retain(|id| ids.contains(id));
            true
        }
        UiBlock::Banner(banner) => {
            if banner
                .action_id
                .as_ref()
                .is_some_and(|id| !ids.contains(id))
            {
                banner.action_id = None;
            }
            true
        }
        UiBlock::Qr(qr) => {
            let refused = qr.refresh_operation.as_ref().is_some_and(|operation| {
                !keep(&UiActionTarget::Operation {
                    operation: operation.clone(),
                })
            });
            if refused {
                qr.refresh_operation = None;
            }
            true
        }
        UiBlock::Section(section) => {
            retain_blocks(&mut section.blocks, ids, keep);
            !section.blocks.is_empty()
        }
        _ => true,
    });
}
