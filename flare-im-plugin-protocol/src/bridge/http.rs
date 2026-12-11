use super::*;
use crate::manifest::{
    HttpBinding, HttpMethod, MAX_HTTP_BODY_BYTES, PluginErrorDeclaration, concrete_segments,
};

/// An HTTP-shaped request to a signed route of the opening plugin.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PluginHttpParams {
    pub method: HttpMethod,
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query: Option<Map<String, Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<Map<String, Value>>,
    /// A stable write key used as the plugin input's `commandId` when supplied.
    /// Otherwise the engine uses the envelope's `commandId`.
    /// Only `commandId` is sent to the plugin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = MAX_BRIDGE_ID_BYTES))]
    pub idempotency_key: Option<String>,
}

impl PluginHttpParams {
    pub(super) fn validate(&self) -> Result<(), BridgeErrorCode> {
        if concrete_segments(&self.path).is_none()
            || (self.method.is_query() && (self.body.is_some() || self.idempotency_key.is_some()))
            || (!self.method.is_query() && self.query.is_some())
            || self
                .idempotency_key
                .as_deref()
                .is_some_and(|key| !super::request::id_ok(key))
        {
            return Err(BridgeErrorCode::InvalidParams);
        }
        if self
            .body
            .as_ref()
            .is_some_and(|body| super::request::serialized_len(body) > MAX_HTTP_BODY_BYTES as usize)
            || self.query.as_ref().is_some_and(|query| {
                super::request::serialized_len(query) > MAX_BRIDGE_ENVELOPE_BYTES
            })
        {
            return Err(BridgeErrorCode::PayloadTooLarge);
        }
        Ok(())
    }

    /// Match and combine a route's input. Reject duplicate keys across sources.
    /// The host validates the resulting object against the signed input schema.
    pub fn input_for(&self, binding: &HttpBinding) -> Result<Map<String, Value>, BridgeErrorCode> {
        self.validate()?;
        if binding.method != self.method {
            return Err(BridgeErrorCode::NotFound);
        }
        let mut input = binding
            .path_params(&self.path)
            .ok_or(BridgeErrorCode::NotFound)?;
        if self
            .body
            .as_ref()
            .is_some_and(|body| super::request::serialized_len(body) > binding.body_limit())
        {
            return Err(BridgeErrorCode::PayloadTooLarge);
        }
        for fields in [&self.query, &self.body].into_iter().flatten() {
            for (key, value) in fields {
                if input.insert(key.clone(), value.clone()).is_some() {
                    return Err(BridgeErrorCode::InvalidParams);
                }
            }
        }
        Ok(input)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PluginBatchParams {
    #[schemars(length(min = 1, max = MAX_PLUGIN_BATCH_REQUESTS))]
    pub requests: Vec<PluginBatchGet>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PluginBatchGet {
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query: Option<Map<String, Value>>,
}

impl From<PluginBatchGet> for PluginHttpParams {
    fn from(request: PluginBatchGet) -> Self {
        Self {
            method: HttpMethod::Get,
            path: request.path,
            query: request.query,
            body: None,
            idempotency_key: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum PluginBatchItem {
    Success { result: PluginHttpResult },
    Failure { error: PluginHttpError },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PluginBatchResult {
    pub results: Vec<PluginBatchItem>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PluginHttpResult {
    #[schemars(range(min = 200, max = 299))]
    pub status: u16,
    /// HEAD and successful responses without a body return null.
    pub body: Value,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PluginHttpError {
    #[schemars(range(min = 400, max = 599))]
    pub status: u16,
    pub code: String,
    pub message: String,
    pub retryable: bool,
}

impl PluginHttpError {
    pub fn declared(error: &PluginErrorDeclaration, locale: &str) -> Option<Self> {
        Some(Self {
            status: error.status,
            code: error.code.clone(),
            message: error.message(locale)?.to_owned(),
            retryable: error.retryable,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum BridgeFailure {
    Http(PluginHttpError),
    Bridge(BridgeError),
}

impl From<BridgeError> for BridgeFailure {
    fn from(error: BridgeError) -> Self {
        Self::Bridge(error)
    }
}

impl From<PluginHttpError> for BridgeFailure {
    fn from(error: PluginHttpError) -> Self {
        Self::Http(error)
    }
}
