//! Resolved views: fields, actions and documents resolved against data and state.
use super::*;

/// A resolved document, flat and ready to render: every value read, mapped and
/// translated, conditions applied. Kits render it without reading paths.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResolvedPluginView {
    pub available: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub presentation: Option<ResolvedUiPresentation>,
    /// Why the view is inert (`available: false`), or `unbound_copy` for a
    /// read-only copy (`available: true`, no actions, menu, detail or block
    /// submits). Absent on an interactive view.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unavailable_reason: Option<UiUnavailableReason>,
    pub title: String,
    pub fields: Vec<ResolvedUiField>,
    /// Visible button-row actions not owned by a block, labels and
    /// confirmations translated.
    pub actions: Vec<UiAction>,
    /// Visible actions placed in the overflow menu (⋯), in document order,
    /// resolved like `actions`. The host shows the menu only when this is
    /// not empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub menu_actions: Vec<UiAction>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub blocks: Vec<ResolvedUiBlock>,
    /// All document inputs, labels translated and initial values resolved; an
    /// action's `form` lists the ones it collects.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inputs: Vec<UiInput>,
    /// The contribution declares a detail ("view all") and its `hiddenWhen`
    /// does not match.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub detail: bool,
    /// A detail view of a paged detail (`cursorPath`): the cursor of the next
    /// page, absent on the last page (see [`UiDetail::page_input`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
    /// A page source's approved refresh cadence; absent on inert views.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh_ms: Option<u32>,
    /// With `upgrade_required`: the lowest build of this platform that shows
    /// the contribution, when the plugin names one ([`UiUpgrade::min_build`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_build: Option<u64>,
    /// A page's tabs ([`crate::manifest::UiContribution::tabs`]), in order;
    /// absent on a page without tabs and on every other view.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tabs: Vec<ResolvedUiPageTab>,
}
impl ResolvedPluginView {
    /// Append the next page of a paged detail, resolved against the same
    /// detail document. Entries blocks pair up in order of appearance: the
    /// page's entries follow this view's in the same block, numbered on from
    /// this block's largest `index`, and `total` becomes the largest of the
    /// two totals and the merged count. In a grouped block a page that starts
    /// in the group this view ends with continues it: that first header is
    /// dropped (its count and total update the shown header) and its entries
    /// are numbered on within the group; a page starting a new group numbers
    /// from 1 as resolved. Rows blocks (a page's) pair up the same way: the
    /// page's rows follow, a row whose key is already shown is dropped, and
    /// the block's `nextCursor` becomes the page's. Everything else (title,
    /// fields, actions, menu, inputs, other blocks) stays as on the first
    /// page; `nextCursor` becomes the page's. An unavailable view or page
    /// ends paging without changing the entries or rows.
    /// [`ShownPluginView::append_page`] does the same to a view a host
    /// passed back as JSON.
    pub fn append_page(&mut self, page: ResolvedPluginView) {
        if !self.available || !page.available {
            self.next_cursor = None;
            return;
        }
        self.next_cursor = page.next_cursor;
        let (mut entry_pages, mut row_pages) = (Vec::new(), Vec::new());
        for block in page.blocks {
            match block {
                ResolvedUiBlock::Entries(entries) => entry_pages.push(entries),
                ResolvedUiBlock::Rows(rows) => row_pages.push(rows),
                _ => {}
            }
        }
        let mut row_pages = row_pages.into_iter();
        for block in &mut self.blocks {
            if let ResolvedUiBlock::Rows(rows) = block
                && let Some(next) = row_pages.next()
            {
                let shown: BTreeSet<String> = rows.rows.iter().map(|r| r.key.clone()).collect();
                rows.rows.extend(
                    next.rows
                        .into_iter()
                        .filter(|row| !shown.contains(&row.key)),
                );
                rows.next_cursor = next.next_cursor;
            }
        }
        let mut pages = entry_pages.into_iter();
        for block in &mut self.blocks {
            let ResolvedUiBlock::Entries(entries) = block else {
                continue;
            };
            let Some(next) = pages.next() else {
                break;
            };
            if entries.grouped {
                entries.append_grouped(next.items);
            } else {
                let offset = entries
                    .items
                    .iter()
                    .map(|item| item.index)
                    .max()
                    .unwrap_or(0);
                entries.items.extend(next.items.into_iter().map(|mut item| {
                    item.index = item.index.saturating_add(offset);
                    item
                }));
            }
            entries.total = entries
                .total
                .max(next.total)
                .max(entries.items.len() as u64);
        }
    }

