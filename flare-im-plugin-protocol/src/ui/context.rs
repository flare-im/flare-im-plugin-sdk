//! The render context, the state layers a document reads, and the viewer and entry state.
use super::*;

pub struct UiRenderContext<'a> {
    pub app: &'a str,
    pub platform: ClientPlatform,
    pub kind: UiContributionKind,
    pub locale: &'a str,
    /// The signed-in user the view is presented to; empty when unknown.
    pub viewer: &'a str,
    pub now_ms: i64,
}
/// The two state layers a card is resolved with, over its payload:
/// `payload ← shared ← local`. Each is a shallow overlay of top-level keys in
/// which null removes the key.
///
/// - `shared`: the entity's [`SharedState`] from Core (events and sync). It
///   applies only when the payload names the same entity at the
///   contribution's `entityPath`.
/// - `local`: the viewer's own layer ([`PluginMessageState`]), from the
///   viewer's call results (`data.messageState`) and the contribution's
///   [`UiViewerState`] reads, kept on this device only (such as
///   `mySelection`, `canClose`).
///
/// The local layer is versioned against the shared one: it was computed from
/// the shared version [`PluginMessageState::based_on_version`]. While that is
/// at least the applied shared version the local layer is fresh and each of
/// its keys replaces the shared key of the same name. Once a newer shared
/// version arrives it is stale: keys the shared layer also carries keep the
/// shared value (a stale `counts` never hides the final counts), its other
/// keys still apply. Without a shared layer every local key applies.
///
/// An invalid layer is ignored.
#[derive(Debug, Clone, Copy, Default)]
pub struct UiStateLayers<'a> {
    pub shared: Option<&'a SharedState>,
    pub local: Option<&'a PluginMessageState>,
}
impl UiStateLayers<'_> {
    /// The shared layer that applies to a card of `contribution`: valid and of
    /// the entity the payload names.
    pub fn applied_shared(
        &self,
        contribution: &UiContribution,
        payload: &Value,
    ) -> Option<&SharedState> {
        self.shared.filter(|shared| {
            shared.validate().is_ok()
                && contribution.entity_of(payload).as_deref() == Some(shared.entity.as_str())
        })
    }
    /// The data a card of `contribution` is resolved against.
    pub fn merge(&self, contribution: &UiContribution, payload: &Value) -> Value {
        let shared = self.applied_shared(contribution, payload);
        let mut data = shared.map_or_else(|| payload.clone(), |shared| shared.merge_into(payload));
        if let Some(local) = self.local.filter(|local| local.validate().is_ok()) {
            data = match shared {
                Some(shared) if !local.is_fresh_against(shared.version) => {
                    let values: Map<String, Value> = local
                        .values
                        .iter()
                        .filter(|(key, _)| !shared.values.contains_key(*key))
                        .map(|(key, value)| (key.clone(), value.clone()))
                        .collect();
                    crate::state::overlay(&data, &values)
                }
                _ => local.merge_into(&data),
            };
        }
        data
    }
    /// [`Self::merge`] without the local layer: the data a
    /// [`UiViewerState`] input is bound from, so the viewer layer never feeds
    /// its own request.
    pub fn merge_shared(&self, contribution: &UiContribution, payload: &Value) -> Value {
        self.applied_shared(contribution, payload)
            .map_or_else(|| payload.clone(), |shared| shared.merge_into(payload))
    }
}

