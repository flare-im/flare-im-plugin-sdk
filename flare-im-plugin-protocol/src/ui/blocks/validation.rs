//! Block validation against the document's actions, fields and limits.
use super::*;

// ---- validation ----

fn optional_path(path: &Option<String>) -> bool {
    path.as_deref().is_none_or(valid_path)
}
fn optional_text(text: &Option<String>) -> bool {
    text.as_deref().is_none_or(valid_text)
}
fn valid_value_labels(values: &BTreeMap<String, UiValueLabel>) -> bool {
    values.len() <= MAX_UI_VALUE_LABELS
        && values
            .iter()
            .all(|(value, label)| !value.is_empty() && value.len() <= 64 && label.is_valid())
}
fn valid_status_values(values: &BTreeMap<String, UiStatusValue>) -> bool {
    values.len() <= MAX_UI_VALUE_LABELS
        && values.iter().all(|(value, mapped)| {
            !value.is_empty() && value.len() <= 64 && valid_text(&mapped.label)
        })
}
fn valid_item_labels(labels: &Option<UiValueLabels>) -> bool {
    labels.as_ref().is_none_or(|labels| {
        valid_path(&labels.path)
            && !labels.values.is_empty()
            && labels.values.len() <= MAX_UI_VALUE_LABELS
            && labels.values.iter().all(|(value, mapped)| {
                !value.is_empty() && value.len() <= 64 && valid_text(&mapped.label)
            })
    })
}
pub(crate) fn operation_action<'a>(actions: &'a [UiAction], id: &str) -> Option<&'a UiAction> {
    actions
        .iter()
        .find(|a| a.id == id && matches!(a.target, UiActionTarget::Operation { .. }))
}
/// An action a rows block may own: an operation, or a page the row opens with
/// the row's bound input as its arguments. Never a native capability. On an
/// admin page (`admin.pages`) the page is another admin page of the plugin and
/// the bound input its filters. Never one with `disabledWhen`: a resolved row
/// carries no disabled state.
pub(crate) fn row_action<'a>(actions: &'a [UiAction], id: &str) -> Option<&'a UiAction> {
    actions.iter().find(|a| {
        a.id == id
            && a.disabled_when.is_empty()
            && matches!(
                a.target,
                UiActionTarget::Operation { .. } | UiActionTarget::Page { .. }
            )
    })
}
/// An action a hero or a banner may own: any target.
pub(crate) fn any_action<'a>(actions: &'a [UiAction], id: &str) -> Option<&'a UiAction> {
    actions.iter().find(|a| a.id == id)
}
fn text_or_path(text: &Option<String>, path: &Option<String>) -> bool {
    match (text, path) {
        (Some(text), None) => valid_long_text(text),
        (None, Some(path)) => valid_path(path),
        _ => false,
    }
}

/// A condition list of at most [`MAX_UI_CONDITIONS`] valid conditions.
pub(crate) fn valid_conditions(conditions: &[UiCondition]) -> bool {
    conditions.len() <= MAX_UI_CONDITIONS && conditions.iter().all(UiCondition::is_valid)
}

impl UiBlock {
    /// Whether a `hiddenWhen` condition matches `data` for `viewer`: the
    /// block is not shown. Authoring tools use it to tell a block the data
    /// hides from one the data does not feed.
    pub fn is_hidden_by(&self, data: &Value, viewer: &str) -> bool {
        self.hidden_when()
            .iter()
            .any(|condition| condition.matches(data, viewer))
    }

    /// The block's display conditions: it is not shown when any of them
    /// matches the data the document is resolved against.
    pub fn hidden_when(&self) -> &[UiCondition] {
        match self {
            Self::Text(b) => &b.hidden_when,
            Self::Fields(b) => &b.hidden_when,
            Self::Choices(b) => &b.hidden_when,
            Self::Entries(b) => &b.hidden_when,
            Self::People(b) => &b.hidden_when,
            Self::Status(b) => &b.hidden_when,
            Self::Progress(b) => &b.hidden_when,
            Self::Time(b) => &b.hidden_when,
            Self::Divider(b) => &b.hidden_when,
            Self::Note(b) => &b.hidden_when,
            Self::Rows(b) => &b.hidden_when,
            Self::ProtectedMedia(b) => &b.hidden_when,
            Self::Section(b) => &b.hidden_when,
            Self::Stats(b) => &b.hidden_when,
            Self::Chart(b) => &b.hidden_when,
            Self::Image(b) => &b.hidden_when,
            Self::Qr(b) => &b.hidden_when,
            Self::Hero(b) => &b.hidden_when,
            Self::Steps(b) => &b.hidden_when,
            Self::Banner(b) => &b.hidden_when,
            Self::Timeline(b) => &b.hidden_when,
            Self::Result(b) => &b.hidden_when,
        }
    }

