//! Resolving charts, choices, entries, rows and protected media.
use super::*;

impl UiChartBlock {
    pub(crate) fn resolve(&self, scope: &Scope<'_>) -> Option<ResolvedUiChart> {
        let raw = scope.data.pointer(&self.series_path)?.as_array()?;
        let raw_series: Vec<(Option<String>, &Vec<Value>)> = match &self.points_path {
            None => vec![(None, raw)],
            Some(points) => raw
                .iter()
                .filter_map(|series| {
                    Some((
                        non_blank(at(series, &self.series_label_path)),
                        series.pointer(points)?.as_array()?,
                    ))
                })
                .collect(),
        };
        let wanted = if self.chart_kind == UiChartKind::Donut {
            1
        } else {
            MAX_UI_CHART_SERIES
        };
        let series: Vec<ResolvedUiChartSeries> = raw_series
            .into_iter()
            .take(wanted)
            .filter_map(|(label, points)| {
                let points: Vec<ResolvedUiChartPoint> = points
                    .iter()
                    .take(MAX_UI_CHART_POINTS)
                    .filter_map(|point| {
                        let label = non_blank(point.pointer(&self.label_path))?;
                        let raw_value = point.pointer(&self.value_path)?;
                        let value = as_number(raw_value)?;
                        let raw = scalar_text(raw_value)?;
                        let (text, _) = formatted(&self.format, scope, point, &raw);
                        Some(ResolvedUiChartPoint {
                            label,
                            value,
                            text: text.unwrap_or(raw),
                        })
                    })
                    .collect();
                (!points.is_empty()).then_some(ResolvedUiChartSeries { label, points })
            })
            .collect();
        let empty_text = label(scope, &self.empty_text);
        if series.is_empty() && empty_text.is_none() {
            return None;
        }
        Some(ResolvedUiChart {
            chart_kind: self.chart_kind,
            empty_text: empty_text.filter(|_| series.is_empty()),
            series,
        })
    }
}

impl UiChoicesBlock {
    pub fn input_name(&self) -> &str {
        self.input_name.as_deref().unwrap_or(DEFAULT_CHOICE_INPUT)
    }

    /// The option labels: the declared ones in the view language, or those
    /// read from `optionsPath`.
    fn labels(&self, data: &Value, translation: Option<&UiTranslation>) -> Option<Vec<String>> {
        if !self.options.is_empty() {
            return Some(
                self.options
                    .iter()
                    .map(|option| translate(translation, &option.label))
                    .collect(),
            );
        }
        let items = data.pointer(self.options_path.as_deref()?)?.as_array()?;
        if items.is_empty() || items.len() > MAX_UI_CHOICE_OPTIONS {
            return None;
        }
        items
            .iter()
            .map(|item| match &self.label_path {
                Some(path) => non_blank(item.pointer(path)),
                None => non_blank(Some(item)),
            })
            .collect()
    }

    fn multiple(&self, data: &Value) -> bool {
        at(data, &self.multiple_path).is_some_and(truthy)
    }

    /// The most options a multiple choice over `options` options takes, when
    /// the block declares a positive limit.
    fn max_selections(&self, data: &Value, options: usize) -> Option<u32> {
        if !self.multiple(data) {
            return None;
        }
        let max = at(data, &self.max_selections_path).and_then(as_count)?;
        (max > 0).then(|| max.min(options as u64) as u32)
    }

