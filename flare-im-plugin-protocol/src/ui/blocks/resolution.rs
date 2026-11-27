//! Resolving a block against data: the scope, value readers and UiBlock::resolve.
use super::*;

// ---- resolution ----

pub(crate) struct Scope<'a> {
    pub data: &'a Value,
    pub viewer: &'a str,
    pub translation: Option<&'a UiTranslation>,
    pub actions: &'a [UiAction],
    /// The document's declared inputs, for the forms of row actions.
    pub inputs: &'a [UiInput],
    /// The contribution's detail while it is offered: declared and not
    /// hidden by its `hiddenWhen`. None inside a detail document.
    pub detail: Option<&'a UiDetail>,
}

pub(crate) fn at<'v>(data: &'v Value, path: &Option<String>) -> Option<&'v Value> {
    data.pointer(path.as_deref()?).filter(|v| !v.is_null())
}
pub(crate) fn as_count(value: &Value) -> Option<u64> {
    match value {
        Value::Number(n) => n.as_u64(),
        Value::String(s) if !s.is_empty() && s.len() <= 20 => s.parse().ok(),
        _ => None,
    }
}
/// An instant in plugin data, within [`super::super::MAX_UI_INSTANT_MS`]; anything
/// else reads as absent.
pub(crate) fn as_instant(value: &Value) -> Option<i64> {
    match value {
        Value::Number(n) => n.as_i64(),
        Value::String(s) if !s.is_empty() && s.len() <= 20 => s.parse().ok(),
        _ => None,
    }
    .and_then(super::super::ui_instant)
}
pub(crate) fn truthy(value: &Value) -> bool {
    match value {
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|v| v != 0.0),
        Value::String(s) => s == "true" || s == "1",
        _ => false,
    }
}
pub(crate) fn percent(value: u64, total: u64) -> u8 {
    if total == 0 {
        return 0;
    }
    let (value, total) = (u128::from(value.min(total)), u128::from(total));
    ((value * 100 + total / 2) / total) as u8
}
fn long_text(value: &Value) -> Option<String> {
    let text: String = match value {
        Value::String(s) => s
            .chars()
            .filter(|c| !c.is_control() || *c == '\n')
            .take(MAX_UI_TEXT_CHARS)
            .collect(),
        other => scalar_text(other)?,
    };
    (!text.trim().is_empty()).then_some(text)
}
pub(crate) fn non_blank(value: Option<&Value>) -> Option<String> {
    value
        .and_then(scalar_text)
        .filter(|text| !text.trim().is_empty())
}
pub(crate) fn user_id(value: Option<&Value>) -> Option<String> {
    value
        .and_then(Value::as_str)
        .filter(|id| crate::resource::valid_resource_id(id))
        .map(str::to_owned)
}
fn literal_or_path(
    scope: &Scope<'_>,
    text: &Option<String>,
    path: &Option<String>,
) -> Option<String> {
    match text {
        Some(text) => Some(translate(scope.translation, text)),
        None => long_text(at(scope.data, path)?),
    }
}
pub(crate) fn label(scope: &Scope<'_>, text: &Option<String>) -> Option<String> {
    text.as_deref().map(|t| translate(scope.translation, t))
}
/// The badge of an entry or row `item` ([`UiValueLabels`]).
pub(crate) fn badge(
    labels: &Option<UiValueLabels>,
    item: &Value,
    translation: Option<&UiTranslation>,
) -> Option<ResolvedUiBadge> {
    let labels = labels.as_ref()?;
    let raw = non_blank(item.pointer(&labels.path))?;
    Some(mapped_badge(&labels.values, raw, translation))
}
/// `raw` through declared status labels: the translated label and its tone,
/// or the raw value, neutral, `unmapped` when labels are declared.
fn mapped_badge(
    values: &BTreeMap<String, UiStatusValue>,
    raw: String,
    translation: Option<&UiTranslation>,
) -> ResolvedUiBadge {
    match values.get(&raw) {
        Some(mapped) => ResolvedUiBadge {
            text: translate(translation, &mapped.label),
            tone: mapped.tone,
            unmapped: false,
        },
        None => ResolvedUiBadge {
            unmapped: !values.is_empty(),
            text: raw,
            tone: UiTone::Neutral,
        },
    }
}
pub(crate) fn visible(action: &UiAction, data: &Value, viewer: &str) -> bool {
    !action.hidden_when.iter().any(|c| c.matches(data, viewer))
}

