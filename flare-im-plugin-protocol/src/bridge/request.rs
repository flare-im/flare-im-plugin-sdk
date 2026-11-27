//! BridgeRequest: a typed request decoded and bounded from an envelope.
use super::*;

/// A decoded request.
#[derive(Debug, Clone, PartialEq)]
pub enum BridgeRequest {
    Hello(HelloParams),
    PluginQuery(PluginQueryParams),
    PluginCommand(PluginCommandParams),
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
}

fn serialized_len(value: &Value) -> usize {
    serde_json::to_vec(value).map_or(usize::MAX, |bytes| bytes.len())
}

fn text_ok(text: &str, max: usize) -> bool {
    !text.trim().is_empty() && text.len() <= max && !text.chars().any(char::is_control)
}

fn id_ok(id: &str) -> bool {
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

fn operation_input_ok(operation: &str, input: &Value) -> Result<(), BridgeErrorCode> {
    if operation.is_empty() || operation.len() > 192 || !input.is_object() {
        return Err(BridgeErrorCode::InvalidParams);
    }
    if serialized_len(input) > MAX_UI_ACTION_INPUT_BYTES {
        return Err(BridgeErrorCode::PayloadTooLarge);
    }
    Ok(())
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
        let known: &[&str] = match method {
            M::HostHello => &["sdk"],
            M::PluginQuery => &["operation", "input"],
            M::PluginCommand => &["operation", "input", "commandId"],
            M::UiNavigate => &["page", "arguments", "bundleRoute"],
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
            M::StorageGet | M::StorageRemove => &["key"],
            M::StorageSet => &["key", "value"],
            M::StorageKeys => &["prefix"],
            M::ClipboardWrite => &["text"],
            M::EventsSubscribe => &["topics"],
            M::DiagLog => &["level", "message"],
        };
        let mut f = Fields::new(params, known)?;
        Some(match method {
            M::HostHello => Self::Hello(HelloParams {
                sdk: f.opt_string("sdk")?,
            }),
            M::PluginQuery => Self::PluginQuery(PluginQueryParams {
                operation: f.string("operation")?,
                input: f.value_or("input", empty_object),
            }),
            M::PluginCommand => Self::PluginCommand(PluginCommandParams {
                operation: f.string("operation")?,
                input: f.value_or("input", empty_object),
                command_id: f.opt_string("commandId")?,
            }),
            M::UiNavigate => Self::UiNavigate(UiNavigateParams {
                page: f.opt_string("page")?,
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
            Self::PluginQuery(_) => BridgeMethod::PluginQuery,
            Self::PluginCommand(_) => BridgeMethod::PluginCommand,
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
        }
    }

    /// The bounds of each method's parameters.
    pub fn validate(&self) -> Result<(), BridgeErrorCode> {
        let ok = match self {
            Self::Hello(params) => params.sdk.as_deref().is_none_or(|sdk| text_ok(sdk, 64)),
            Self::PluginQuery(params) => {
                return operation_input_ok(&params.operation, &params.input);
            }
            Self::PluginCommand(params) => {
                operation_input_ok(&params.operation, &params.input)?;
                params.command_id.as_deref().is_none_or(id_ok)
            }
            Self::UiNavigate(params) => match (&params.page, &params.bundle_route) {
                (Some(page), None) => {
                    !page.is_empty()
                        && page.len() <= 192
                        && params.arguments.as_ref().is_none_or(|arguments| {
                            serialized_len(&Value::Object(arguments.clone()))
                                <= MAX_UI_ACTION_INPUT_BYTES
                        })
                }
                (None, Some(route)) => params.arguments.is_none() && valid_bundle_route(route),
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
            Self::HostCapability(params) => params
                .params
                .as_ref()
                .is_none_or(|params| params.is_object() && serialized_len(params) <= 4096),
            Self::PeopleResolve(params) => {
                !params.user_ids.is_empty()
                    && params.user_ids.len() <= MAX_BRIDGE_PEOPLE
                    && params.user_ids.iter().all(|id| id_ok(id))
            }
            Self::MediaRead(params) => id_ok(&params.file_id),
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