    pub(crate) fn resolve(&self, scope: &Scope<'_>) -> Option<ResolvedUiChoices> {
        let labels = self.labels(scope.data, scope.translation)?;
        let counts: Vec<u64> = at(scope.data, &self.counts_path)
            .and_then(Value::as_array)
            .map(|items| items.iter().map(|v| as_count(v).unwrap_or(0)).collect())
            .unwrap_or_default();
        let selected: BTreeSet<u64> = match at(scope.data, &self.selected_path) {
            Some(Value::Array(items)) => items.iter().filter_map(as_count).collect(),
            Some(single) => as_count(single).into_iter().collect(),
            None => BTreeSet::new(),
        };
        let count_of = |index: usize| counts.get(index).copied().unwrap_or(0);
        let voted = (0..labels.len()).any(|i| selected.contains(&(i as u64)));
        let closed = self
            .closed_when
            .iter()
            .any(|c| c.matches(scope.data, scope.viewer));
        let show_results = match self.show_results {
            UiShowResults::Always => true,
            UiShowResults::Voted => voted || closed,
            UiShowResults::Closed => closed,
        };
        let total = at(scope.data, &self.total_path)
            .and_then(as_count)
            .unwrap_or_else(|| (0..labels.len()).map(count_of).fold(0, u64::saturating_add));
        let max_selections = self.max_selections(scope.data, labels.len());
        let options = labels
            .into_iter()
            .enumerate()
            .map(|(index, label)| ResolvedUiChoice {
                index: index as u32,
                label,
                selected: selected.contains(&(index as u64)),
                count: show_results.then(|| count_of(index)),
                percent: show_results.then(|| percent(count_of(index), total)),
            })
            .collect();
        let action = self
            .action
            .as_deref()
            .filter(|_| !closed)
            .and_then(|id| operation_action(scope.actions, id))
            .filter(|action| visible(action, scope.data, scope.viewer))
            .map(|action| resolve_action(action, scope.translation, scope.data, scope.viewer));
        Some(ResolvedUiChoices {
            options,
            multiple: self.multiple(scope.data),
            voted,
            closed,
            show_results,
            total: show_results.then_some(total),
            input_name: self.input_name().to_owned(),
            max_selections,
            action,
        })
    }

    /// The action input entry for a selection on a card resolved from `data`:
    /// `(inputName, [indices])`, after checking it is non-empty, unique, in
    /// range, a single index unless the choice is multiple, and within a
    /// multiple choice's `maxSelectionsPath` limit.
    pub fn selection_input(&self, data: &Value, selection: &[u32]) -> Result<(String, Value)> {
        let options = self
            .labels(data, None)
            .ok_or(ProtocolError::Denied("UI choices unavailable"))?
            .len();
        let unique: BTreeSet<_> = selection.iter().collect();
        if selection.is_empty()
            || unique.len() != selection.len()
            || selection.iter().any(|i| *i as usize >= options)
            || (selection.len() > 1 && !self.multiple(data))
            || self
                .max_selections(data, options)
                .is_some_and(|max| selection.len() > max as usize)
        {
            return Err(ProtocolError::Denied("invalid UI choice selection"));
        }
        Ok((
            self.input_name().to_owned(),
            Value::Array(selection.iter().map(|i| Value::from(*i)).collect()),
        ))
    }
}

impl UiEntriesBlock {
    pub(crate) fn resolve(&self, scope: &Scope<'_>) -> Option<ResolvedUiEntries> {
        let items = scope.data.pointer(&self.items_path)?.as_array()?;
        let aligned_users = at(scope.data, &self.user_ids_path).and_then(Value::as_array);
        let limit = usize::from(self.limit.unwrap_or(DEFAULT_UI_ENTRIES_LIMIT));
        let mut current_group: Option<String> = None;
        let mut in_group = 0u32;
        let shown: Vec<ResolvedUiEntry> = items
            .iter()
            .take(limit)
            .enumerate()
            .filter_map(|(position, item)| {
                let text = match &self.text_path {
                    Some(path) => non_blank(item.pointer(path)),
                    // A string (or other scalar) entry is its own text.
                    None => non_blank(Some(item)),
                };
                let name = self
                    .name_path
                    .as_deref()
                    .and_then(|p| non_blank(item.pointer(p)));
                let user = self
                    .user_path
                    .as_deref()
                    .and_then(|p| user_id(item.pointer(p)))
                    .or_else(|| user_id(aligned_users.and_then(|ids| ids.get(position))));
                if text.is_none() && name.is_none() && user.is_none() {
                    return None;
                }
                let (index, group) = match &self.group_path {
                    None => (position as u32 + 1, None),
                    Some(path) => {
                        let key = non_blank(item.pointer(path))?;
                        let header = (current_group.as_deref() != Some(key.as_str()))
                            .then(|| self.group_header(item, &key));
                        if header.is_some() {
                            current_group = Some(key);
                            in_group = 0;
                        }
                        in_group += 1;
                        (in_group, header)
                    }
                };
                Some(ResolvedUiEntry {
                    index,
                    text: text.unwrap_or_default(),
                    name,
                    user_id: user,
                    group,
                    badge: badge(&self.value_labels, item, scope.translation),
                    time_ms: self
                        .time_path
                        .as_deref()
                        .and_then(|p| item.pointer(p))
                        .and_then(as_instant),
                })
            })
            .collect();
        let total = at(scope.data, &self.count_path)
            .and_then(as_count)
            .unwrap_or(items.len() as u64);
        Some(ResolvedUiEntries {
            more: scope.detail.is_some() && total > shown.len() as u64,
            items: shown,
            numbered: self.numbered,
            total,
            empty_text: label(scope, &self.empty_text),
            grouped: self.group_path.is_some(),
        })
    }