impl UiBlock {
    pub(crate) fn resolve(&self, scope: &Scope<'_>) -> Option<ResolvedUiBlock> {
        if self
            .hidden_when()
            .iter()
            .any(|c| c.matches(scope.data, scope.viewer))
        {
            return None;
        }
        Some(match self {
            Self::Text(b) => ResolvedUiBlock::Text(ResolvedUiText {
                text: literal_or_path(scope, &b.text, &b.path)?,
                max_lines: b.max_lines,
                style: b.style,
            }),
            Self::Fields(b) => {
                let fields = resolve_fields(
                    &b.fields,
                    scope.data,
                    scope.translation,
                    |field, _| translate(scope.translation, &field.label),
                    |field, raw| {
                        field
                            .values
                            .get(raw)
                            .map(|mapped| translate(scope.translation, mapped.label()))
                    },
                );
                if fields.is_empty() {
                    return None;
                }
                ResolvedUiBlock::Fields(ResolvedUiFields { fields })
            }
            Self::Choices(b) => ResolvedUiBlock::Choices(b.resolve(scope)?),
            Self::Entries(b) => ResolvedUiBlock::Entries(b.resolve(scope)?),
            Self::People(b) => {
                let max = usize::from(b.max.unwrap_or(DEFAULT_UI_PEOPLE_AVATARS));
                let groups: Vec<_> = b
                    .groups
                    .iter()
                    .filter_map(|g| {
                        let users = at(scope.data, &g.users_path).and_then(Value::as_array);
                        let count = at(scope.data, &g.count_path).and_then(as_count);
                        if users.is_none() && count.is_none() {
                            return None;
                        }
                        let ids: Vec<String> = users
                            .into_iter()
                            .flatten()
                            .filter_map(|v| user_id(Some(v)))
                            .collect();
                        Some(ResolvedUiPeopleGroup {
                            label: translate(scope.translation, &g.label),
                            count: count.unwrap_or(ids.len() as u64),
                            user_ids: ids.into_iter().take(max).collect(),
                            tone: g.tone,
                        })
                    })
                    .collect();
                if groups.is_empty() {
                    return None;
                }
                ResolvedUiBlock::People(ResolvedUiPeople { groups })
            }
            Self::Status(b) => {
                let raw = non_blank(scope.data.pointer(&b.path))?;
                let mapped = mapped_badge(&b.values, raw, scope.translation);
                ResolvedUiBlock::Status(ResolvedUiStatus {
                    label: label(scope, &b.label),
                    text: mapped.text,
                    tone: mapped.tone,
                    unmapped: mapped.unmapped,
                })
            }
            Self::Progress(b) => {
                let value = scope.data.pointer(&b.value_path).and_then(as_count)?;
                let total = scope.data.pointer(&b.total_path).and_then(as_count)?;
                ResolvedUiBlock::Progress(ResolvedUiProgress {
                    label: label(scope, &b.label),
                    value,
                    total,
                    percent: percent(value, total),
                })
            }
            Self::Time(b) => ResolvedUiBlock::Time(ResolvedUiTime {
                label: label(scope, &b.label),
                at_ms: scope.data.pointer(&b.path).and_then(as_instant)?,
                end_ms: at(scope.data, &b.end_path).and_then(as_instant),
                countdown: b.countdown,
            }),
            Self::Divider(_) => ResolvedUiBlock::Divider(ResolvedUiDivider {}),
            Self::Note(b) => ResolvedUiBlock::Note(ResolvedUiNote {
                text: literal_or_path(scope, &b.text, &b.path)?,
                tone: b.tone,
            }),
            Self::Rows(b) => ResolvedUiBlock::Rows(b.resolve(scope)?),
            Self::ProtectedMedia(b) => ResolvedUiBlock::ProtectedMedia(b.resolve(scope)?),
            Self::Section(b) => {
                let blocks: Vec<ResolvedUiBlock> =
                    b.blocks.iter().filter_map(|c| c.resolve(scope)).collect();
                if blocks.is_empty() {
                    return None;
                }
                ResolvedUiBlock::Section(ResolvedUiSection {
                    label: label(scope, &b.label),
                    collapsed: b.collapsed,
                    blocks,
                })
            }
            Self::Stats(b) => {
                let items: Vec<ResolvedUiStat> = b
                    .items
                    .iter()
                    .filter_map(|item| {
                        let raw = non_blank(scope.data.pointer(&item.value_path))?;
                        let (text, format) = formatted(&item.format, scope, scope.data, &raw);
                        Some(ResolvedUiStat {
                            label: translate(scope.translation, &item.label),
                            value: text.unwrap_or(raw),
                            format,
                            trend: non_blank(at(scope.data, &item.trend_path)).map(trend),
                            tone: item.tone,
                        })
                    })
                    .collect();
                if items.is_empty() {
                    return None;
                }
                ResolvedUiBlock::Stats(ResolvedUiStats { items })
            }
            Self::Chart(b) => ResolvedUiBlock::Chart(b.resolve(scope)?),
            Self::Image(b) => {
                let file_id = match &b.source.file_path {
                    Some(path) => Some(
                        crate::json::from_value::<super::super::UiFileReference>(
                            scope.data.pointer(path)?.clone(),
                        )
                        .ok()
                        .filter(super::super::UiFileReference::is_valid)?
                        .file_id,
                    ),
                    None => None,
                };
                ResolvedUiBlock::Image(ResolvedUiImage {
                    asset: b.source.asset.clone(),
                    file_id,
                    aspect: b.aspect,
                    alt: translate(scope.translation, &b.alt),
                })
            }
            Self::Qr(b) => {
                let value = non_blank(scope.data.pointer(&b.value_path))
                    .filter(|value| value.len() <= MAX_UI_QR_VALUE_BYTES)?;
                ResolvedUiBlock::Qr(ResolvedUiQr {
                    value,
                    label: label(scope, &b.label),
                    caption: label(scope, &b.caption),
                    refresh_operation: b.refresh_operation.clone(),
                    value_path: b.value_path.clone(),
                    expires_at_path: b.expires_at_path.clone(),
                    expires_at_ms: at(scope.data, &b.expires_at_path).and_then(as_instant),
                })
            }
            Self::Hero(b) => {
                let path = b.amount_path.as_deref().or(b.value_path.as_deref())?;
                let raw = non_blank(scope.data.pointer(path))?;
                let (text, format) = formatted(&b.format, scope, scope.data, &raw);
                ResolvedUiBlock::Hero(ResolvedUiHero {
                    label: label(scope, &b.label),
                    value: text.unwrap_or(raw),
                    amount: b.amount_path.is_some(),
                    format,
                    subtitle: non_blank(at(scope.data, &b.subtitle_path)),
                    tone: b.tone,
                    maskable: b.maskable,
                    actions: b
                        .actions
                        .iter()
                        .filter_map(|id| any_action(scope.actions, id))
                        .filter(|action| visible(action, scope.data, scope.viewer))
                        .map(|action| {
                            resolve_action(action, scope.translation, scope.data, scope.viewer)
                        })
                        .collect(),
                })
            }
            Self::Steps(b) => {
                let states: Vec<Option<UiStepState>> = b
                    .items
                    .iter()
                    .map(|step| {
                        non_blank(scope.data.pointer(&step.state_path)).map(|raw| {
                            crate::json::from_value::<UiStepState>(Value::String(raw))
                                .unwrap_or_default()
                        })
                    })
                    .collect();
                if states.iter().all(Option::is_none) {
                    return None;
                }
                ResolvedUiBlock::Steps(ResolvedUiSteps {
                    items: b
                        .items
                        .iter()
                        .zip(states)
                        .map(|(step, state)| ResolvedUiStep {
                            label: translate(scope.translation, &step.label),
                            state: state.unwrap_or_default(),
                        })
                        .collect(),
                })
            }
            Self::Banner(b) => ResolvedUiBlock::Banner(ResolvedUiBanner {
                tone: b.tone,
                text: literal_or_path(scope, &b.text, &b.path)?,
                action: b
                    .action_id
                    .as_deref()
                    .and_then(|id| any_action(scope.actions, id))
                    .filter(|action| visible(action, scope.data, scope.viewer))
                    .map(|action| {
                        resolve_action(action, scope.translation, scope.data, scope.viewer)
                    }),
            }),
            Self::Timeline(b) => {
                let raw = scope.data.pointer(&b.items_path)?.as_array()?;
                let items = raw
                    .iter()
                    .take(MAX_UI_TIMELINE_ITEMS)
                    .filter_map(|item| {
                        Some(ResolvedUiTimelineItem {
                            at_ms: item.pointer(&b.time_path).and_then(as_instant)?,
                            title: non_blank(item.pointer(&b.title_path))?,
                            detail: non_blank(at(item, &b.detail_path)),
                            status: non_blank(at(item, &b.status_path))
                                .map(|raw| mapped_badge(&b.values, raw, scope.translation)),
                        })
                    })
                    .collect();
                ResolvedUiBlock::Timeline(ResolvedUiTimeline {
                    items,
                    empty_text: label(scope, &b.empty_text),
                })
            }
            Self::Result(b) => {
                let state = non_blank(scope.data.pointer(&b.state_path))?;
                let mapped = mapped_badge(&b.values, state.clone(), scope.translation);
                let (amount, format) = match non_blank(at(scope.data, &b.amount_path)) {
                    Some(raw) => {
                        let (text, format) = formatted(&b.format, scope, scope.data, &raw);
                        (Some(text.unwrap_or(raw)), format)
                    }
                    None => (None, None),
                };
                ResolvedUiBlock::Result(ResolvedUiResult {
                    state,
                    title: mapped.text,
                    tone: mapped.tone,
                    unmapped: mapped.unmapped,
                    amount,
                    format,
                    description: non_blank(at(scope.data, &b.description_path)),
                })
            }
        })
    }
}