/// When the core SDK reads a card's [`UiViewerState`].
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum UiViewerRefresh {
    /// Presenting the card reads it when the viewer layer is missing or stale
    /// (computed from an older shared version).
    Present,
    /// A newer shared version of a card presented recently reads it again,
    /// without waiting for the host to present the card.
    SharedVersion,
}
/// Smallest and largest [`UiViewerState::min_interval_ms`].
pub const MIN_VIEWER_STATE_INTERVAL_MS: u32 = 1000;
pub const MAX_VIEWER_STATE_INTERVAL_MS: u32 = 3_600_000;
/// The viewer's own layer of a message-content card: what only this viewer
/// may see or do (`hasVoted`, `canClose`, counts visible to them alone). The
/// core SDK schedules it; hosts and kits write no call logic.
///
/// The SDK calls `operation` (a declared `query`) with `input` bound from the
/// card payload under its shared layer (never the local layer, so the result
/// never feeds its own request), when [`refreshOn`](Self::refresh_on) says
/// so, at most once per `minIntervalMs` per card, one call in flight per
/// card, with exponential backoff after failures, only for presented cards,
/// and never across a session change. The result `data` (an object) is
/// overlaid on the card's local layer (top-level keys, null removes one) and
/// stored with [`PluginMessageState::based_on_version`] taken from the
/// result's `basedOnVersion` (a non-negative integer, at most the shared
/// version seen when the call was made) or else that seen version. A result
/// may also carry `refreshOn`
/// to narrow the triggers for that card ([`Self::result_refresh_on`]); the
/// keys `basedOnVersion` and `refreshOn` are not stored as values.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiViewerState {
    /// Wire operation declared by the plugin, mode `query`.
    pub operation: String,
    /// Input names to JSON pointers into the card data (`0..=32`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub input: BTreeMap<String, String>,
    /// `1..=2` distinct triggers.
    pub refresh_on: Vec<UiViewerRefresh>,
    /// Calls per card at most once per this many milliseconds
    /// (`1000..=3600000`).
    pub min_interval_ms: u32,
}
impl UiViewerState {
    pub fn validate(&self) -> Result<()> {
        let refresh: BTreeSet<_> = self.refresh_on.iter().collect();
        if self.operation.is_empty()
            || self.operation.len() > 128
            || !valid_bindings(&self.input)
            || self.refresh_on.is_empty()
            || refresh.len() != self.refresh_on.len()
            || !(MIN_VIEWER_STATE_INTERVAL_MS..=MAX_VIEWER_STATE_INTERVAL_MS)
                .contains(&self.min_interval_ms)
        {
            return Err(ProtocolError::Denied("invalid UI viewer state"));
        }
        Ok(())
    }
    pub fn refreshes_on(&self, trigger: UiViewerRefresh) -> bool {
        self.refresh_on.contains(&trigger)
    }
    /// The operation input, bound from `data` ([`UiStateLayers::merge_shared`]).
    pub fn bind_input(&self, data: &Value) -> Result<Value> {
        bind_inputs(&self.input, data)
    }
    /// Whether a card whose local layer is `local` and whose applied shared
    /// layer has version `shared_version` (0 when none) needs a read: no
    /// local layer, or one computed from an older shared version.
    pub fn needs_read(local: Option<&PluginMessageState>, shared_version: u64) -> bool {
        local.is_none_or(|local| !local.is_fresh_against(shared_version))
    }
    /// The local layer a successful result `data` makes over `previous` (the
    /// stored layer, if any): its keys overlaid on the previous values,
    /// `basedOnVersion` from the result when it is a non-negative integer,
    /// `seen_shared_version` otherwise, and the previous layer's version (0
    /// when none), so a newer action result is never replaced by it. `None`
    /// when `data` is not an object or the layer would break the bounds of
    /// [`PluginMessageState::validate`].
    ///
    /// The result's `basedOnVersion` is capped at `seen_shared_version`
    /// ([`PluginMessageState::capped_at`]): a plugin cannot claim a shared
    /// version the caller never saw, which would keep its layer fresh against
    /// every later shared layer and hide the shared value of its keys for good.
    pub fn local_layer(
        data: &Value,
        previous: Option<&PluginMessageState>,
        seen_shared_version: u64,
    ) -> Option<PluginMessageState> {
        let mut result = data.as_object()?.clone();
        result.remove(REFRESH_ON_KEY);
        let based_on = match result.remove(BASED_ON_VERSION_KEY) {
            Some(Value::Number(n)) => n.as_u64()?.min(seen_shared_version),
            None | Some(Value::Null) => seen_shared_version,
            Some(_) => return None,
        };
        let mut values = previous.map(|p| p.values.clone()).unwrap_or_default();
        for (key, value) in result {
            if value.is_null() {
                values.remove(&key);
            } else {
                values.insert(key, value);
            }
        }
        let state = PluginMessageState {
            version: previous.map_or(0, |p| p.version),
            based_on_version: Some(based_on),
            values,
        };
        state.validate().ok().map(|()| state)
    }
}
/// Key of a [`UiViewerState`] result that names the shared version it was
/// computed from.
pub const BASED_ON_VERSION_KEY: &str = "basedOnVersion";
/// Key of a [`UiViewerState`] result that narrows `refreshOn` for that card
/// (a poll in a very large group reads only on presentation).
pub const REFRESH_ON_KEY: &str = "refreshOn";
impl UiViewerState {
    /// The triggers a result `data` keeps for its card: its `refreshOn`
    /// (strings, unknown ones ignored), intersected with the declared ones by
    /// the caller ([`Self::refreshes_on_with`]). `None` when the result does
    /// not say, so the declaration applies as is. Neither key is stored as a
    /// value of the local layer.
    pub fn result_refresh_on(data: &Value) -> Option<Vec<UiViewerRefresh>> {
        let items = data.get(REFRESH_ON_KEY)?.as_array()?;
        Some(
            items
                .iter()
                .filter_map(|item| crate::json::from_value(item.clone()).ok())
                .collect(),
        )
    }
    /// Whether `trigger` reads the card, given the declaration and the
    /// narrowing (`refreshOn`) its last result returned, if any. A result
    /// only narrows: it never adds a trigger the manifest does not declare.
    pub fn refreshes_on_with(
        &self,
        trigger: UiViewerRefresh,
        narrowed: Option<&[UiViewerRefresh]>,
    ) -> bool {
        self.refreshes_on(trigger) && narrowed.is_none_or(|kept| kept.contains(&trigger))
    }
}

