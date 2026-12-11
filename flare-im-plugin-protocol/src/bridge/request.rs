//! BridgeRequest: a typed request decoded and bounded from an envelope.
use super::*;

/// A decoded request.
#[derive(Debug, Clone, PartialEq)]
pub enum BridgeRequest {
    Hello(HelloParams),
    PluginHttp(PluginHttpParams),
    PluginBatch(PluginBatchParams),
    UiNavigate(UiNavigateParams),
    UiClose(UiCloseParams),
    UiSetTitle(UiSetTitleParams),
    UiToast(UiToastParams),
    UiConfirm(UiConfirmParams),
    UiResize(UiResizeParams),
    UiOpenExternal(UiOpenExternalParams),
    UiSaveState(UiSaveStateParams),
    HostCapability(HostCapabilityParams),
    PeopleResolve(PeopleResolveParams),
    MediaRead(MediaReadParams),
    StorageGet(StorageKeyParams),
    StorageSet(StorageSetParams),
    StorageRemove(StorageKeyParams),
    StorageKeys(StorageKeysParams),
    ClipboardWrite(ClipboardWriteParams),
    EventsSubscribe(EventsSubscribeParams),
    DiagLog(DiagLogParams),
    SealedRun(SealedRunParams),
    FlowStart(FlowStartParams),
    FlowComplete(FlowCompleteParams),
    UiViewProtected(UiViewProtectedParams),
}

pub(super) fn serialized_len(value: &impl Serialize) -> usize {
    serde_json::to_vec(value).map_or(usize::MAX, |bytes| bytes.len())
}

fn text_ok(text: &str, max: usize) -> bool {
    !text.trim().is_empty() && text.len() <= max && !text.chars().any(char::is_control)
}

/// Validates a bridge identifier, including command IDs and idempotency keys.
/// IDs contain 1–128 ASCII characters from `[A-Za-z0-9_.:-]`.
pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_BRIDGE_ID_BYTES
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.:-".contains(&b))
}

fn storage_key_ok(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= MAX_BRIDGE_STORAGE_KEY_BYTES
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.:/-".contains(&b))
}

fn operation_input_bounds(operation: &str, input: &impl Serialize) -> Result<(), BridgeErrorCode> {
    if operation.is_empty() || operation.len() > 192 {
        return Err(BridgeErrorCode::InvalidParams);
    }
    if serialized_len(input) > MAX_UI_ACTION_INPUT_BYTES {
        return Err(BridgeErrorCode::PayloadTooLarge);
    }
    Ok(())
}

fn bounded_flow_value(value: Option<&Value>) -> Result<(), BridgeErrorCode> {
    if value.is_some_and(|value| serialized_len(value) > MAX_UI_ACTION_INPUT_BYTES) {
        return Err(BridgeErrorCode::PayloadTooLarge);
    }
    Ok(())
}

fn parameter_fields(method: BridgeMethod) -> &'static [&'static str] {
    use BridgeMethod as M;
    match method {
        M::HostHello => &["sdk"],
        M::PluginHttp => &["method", "path", "query", "body", "idempotencyKey"],
        M::PluginBatch => &["requests"],
        M::SealedRun => &["operation", "input", "commandId"],
        M::FlowStart => &["pluginId", "flow", "input"],
        M::FlowComplete => &["output"],
        M::UiNavigate => &["page", "pluginId", "arguments", "bundleRoute"],
        M::UiClose => &["result"],
        M::UiSetTitle => &["title"],
        M::UiToast => &["message", "kind"],
        M::UiConfirm => &["title", "message", "confirmLabel", "destructive"],
        M::UiResize => &["height"],
        M::UiOpenExternal => &["url"],
        M::UiSaveState => &["state"],
        M::HostCapability => &["name", "params"],
        M::PeopleResolve => &["userIds"],
        M::MediaRead => &["fileId"],
        M::UiViewProtected => &["fileId", "upload"],
        M::StorageGet | M::StorageRemove => &["key"],
        M::StorageSet => &["key", "value"],
        M::StorageKeys => &["prefix"],
        M::ClipboardWrite => &["text"],
        M::EventsSubscribe => &["topics"],
        M::DiagLog => &["level", "message"],
    }
}

impl BridgeRequest {
    /// Reads and bounds the parameters of `method`.
    pub fn decode(method: BridgeMethod, params: Value) -> Result<Self, BridgeErrorCode> {
        let request = Self::read(method, params).ok_or(BridgeErrorCode::InvalidParams)?;
        request.validate()?;
        Ok(request)
    }