/// The text and the format of `raw`, read from `data`, through `format`.
pub(crate) fn formatted(
    format: &Option<UiFieldFormat>,
    scope: &Scope<'_>,
    data: &Value,
    raw: &str,
) -> (Option<String>, Option<ResolvedUiFormat>) {
    format.as_ref().map_or((None, None), |format| {
        format.resolve(data, raw, scope.translation)
    })
}

/// The direction of a trend text: the sign of a number (a trailing `%`
/// allowed), else a leading `+` or `-`.
fn trend(text: String) -> ResolvedUiTrend {
    let number = text
        .trim()
        .trim_end_matches('%')
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite());
    let direction = match number {
        Some(v) if v > 0.0 => UiTrendDirection::Up,
        Some(v) if v < 0.0 => UiTrendDirection::Down,
        Some(_) => UiTrendDirection::Flat,
        None if text.trim_start().starts_with('+') => UiTrendDirection::Up,
        None if text.trim_start().starts_with('-') => UiTrendDirection::Down,
        None => UiTrendDirection::Flat,
    };
    ResolvedUiTrend { text, direction }
}

/// A finite number, or a string holding one.
pub(crate) fn as_number(value: &Value) -> Option<f64> {
    let number: Option<f64> = match value {
        Value::Number(n) => n.as_f64(),
        Value::String(s) if !s.is_empty() && s.len() <= 40 => s.trim().parse().ok(),
        _ => None,
    };
    number.filter(|v| v.is_finite())
}