    /// The read-only form of a card that is not the one bound to its entity
    /// (a forged or forwarded copy): the content stays, everything that would
    /// call the plugin goes (actions, menu, inputs, detail, block submits,
    /// row actions), and `unavailableReason` is `unbound_copy`. An unavailable
    /// view is returned as it is.
    pub fn into_read_only(mut self) -> Self {
        if !self.available {
            return self;
        }
        self.unavailable_reason = Some(UiUnavailableReason::UnboundCopy);
        if let Some(p) = &mut self.presentation {
            p.actions.clear();
        }
        self.actions.clear();
        self.menu_actions.clear();
        self.inputs.clear();
        self.detail = false;
        read_only_blocks(&mut self.blocks);
        self
    }
}
/// [`ResolvedPluginView::into_read_only`] over `blocks`, sections included.
fn read_only_blocks(blocks: &mut [ResolvedUiBlock]) {
    for block in blocks {
        match block {
            ResolvedUiBlock::Choices(choices) => choices.action = None,
            ResolvedUiBlock::Entries(entries) => entries.more = false,
            ResolvedUiBlock::ProtectedMedia(media) => media.action = None,
            ResolvedUiBlock::Rows(rows) => {
                rows.actions.clear();
                for row in &mut rows.rows {
                    row.actions.clear();
                    row.detail_input = None;
                }
            }
            ResolvedUiBlock::Hero(hero) => hero.actions.clear(),
            ResolvedUiBlock::Banner(banner) => banner.action = None,
            ResolvedUiBlock::Qr(qr) => qr.refresh_operation = None,
            ResolvedUiBlock::Section(section) => read_only_blocks(&mut section.blocks),
            _ => {}
        }
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResolvedUiField {
    pub label: String,
    /// The plain text, whatever `format` says: a surface that does not know
    /// the format draws this.
    pub value: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<ResolvedUiFormat>,
    /// The tone of the value's label when it declares one (`{label, tone}`
    /// values); neutral when `unmapped`. Kits draw a toned value as a tag.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tone: Option<UiTone>,
    /// The field's values form an enumeration (a toned label) and this one
    /// is not among them: `value` is the raw value, which a kit does not
    /// show as such (docs/plugin-experience.md R3).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unmapped: bool,
}
/// Whether `values` name an enumeration: a map with a toned label
/// ([`UiValueLabel::Toned`]). Only then is a value outside it `unmapped`; a
/// map of plain words may label some values of free text and shows the rest
/// as sent, as before.
pub(crate) fn enumerated(values: &BTreeMap<String, UiValueLabel>) -> bool {
    values.values().any(|label| label.tone().is_some())
}
/// Fields with a value, labels and values mapped by the given rules, then by
/// the field's format. A field without a value is not shown: a card says what
/// it knows, not an empty row.
pub(crate) fn resolve_fields(
    fields: &[UiField],
    data: &Value,
    translation: Option<&UiTranslation>,
    label: impl Fn(&UiField, usize) -> String,
    value: impl Fn(&UiField, &str) -> Option<String>,
) -> Vec<ResolvedUiField> {
    fields
        .iter()
        .enumerate()
        .filter_map(|(index, field)| {
            let raw = data.pointer(&field.path).and_then(scalar_text)?;
            if raw.trim().is_empty() {
                return None;
            }
            let (text, format) = field.format.as_ref().map_or((None, None), |format| {
                format.resolve(data, &raw, translation)
            });
            let unmapped = enumerated(&field.values) && !field.values.contains_key(&raw);
            let tone = if unmapped {
                Some(UiTone::Neutral)
            } else {
                field.values.get(&raw).and_then(UiValueLabel::tone)
            };
            Some(ResolvedUiField {
                label: label(field, index),
                value: value(field, &raw).or(text).unwrap_or(raw),
                format,
                tone,
                unmapped,
            })
        })
        .collect()
}
/// The action as kits get it, against `data` for `viewer`: conditions gone,
/// texts translated, `disabledReason` only while a `disabledWhen` matches.
pub(crate) fn resolve_action(
    action: &UiAction,
    translation: Option<&UiTranslation>,
    data: &Value,
    viewer: &str,
) -> UiAction {
    let mut action = action.clone();
    action.hidden_when.clear();
    // Only `admin::AdminPage::resolve` binds them; a declaration never carries any.
    action.values.clear();
    let disabled = action.disabled_when.iter().any(|c| c.matches(data, viewer));
    action.disabled_when.clear();
    action.disabled_reason = action
        .disabled_reason
        .filter(|_| disabled)
        .map(|text| translate(translation, &text));
    if let Some(label) = translation.and_then(|t| t.actions.get(&action.id)) {
        action.label = label.clone();
    }
    action.confirm = action.confirm.map(|text| translate(translation, &text));
    action
}
pub(crate) fn resolve_document(
    document: &UiDocument,
    data: &Value,
    locale: &str,
    viewer: &str,
    detail: Option<&UiDetail>,
) -> ResolvedPluginView {
    let translation = translation_for(&document.translations, locale);
    let fields = resolve_fields(
        &document.fields,
        data,
        translation,
        |field, index| {
            translation
                .and_then(|t| t.fields.get(index))
                .unwrap_or(&field.label)
                .clone()
        },
        |field, raw| {
            translation
                .and_then(|t| t.values.get(&field.path))
                .and_then(|labels| labels.get(raw))
                .map(String::as_str)
                .or_else(|| field.values.get(raw).map(UiValueLabel::label))
                .map(str::to_owned)
        },
    );
    let owned = document.owned_actions();
    let (menu_actions, actions): (Vec<UiAction>, Vec<UiAction>) = document
        .actions
        .iter()
        .filter(|action| {
            !owned.contains(action.id.as_str())
                && !action
                    .hidden_when
                    .iter()
                    .any(|condition| condition.matches(data, viewer))
        })
        .map(|action| resolve_action(action, translation, data, viewer))
        .partition(|action| action.placement == UiActionPlacement::Menu);
    let detail = detail.filter(|d| !d.is_hidden(data, viewer));
    let scope = blocks::Scope {
        data,
        viewer,
        translation,
        actions: &document.actions,
        inputs: &document.inputs,
        detail,
    };
    ResolvedPluginView {
        available: true,
        presentation: document.presentation.as_ref().and_then(|p| {
            let mut props: BTreeMap<String, Value> = p
                .bindings
                .iter()
                .filter_map(|(name, path)| {
                    data.pointer(path)
                        .filter(|v| !v.is_null())
                        .map(|v| (name.clone(), v.clone()))
                })
                .collect();
            for (name, label) in &p.labels {
                let translated = translation
                    .and_then(|t| t.texts.get(label))
                    .unwrap_or(label);
                props.insert(name.clone(), Value::String(translated.clone()));
            }
            // Keep display projections bounded, including arrays and strings.
            if serde_json::to_vec(&props).ok()?.len() > MAX_UI_PRESENTATION_BYTES {
                return None;
            }
            Some(ResolvedUiPresentation {
                renderer: p.renderer.clone(),
                props,
                actions: p
                    .actions
                    .iter()
                    .filter(|(_, id)| {
                        actions
                            .iter()
                            .chain(menu_actions.iter())
                            .any(|a| a.id == **id)
                    })
                    .map(|(name, id)| (name.clone(), id.clone()))
                    .collect(),
            })
        }),
        unavailable_reason: None,
        title: translation.map_or(&document.title, |t| &t.title).clone(),
        fields,
        actions,
        menu_actions,
        blocks: document
            .blocks
            .iter()
            .filter_map(|block| block.resolve(&scope))
            .collect(),
        inputs: document
            .inputs
            .iter()
            .map(|input| input.resolve(data, translation))
            .collect(),
        detail: detail.is_some(),
        next_cursor: None,
        refresh_ms: None,
        min_build: None,
        tabs: Vec::new(),
    }
}
impl UiContribution {
    /// Resolve the contribution's document against `data`: the merged card data
    /// ([`UiStateLayers::merge`]), a composer form's [`composer_data`], or a
    /// page's source result.
    pub fn resolve(&self, data: &Value, locale: &str, viewer: &str) -> ResolvedPluginView {
        resolve_document(&self.schema, data, locale, viewer, self.detail.as_ref())
    }
    /// Resolve the detail document against the detail operation's result data
    /// (one page of it, for a paged detail: the view then has `nextCursor`).
    pub fn resolve_detail(
        &self,
        data: &Value,
        locale: &str,
        viewer: &str,
    ) -> Option<ResolvedPluginView> {
        let detail = self.detail.as_ref()?;
        let mut view = resolve_document(&detail.document, data, locale, viewer, None);
        view.next_cursor = detail.next_cursor(data);
        Some(view)
    }
    /// Resolve a `page` contribution's document against `data`: its source
    /// result (one page of it, for a paged source: the view then has
    /// `nextCursor`), or its arguments when it declares no source. A page
    /// has no detail, so its entries report no `more` and its rows carry no
    /// `detailInput`. `None` for any other kind.
    pub fn resolve_page(
        &self,
        data: &Value,
        locale: &str,
        viewer: &str,
    ) -> Option<ResolvedPluginView> {
        if self.kind != UiContributionKind::Page {
            return None;
        }
        let mut view = resolve_document(&self.schema, data, locale, viewer, None);
        view.next_cursor = self.source.as_ref().and_then(|s| s.next_cursor(data));
        view.refresh_ms = self.source.as_ref().and_then(|s| s.refresh_ms);
        let translation = translation_for(&self.schema.translations, locale);
        view.tabs = self
            .tabs
            .iter()
            .map(|tab| ResolvedUiPageTab {
                page: tab.page.clone(),
                label: translate(translation, &tab.label),
                selected: tab.page == self.id,
            })
            .collect();
        Some(view)
    }
    /// [`UiDocument::retain_targets`] over all contribution documents, including variants.
    pub fn retain_targets(&mut self, keep: impl FnMut(&UiActionTarget) -> bool) {
        self.retain_targets_with_pages(keep, |_, _| true);
    }

    /// Map action pages and continuations before emitting them. A failed mapping removes
    /// the action and its references. `keep` checks primary targets, journey continuations,
    /// rows, scans and detail reads.
    pub fn retain_targets_with_pages(
        &mut self,
        mut keep: impl FnMut(&UiActionTarget) -> bool,
        mut map_page: impl FnMut(&mut Option<String>, &mut String) -> bool,
    ) {
        self.schema
            .retain_targets_with_pages(&mut keep, &mut map_page);
        if self.scan.as_ref().is_some_and(|scan| {
            !keep(&UiActionTarget::Operation {
                operation: scan.resolve.clone(),
            })
        }) {
            self.scan = None;
        }
        retain_detail_targets(&mut self.detail, &mut keep, &mut map_page);
        for variant in &mut self.variants {
            if let Some(schema) = &mut variant.schema {
                schema.retain_targets_with_pages(&mut keep, &mut map_page);
            }
            retain_detail_targets(&mut variant.detail, &mut keep, &mut map_page);
        }
    }
}

fn retain_detail_targets(
    detail: &mut Option<UiDetail>,
    keep: &mut dyn FnMut(&UiActionTarget) -> bool,
    map_page: &mut impl FnMut(&mut Option<String>, &mut String) -> bool,
) {
    if detail.as_ref().is_some_and(|detail| {
        !keep(&UiActionTarget::Operation {
            operation: detail.operation.clone(),
        })
    }) {
        *detail = None;
    }
    if let Some(detail) = detail {
        detail.document.retain_targets_with_pages(keep, map_page);
    }
}

impl ResolvedPluginView {
    /// The inert view of `message`: its summary as the title (inert text, never
    /// a source of actions) and `reason`.
    pub fn unavailable(message: &PluginMessage, reason: UiUnavailableReason) -> Self {
        Self::inert(
            message
                .summary
                .chars()
                .filter(|c| !c.is_control())
                .take(256)
                .collect(),
            reason,
        )
    }
    /// The inert view of a page that cannot be shown: no content, an empty
    /// title (the host keeps its own page title) and `reason`.
    pub fn unavailable_page(reason: UiUnavailableReason) -> Self {
        Self::inert(String::new(), reason)
    }
    /// The inert view of a card whose contribution needs a newer client:
    /// its summary, `upgrade_required` and `minBuild`.
    pub fn upgrade_required(message: &PluginMessage, min_build: Option<u64>) -> Self {
        let mut view = Self::unavailable(message, UiUnavailableReason::UpgradeRequired);
        view.min_build = min_build;
        view
    }
    /// The inert view of a page, entry or form that needs a newer client:
    /// its title (the placeholder's, in `locale`), `upgrade_required` and
    /// `minBuild` ([`UiContribution::upgrade`]).
    pub fn upgrade_required_entry(contribution: &UiContribution, locale: &str) -> Self {
        let mut view = Self::inert(
            contribution.schema.localized_title(locale).to_owned(),
            UiUnavailableReason::UpgradeRequired,
        );
        view.min_build = contribution.upgrade.as_ref().and_then(|u| u.min_build);
        view
    }
    fn inert(title: String, reason: UiUnavailableReason) -> Self {
        Self {
            available: false,
            presentation: None,
            unavailable_reason: Some(reason),
            title,
            fields: vec![],
            actions: vec![],
            menu_actions: vec![],
            blocks: vec![],
            inputs: vec![],
            detail: false,
            next_cursor: None,
            refresh_ms: None,
            min_build: None,
            tabs: Vec::new(),
        }
    }
}