    /// `required`: whether a client may leave the block out when it cannot
    /// read it (an unknown kind, or a known kind with a field it does not
    /// know). A required block it cannot read makes the whole contribution
    /// unreadable, shown as an upgrade prompt
    /// ([`super::super::lenient::prepare_contribution`]). Default false.
    pub fn is_required(&self) -> bool {
        match self {
            Self::Text(b) => b.required,
            Self::Fields(b) => b.required,
            Self::Choices(b) => b.required,
            Self::Entries(b) => b.required,
            Self::People(b) => b.required,
            Self::Status(b) => b.required,
            Self::Progress(b) => b.required,
            Self::Time(b) => b.required,
            Self::Divider(b) => b.required,
            Self::Note(b) => b.required,
            Self::Rows(b) => b.required,
            Self::ProtectedMedia(b) => b.required,
            Self::Section(b) => b.required,
            Self::Stats(b) => b.required,
            Self::Chart(b) => b.required,
            Self::Image(b) => b.required,
            Self::Qr(b) => b.required,
            Self::Hero(b) => b.required,
            Self::Steps(b) => b.required,
            Self::Banner(b) => b.required,
            Self::Timeline(b) => b.required,
            Self::Result(b) => b.required,
        }
    }

    /// The wire tag of this block (`text`, `protected-media`, ...).
    pub fn kind_name(&self) -> &'static str {
        match self {
            Self::Text(_) => "text",
            Self::Fields(_) => "fields",
            Self::Choices(_) => "choices",
            Self::Entries(_) => "entries",
            Self::People(_) => "people",
            Self::Status(_) => "status",
            Self::Progress(_) => "progress",
            Self::Time(_) => "time",
            Self::Divider(_) => "divider",
            Self::Note(_) => "note",
            Self::Rows(_) => "rows",
            Self::ProtectedMedia(_) => "protected-media",
            Self::Section(_) => "section",
            Self::Stats(_) => "stats",
            Self::Chart(_) => "chart",
            Self::Image(_) => "image",
            Self::Qr(_) => "qr",
            Self::Hero(_) => "hero",
            Self::Steps(_) => "steps",
            Self::Banner(_) => "banner",
            Self::Timeline(_) => "timeline",
            Self::Result(_) => "result",
        }
    }

    /// The blocks a section holds; none for any other kind.
    pub fn children(&self) -> &[UiBlock] {
        match self {
            Self::Section(section) => &section.blocks,
            _ => &[],
        }
    }

    /// This block and, for a section, the blocks it holds.
    pub fn with_children(&self) -> impl Iterator<Item = &UiBlock> {
        std::iter::once(self).chain(self.children())
    }

    /// The field formats the block uses: the formats of its fields, column
    /// value formats, stat, hero and chart formats (not those of its
    /// children).
    pub fn formats(&self) -> Vec<&UiFieldFormat> {
        match self {
            Self::Fields(b) => b.fields.iter().filter_map(|f| f.format.as_ref()).collect(),
            Self::Rows(b) => b
                .columns
                .iter()
                .filter_map(|c| c.value_format.as_ref())
                .collect(),
            Self::Stats(b) => b.items.iter().filter_map(|i| i.format.as_ref()).collect(),
            Self::Chart(b) => b.format.iter().collect(),
            Self::Hero(b) => b.format.iter().collect(),
            Self::Result(b) => b.format.iter().collect(),
            _ => Vec::new(),
        }
    }

    /// Action ids this block owns (they are not listed as card buttons),
    /// those of a section's blocks included.
    pub(crate) fn owned_actions(&self) -> Vec<&str> {
        match self {
            Self::Choices(block) => block.action.as_deref().into_iter().collect(),
            Self::Rows(block) => block.actions.iter().map(String::as_str).collect(),
            Self::ProtectedMedia(block) => vec![block.action.as_str()],
            Self::Hero(block) => block.actions.iter().map(String::as_str).collect(),
            Self::Banner(block) => block.action_id.as_deref().into_iter().collect(),
            Self::Section(block) => block
                .blocks
                .iter()
                .flat_map(UiBlock::owned_actions)
                .collect(),
            _ => Vec::new(),
        }
    }

    pub(crate) fn validate(
        &self,
        actions: &[UiAction],
        inputs: &[UiInput],
        limits: UiDocumentLimits,
    ) -> Result<()> {
        let ok = match self {
            Self::Text(b) => {
                text_or_path(&b.text, &b.path)
                    && b.max_lines
                        .is_none_or(|n| (1..=MAX_UI_TEXT_LINES).contains(&n))
            }
            Self::Fields(b) => {
                !b.fields.is_empty()
                    && b.fields.len() <= MAX_UI_BLOCK_FIELDS
                    && b.fields.iter().all(valid_field)
            }
            Self::Choices(b) => {
                let input_name = b.input_name.as_deref().unwrap_or(DEFAULT_CHOICE_INPUT);
                let options = match (&b.options_path, b.options.is_empty()) {
                    (Some(path), true) => valid_path(path),
                    (None, false) => {
                        b.options.len() <= MAX_UI_CHOICE_OPTIONS
                            && b.options.iter().all(|o| valid_text(&o.label))
                            && b.label_path.is_none()
                    }
                    _ => false,
                };
                options
                    && [
                        &b.label_path,
                        &b.counts_path,
                        &b.selected_path,
                        &b.total_path,
                        &b.multiple_path,
                        &b.max_selections_path,
                    ]
                    .into_iter()
                    .all(optional_path)
                    && b.closed_when.len() <= MAX_UI_CONDITIONS
                    && b.closed_when.iter().all(UiCondition::is_valid)
                    && valid_name(input_name)
                    && b.action.as_deref().is_none_or(|id| {
                        operation_action(actions, id).is_some_and(|action| {
                            !action.input.contains_key(input_name)
                                && !action.form.iter().any(|f| f == input_name)
                        })
                    })
            }
            Self::Entries(b) => {
                valid_path(&b.items_path)
                    && [
                        &b.text_path,
                        &b.name_path,
                        &b.user_path,
                        &b.user_ids_path,
                        &b.count_path,
                        &b.group_path,
                        &b.group_label_path,
                        &b.group_count_path,
                        &b.group_total_path,
                        &b.time_path,
                    ]
                    .into_iter()
                    .all(optional_path)
                    && (b.group_path.is_some()
                        || (b.group_label_path.is_none()
                            && b.group_count_path.is_none()
                            && b.group_total_path.is_none()))
                    && b.limit
                        .is_none_or(|n| (1..=MAX_UI_ENTRIES_LIMIT).contains(&n))
                    && optional_text(&b.empty_text)
                    && valid_item_labels(&b.value_labels)
            }
            Self::People(b) => {
                !b.groups.is_empty()
                    && b.groups.len() <= MAX_UI_PEOPLE_GROUPS
                    && b.groups.iter().all(|g| {
                        valid_text(&g.label)
                            && (g.users_path.is_some() || g.count_path.is_some())
                            && optional_path(&g.users_path)
                            && optional_path(&g.count_path)
                    })
                    && b.max
                        .is_none_or(|n| (1..=MAX_UI_PEOPLE_AVATARS).contains(&n))
            }
            Self::Status(b) => {
                optional_text(&b.label)
                    && valid_path(&b.path)
                    && b.values.len() <= MAX_UI_VALUE_LABELS
                    && b.values.iter().all(|(value, mapped)| {
                        !value.is_empty() && value.len() <= 64 && valid_text(&mapped.label)
                    })
            }
            Self::Progress(b) => {
                optional_text(&b.label) && valid_path(&b.value_path) && valid_path(&b.total_path)
            }
            Self::Time(b) => {
                optional_text(&b.label) && valid_path(&b.path) && optional_path(&b.end_path)
            }
            Self::Divider(_) => true,
            Self::Note(b) => text_or_path(&b.text, &b.path),
            Self::Rows(b) => {
                let mut ids = BTreeSet::new();
                !b.source.is_empty()
                    && b.source.len() <= 128
                    && valid_path(&b.path)
                    && valid_path(&b.key_path)
                    && !b.columns.is_empty()
                    && b.columns.len() <= MAX_UI_COLUMNS
                    && b.columns.iter().all(|c| {
                        valid_text(&c.label)
                            && valid_path(&c.path)
                            && valid_value_labels(&c.values)
                            && c.value_format.as_ref().is_none_or(|format| {
                                format.is_valid()
                                    && c.format == UiColumnFormat::Text
                                    && c.values.is_empty()
                            })
                    })
                    && optional_path(&b.cursor_path)
                    && (!b.group_by_day
                        || b.columns.iter().any(|c| c.format == UiColumnFormat::Time))
                    && b.actions.len() <= limits.row_actions
                    && b.actions
                        .iter()
                        .all(|id| ids.insert(id) && row_action(actions, id).is_some())
                    && optional_text(&b.empty_text)
                    && b.filters.as_ref().is_none_or(|filters| {
                        let mut seen = BTreeSet::new();
                        filters.len() <= MAX_UI_INPUTS
                            && filters.iter().all(|id| {
                                seen.insert(id) && inputs.iter().any(|input| &input.id == id)
                            })
                    })
                    && valid_item_labels(&b.value_labels)
                    && b.icon
                        .as_deref()
                        .is_none_or(crate::manifest::is_ui_icon_name)
            }
            Self::ProtectedMedia(b) => {
                optional_text(&b.label)
                    && valid_path(&b.items_path)
                    && valid_path(&b.id_path)
                    && optional_path(&b.label_path)
                    && optional_path(&b.media_type_path)
                    && valid_path(&b.url_path)
                    && optional_text(&b.empty_text)
                    && b.reason_input.as_ref() != Some(&b.input_name)
                    && operation_action(actions, &b.action).is_some_and(|action| {
                        action.form.contains(&b.input_name)
                            && action.form.iter().all(|id| {
                                id == &b.input_name || b.reason_input.as_ref() == Some(id)
                            })
                            && b.reason_input
                                .as_ref()
                                .is_none_or(|id| action.form.contains(id))
                    })
            }
            Self::Section(b) => {
                optional_text(&b.label)
                    && !b.blocks.is_empty()
                    && b.blocks.len() <= MAX_UI_SECTION_BLOCKS
                    && b.blocks.iter().all(|child| {
                        !matches!(
                            child,
                            Self::Section(_) | Self::Rows(_) | Self::ProtectedMedia(_)
                        ) && child.validate(actions, inputs, limits).is_ok()
                    })
            }
            Self::Stats(b) => {
                (MIN_UI_STATS..=MAX_UI_STATS).contains(&b.items.len())
                    && b.items.iter().all(|item| {
                        valid_text(&item.label)
                            && valid_path(&item.value_path)
                            && optional_path(&item.trend_path)
                            && item.format.as_ref().is_none_or(UiFieldFormat::is_valid)
                    })
            }
            Self::Chart(b) => {
                valid_path(&b.series_path)
                    && valid_path(&b.label_path)
                    && valid_path(&b.value_path)
                    && optional_path(&b.points_path)
                    && optional_path(&b.series_label_path)
                    && (b.points_path.is_some() || b.series_label_path.is_none())
                    && b.format.as_ref().is_none_or(UiFieldFormat::is_valid)
                    && optional_text(&b.empty_text)
            }
            Self::Image(b) => {
                valid_text(&b.alt)
                    && match (&b.source.asset, &b.source.file_path) {
                        (Some(asset), None) => crate::manifest::is_asset_path(asset),
                        (None, Some(path)) => valid_path(path),
                        _ => false,
                    }
            }
            Self::Qr(b) => {
                valid_path(&b.value_path)
                    && optional_text(&b.label)
                    && optional_text(&b.caption)
                    && optional_path(&b.expires_at_path)
                    && b.refresh_operation
                        .as_deref()
                        .is_none_or(|op| !op.is_empty() && op.len() <= 128)
            }
            Self::Hero(b) => {
                let mut ids = BTreeSet::new();
                optional_text(&b.label)
                    && match (&b.amount_path, &b.value_path) {
                        (Some(path), None) | (None, Some(path)) => valid_path(path),
                        _ => false,
                    }
                    && optional_path(&b.subtitle_path)
                    && b.format.as_ref().is_none_or(UiFieldFormat::is_valid)
                    && b.actions.len() <= MAX_UI_HERO_ACTIONS
                    && b.actions
                        .iter()
                        .all(|id| ids.insert(id) && any_action(actions, id).is_some())
            }
            Self::Steps(b) => {
                (MIN_UI_STEPS..=MAX_UI_STEPS).contains(&b.items.len())
                    && b.items
                        .iter()
                        .all(|step| valid_text(&step.label) && valid_path(&step.state_path))
            }
            Self::Banner(b) => {
                text_or_path(&b.text, &b.path)
                    && b.action_id
                        .as_deref()
                        .is_none_or(|id| any_action(actions, id).is_some())
            }
            Self::Timeline(b) => {
                valid_path(&b.items_path)
                    && valid_path(&b.time_path)
                    && valid_path(&b.title_path)
                    && optional_path(&b.detail_path)
                    && optional_path(&b.status_path)
                    && (b.status_path.is_some() || b.values.is_empty())
                    && b.values.len() <= MAX_UI_VALUE_LABELS
                    && b.values.iter().all(|(value, mapped)| {
                        !value.is_empty() && value.len() <= 64 && valid_text(&mapped.label)
                    })
                    && optional_text(&b.empty_text)
            }
            Self::Result(b) => {
                valid_path(&b.state_path)
                    && !b.values.is_empty()
                    && valid_status_values(&b.values)
                    && optional_path(&b.amount_path)
                    && optional_path(&b.description_path)
                    && b.format.as_ref().is_none_or(UiFieldFormat::is_valid)
                    && (b.format.is_none() || b.amount_path.is_some())
            }
        };
        if ok && valid_conditions(self.hidden_when()) {
            Ok(())
        } else {
            Err(ProtocolError::Denied("invalid UI block"))
        }
    }
}