/// The subtitle of an account entry: the value at `path` in the result of
/// `operation` (a declared `query` taking no input), such as a balance text.
/// A plugin call carries no viewer locale, so a service that writes words
/// gives an object of text per locale there and the host picks the viewer's.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiEntrySummary {
    pub operation: String,
    pub path: String,
}
impl UiEntrySummary {
    pub fn validate(&self) -> Result<()> {
        if self.operation.is_empty() || self.operation.len() > 128 || !valid_path(&self.path) {
            return Err(ProtocolError::Denied("invalid UI entry summary"));
        }
        Ok(())
    }
    /// The subtitle in a result `data` for a viewer in `locale`: the scalar at
    /// `path`, or, for an object of text per locale (`{"zh-CN": "…",
    /// "en-US": "…"}`), the exact locale, then its language, then any entry.
    /// Non-blank, at most 256 characters, control characters removed.
    pub fn text(&self, data: &Value, locale: &str) -> Option<String> {
        let text = match data.pointer(&self.path)? {
            Value::Object(texts) => {
                let texts: std::collections::BTreeMap<String, String> = texts
                    .iter()
                    .filter_map(|(tag, text)| Some((tag.clone(), text.as_str()?.to_owned())))
                    .collect();
                crate::manifest::localized_text(&texts, locale)
                    .or_else(|| {
                        texts
                            .values()
                            .find(|text| !text.trim().is_empty())
                            .map(String::as_str)
                    })?
                    .to_owned()
            }
            scalar => scalar_text(scalar)?,
        };
        let text: String = text.chars().filter(|c| !c.is_control()).take(256).collect();
        (!text.trim().is_empty()).then_some(text)
    }
}
/// Whether a composer entry can be used now, as the plugin service says: the
/// boolean at `path` in the result of `operation` (a declared `query` taking
/// no input). For an entry whose capability depends on the deployment, such
/// as payments that need an identity service. Hosts list the entry only when
/// that value is `true`; a failed, slow or malformed answer hides it.
/// Presentation only: the plugin still refuses the invocation itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiEntryAvailability {
    pub operation: String,
    pub path: String,
}
impl UiEntryAvailability {
    pub fn validate(&self) -> Result<()> {
        if self.operation.is_empty() || self.operation.len() > 128 || !valid_path(&self.path) {
            return Err(ProtocolError::Denied("invalid UI entry availability"));
        }
        Ok(())
    }
    /// Whether the result `data` admits the entry: only a boolean `true` at
    /// `path` does.
    pub fn admits(&self, data: &Value) -> bool {
        data.pointer(&self.path) == Some(&Value::Bool(true))
    }
}