    /// The parameters of `method` as their derived `Deserialize` reads them.
    fn read(method: BridgeMethod, params: Value) -> Option<Self> {
        use BridgeMethod as M;
        let mut f = Fields::new(params, parameter_fields(method))?;
        Some(match method {
            M::HostHello => Self::Hello(HelloParams {
                sdk: f.opt_string("sdk")?,
            }),
            M::PluginHttp => Self::PluginHttp(PluginHttpParams {
                method: f.name("method", crate::manifest::HttpMethod::parse)?,
                path: f.string("path")?,
                query: f.opt_object("query")?,
                body: f.opt_object("body")?,
                idempotency_key: f.opt_string("idempotencyKey")?,
            }),
            M::PluginBatch => Self::PluginBatch(PluginBatchParams {
                requests: serde_json::from_value(f.value("requests")?).ok()?,
            }),
            M::SealedRun => Self::SealedRun(SealedRunParams {
                operation: f.string("operation")?,
                input: match f.value("input")? {
                    Value::Object(input) => input,
                    _ => return None,
                },
                command_id: f.string("commandId")?,
            }),
            M::FlowStart => Self::FlowStart(FlowStartParams {
                plugin_id: f.opt_string("pluginId")?,
                flow: f.string("flow")?,
                input: f.optional("input"),
            }),
            M::FlowComplete => Self::FlowComplete(FlowCompleteParams {
                output: f.optional("output"),
            }),
            M::UiViewProtected => Self::UiViewProtected(UiViewProtectedParams {
                file_id: f.string("fileId")?,
                upload: f.string("upload")?,
            }),
            M::UiNavigate => Self::UiNavigate(UiNavigateParams {
                page: f.opt_string("page")?,
                plugin_id: f.opt_string("pluginId")?,
                arguments: f.opt_object("arguments")?,
                bundle_route: f.opt_string("bundleRoute")?,
            }),
            M::UiClose => Self::UiClose(UiCloseParams {
                result: f.optional("result"),
            }),
            M::UiSetTitle => Self::UiSetTitle(UiSetTitleParams {
                title: f.string("title")?,
            }),
            M::UiToast => Self::UiToast(UiToastParams {
                message: f.string("message")?,
                kind: f.name_or("kind", UiToastKind::parse, UiToastKind::Info)?,
            }),
            M::UiConfirm => Self::UiConfirm(UiConfirmParams {
                title: f.string("title")?,
                message: f.opt_string("message")?,
                confirm_label: f.opt_string("confirmLabel")?,
                destructive: f.bool_or_false("destructive")?,
            }),
            M::UiResize => Self::UiResize(UiResizeParams {
                height: f.u32("height")?,
            }),
            M::UiOpenExternal => Self::UiOpenExternal(UiOpenExternalParams {
                url: f.string("url")?,
            }),
            M::UiSaveState => Self::UiSaveState(UiSaveStateParams {
                state: f.value("state")?,
            }),
            M::HostCapability => Self::HostCapability(HostCapabilityParams {
                name: f.name("name", NativeCapability::parse)?,
                params: f.optional("params"),
            }),
            M::PeopleResolve => Self::PeopleResolve(PeopleResolveParams {
                user_ids: f.strings("userIds")?,
            }),
            M::MediaRead => Self::MediaRead(MediaReadParams {
                file_id: f.string("fileId")?,
            }),
            M::StorageGet => Self::StorageGet(StorageKeyParams {
                key: f.string("key")?,
            }),
            M::StorageRemove => Self::StorageRemove(StorageKeyParams {
                key: f.string("key")?,
            }),
            M::StorageSet => Self::StorageSet(StorageSetParams {
                key: f.string("key")?,
                value: f.value("value")?,
            }),
            M::StorageKeys => Self::StorageKeys(StorageKeysParams {
                prefix: f.opt_string("prefix")?,
            }),
            M::ClipboardWrite => Self::ClipboardWrite(ClipboardWriteParams {
                text: f.string("text")?,
            }),
            M::EventsSubscribe => Self::EventsSubscribe(EventsSubscribeParams {
                topics: {
                    let mut topics = BTreeSet::new();
                    for topic in f.strings("topics")? {
                        topics.insert(BridgeEvent::parse(&topic)?);
                    }
                    topics
                },
            }),
            M::DiagLog => Self::DiagLog(DiagLogParams {
                level: f.name("level", DiagLevel::parse)?,
                message: f.string("message")?,
            }),
        })
    }

    pub fn method(&self) -> BridgeMethod {
        match self {
            Self::Hello(_) => BridgeMethod::HostHello,
            Self::PluginHttp(_) => BridgeMethod::PluginHttp,
            Self::PluginBatch(_) => BridgeMethod::PluginBatch,
            Self::UiNavigate(_) => BridgeMethod::UiNavigate,
            Self::UiClose(_) => BridgeMethod::UiClose,
            Self::UiSetTitle(_) => BridgeMethod::UiSetTitle,
            Self::UiToast(_) => BridgeMethod::UiToast,
            Self::UiConfirm(_) => BridgeMethod::UiConfirm,
            Self::UiResize(_) => BridgeMethod::UiResize,
            Self::UiOpenExternal(_) => BridgeMethod::UiOpenExternal,
            Self::UiSaveState(_) => BridgeMethod::UiSaveState,
            Self::HostCapability(_) => BridgeMethod::HostCapability,
            Self::PeopleResolve(_) => BridgeMethod::PeopleResolve,
            Self::MediaRead(_) => BridgeMethod::MediaRead,
            Self::StorageGet(_) => BridgeMethod::StorageGet,
            Self::StorageSet(_) => BridgeMethod::StorageSet,
            Self::StorageRemove(_) => BridgeMethod::StorageRemove,
            Self::StorageKeys(_) => BridgeMethod::StorageKeys,
            Self::ClipboardWrite(_) => BridgeMethod::ClipboardWrite,
            Self::EventsSubscribe(_) => BridgeMethod::EventsSubscribe,
            Self::DiagLog(_) => BridgeMethod::DiagLog,
            Self::SealedRun(_) => BridgeMethod::SealedRun,
            Self::FlowStart(_) => BridgeMethod::FlowStart,
            Self::FlowComplete(_) => BridgeMethod::FlowComplete,
            Self::UiViewProtected(_) => BridgeMethod::UiViewProtected,
        }
    }