    /// The header of the group `key` starts at `item`. The label is data (an
    /// option label), shown as sent like every other value read from data.
    fn group_header(&self, item: &Value, key: &str) -> ResolvedUiEntryGroup {
        let read = |path: &Option<String>| path.as_deref().and_then(|p| item.pointer(p));
        let count = read(&self.group_count_path).and_then(as_count);
        let total = read(&self.group_total_path).and_then(as_count);
        ResolvedUiEntryGroup {
            key: key.to_owned(),
            label: non_blank(read(&self.group_label_path)).unwrap_or_else(|| key.to_owned()),
            count,
            total,
            percent: count.zip(total).map(|(count, total)| percent(count, total)),
        }
    }
}

impl UiRowsBlock {
    /// The source operation input for a page: the validated filter values plus
    /// `cursor` (empty for the first page).
    pub fn source_input(&self, cursor: Option<&str>, filters: Map<String, Value>) -> Result<Value> {
        let cursor = cursor.unwrap_or_default();
        if cursor.len() > MAX_ROWS_CURSOR_BYTES
            || cursor.chars().any(char::is_control)
            || filters.contains_key(ROWS_CURSOR_INPUT)
        {
            return Err(ProtocolError::Denied("invalid UI rows request"));
        }
        let mut input = filters;
        input.insert(ROWS_CURSOR_INPUT.into(), Value::from(cursor));
        Ok(Value::Object(input))
    }