    /// The bounds of each method's parameters.
    pub fn validate(&self) -> Result<(), BridgeErrorCode> {
        let ok = match self {
            Self::Hello(params) => params.sdk.as_deref().is_none_or(|sdk| text_ok(sdk, 64)),
            Self::PluginHttp(params) => return params.validate(),
            Self::PluginBatch(params) => {
                (1..=MAX_PLUGIN_BATCH_REQUESTS).contains(&params.requests.len())
            }
            Self::SealedRun(params) => {
                operation_input_bounds(&params.operation, &params.input)?;
                valid_id(&params.command_id)
            }
            Self::FlowStart(params) => {
                bounded_flow_value(params.input.as_ref())?;
                valid_flow_reference(params.plugin_id.as_deref(), &params.flow)
            }
            Self::FlowComplete(params) => return bounded_flow_value(params.output.as_ref()),
            Self::UiViewProtected(params) => {
                valid_id(&params.file_id) && crate::ui::valid_name(&params.upload)
            }
            Self::UiNavigate(params) => match (&params.page, &params.bundle_route) {
                (Some(page), None) => {
                    !page.is_empty()
                        && page.len() <= 192
                        && params.plugin_id.as_deref().is_none_or(|id| {
                            valid_plugin_target(id)
                                && crate::ui::valid_page_reference(Some(id), page)
                        })
                        && params.arguments.as_ref().is_none_or(|arguments| {
                            serialized_len(&Value::Object(arguments.clone()))
                                <= MAX_UI_ACTION_INPUT_BYTES
                        })
                }
                (None, Some(route)) => {
                    params.plugin_id.is_none()
                        && params.arguments.is_none()
                        && valid_bundle_route(route)
                }
                _ => false,
            },
            Self::UiClose(params) => params
                .result
                .as_ref()
                .is_none_or(|result| serialized_len(result) <= MAX_UI_ACTION_INPUT_BYTES),
            Self::UiSetTitle(params) => text_ok(&params.title, MAX_UI_TEXT_BYTES),
            Self::UiToast(params) => text_ok(&params.message, MAX_BRIDGE_MESSAGE_BYTES),
            Self::UiConfirm(params) => {
                text_ok(&params.title, MAX_UI_TEXT_BYTES)
                    && params
                        .message
                        .as_deref()
                        .is_none_or(|message| text_ok(message, MAX_BRIDGE_MESSAGE_BYTES))
                    && params
                        .confirm_label
                        .as_deref()
                        .is_none_or(|label| text_ok(label, 32))
            }
            Self::UiResize(params) => (1..=MAX_BRIDGE_RESIZE_HEIGHT).contains(&params.height),
            Self::UiOpenExternal(params) => is_https_url(&params.url),
            Self::UiSaveState(params) => {
                serialized_len(&params.state) <= MAX_BRIDGE_SAVED_STATE_BYTES
            }
            Self::HostCapability(params) => params.is_valid(),
            Self::PeopleResolve(params) => {
                !params.user_ids.is_empty()
                    && params.user_ids.len() <= MAX_BRIDGE_PEOPLE
                    && params.user_ids.iter().all(|id| valid_id(id))
            }
            Self::MediaRead(params) => valid_id(&params.file_id),
            Self::StorageGet(params) | Self::StorageRemove(params) => storage_key_ok(&params.key),
            Self::StorageSet(params) => {
                storage_key_ok(&params.key)
                    && !params.value.is_null()
                    && serialized_len(&params.value) <= MAX_BRIDGE_STORAGE_VALUE_BYTES
            }
            Self::StorageKeys(params) => params
                .prefix
                .as_deref()
                .is_none_or(|prefix| prefix.is_empty() || storage_key_ok(prefix)),
            Self::ClipboardWrite(params) => {
                !params.text.is_empty() && params.text.len() <= MAX_BRIDGE_CLIPBOARD_BYTES
            }
            Self::EventsSubscribe(params) => !params.topics.is_empty(),
            Self::DiagLog(params) => {
                !params.message.is_empty() && params.message.len() <= MAX_BRIDGE_DIAG_BYTES
            }
        };
        if ok {
            Ok(())
        } else {
            Err(BridgeErrorCode::InvalidParams)
        }
    }
}