    pub(crate) fn resolve(&self, scope: &Scope<'_>) -> Option<ResolvedUiRows> {
        let raw_rows = scope.data.pointer(&self.path)?.as_array()?;
        let row_actions: Vec<&UiAction> = self
            .actions
            .iter()
            .filter_map(|id| row_action(scope.actions, id))
            .collect();
        // Each row action's form inputs as the page resolves them, with the
        // path a row holds an input's initial value at.
        let forms: Vec<Vec<(UiInput, &str)>> = row_actions
            .iter()
            .map(|action| {
                action
                    .form
                    .iter()
                    .filter_map(|id| {
                        let input = scope.inputs.iter().find(|input| input.id == *id)?;
                        let path = input.default_path.as_deref()?;
                        Some((input.resolve(scope.data, scope.translation), path))
                    })
                    .collect()
            })
            .collect();
        let rows = raw_rows
            .iter()
            .take(MAX_UI_ROWS)
            .filter_map(|row| {
                let key = non_blank(row.pointer(&self.key_path))?;
                let cells = self
                    .columns
                    .iter()
                    .map(|column| {
                        let value = row.pointer(&column.path).filter(|v| !v.is_null());
                        let raw = value.and_then(scalar_text).unwrap_or_default();
                        if let Some(format) =
                            column.value_format.as_ref().filter(|_| !raw.is_empty())
                        {
                            let (text, format) = format.resolve(row, &raw, scope.translation);
                            return ResolvedUiCell {
                                text: text.unwrap_or(raw),
                                time_ms: None,
                                format,
                                tone: None,
                                unmapped: false,
                            };
                        }
                        match column.format {
                            UiColumnFormat::Time => ResolvedUiCell {
                                time_ms: value.and_then(as_instant),
                                text: raw,
                                format: None,
                                tone: None,
                                unmapped: false,
                            },
                            UiColumnFormat::Text => {
                                let mapped = column.values.get(&raw);
                                // A blank cell is no value, not an unknown one.
                                let unmapped = mapped.is_none()
                                    && !raw.is_empty()
                                    && super::super::enumerated(&column.values);
                                ResolvedUiCell {
                                    tone: if unmapped {
                                        Some(UiTone::Neutral)
                                    } else {
                                        mapped.and_then(UiValueLabel::tone)
                                    },
                                    unmapped,
                                    text: mapped.map_or(raw, |mapped| {
                                        translate(scope.translation, mapped.label())
                                    }),
                                    time_ms: None,
                                    format: None,
                                }
                            }
                        }
                    })
                    .collect();
                let actions = row_actions
                    .iter()
                    .zip(&forms)
                    .filter(|(action, _)| visible(action, row, scope.viewer))
                    .filter_map(|(action, form)| {
                        Some(ResolvedUiRowAction {
                            id: action.id.clone(),
                            input: bind_inputs(&action.input, row).ok()?,
                            values: form
                                .iter()
                                .filter_map(|(input, path)| {
                                    Some((input.id.clone(), input.initial_at(row, Some(path))?))
                                })
                                .collect(),
                        })
                    })
                    .collect();
                Some(ResolvedUiRow {
                    key,
                    cells,
                    actions,
                    detail_input: scope.detail.and_then(|d| d.bind_input(row).ok()),
                    badge: badge(&self.value_labels, row, scope.translation),
                })
            })
            .collect();
        Some(ResolvedUiRows {
            source: self.source.clone(),
            columns: self
                .columns
                .iter()
                .map(|c| ResolvedUiColumn {
                    label: translate(scope.translation, &c.label),
                    format: c.format,
                })
                .collect(),
            rows,
            next_cursor: non_blank(at(scope.data, &self.cursor_path)),
            actions: row_actions
                .into_iter()
                .map(|action| resolve_action(action, scope.translation, scope.data, scope.viewer))
                .collect(),
            empty_text: label(scope, &self.empty_text),
            filters: self.filters.clone(),
            presentation: self.presentation,
            group_by_day: self.group_by_day,
            icon: self.icon.clone(),
        })
    }
}

impl UiProtectedMediaBlock {
    pub(crate) fn resolve(&self, scope: &Scope<'_>) -> Option<ResolvedUiProtectedMedia> {
        let raw = scope.data.pointer(&self.items_path)?.as_array()?;
        let action = operation_action(scope.actions, &self.action)
            .filter(|action| visible(action, scope.data, scope.viewer))?;
        // The declared input reads the record, the same for every item.
        let input = bind_inputs(&action.input, scope.data).ok()?;
        let items = raw
            .iter()
            .take(MAX_UI_PROTECTED_MEDIA)
            .filter_map(|item| {
                let id = non_blank(item.pointer(&self.id_path))?;
                Some(ResolvedUiProtectedItem {
                    label: non_blank(at(item, &self.label_path)).unwrap_or_else(|| id.clone()),
                    media_type: non_blank(at(item, &self.media_type_path)),
                    input: input.clone(),
                    id,
                })
            })
            .collect();
        Some(ResolvedUiProtectedMedia {
            label: label(scope, &self.label),
            items,
            action: Some(resolve_action(
                action,
                scope.translation,
                scope.data,
                scope.viewer,
            )),
            input_name: self.input_name.clone(),
            reason_input: self.reason_input.clone(),
            url_path: self.url_path.clone(),
            empty_text: label(scope, &self.empty_text),
        })
    }
}
