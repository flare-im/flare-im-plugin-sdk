//! Rejections a client can tell apart, and the plugin's `GenericResponse`.
//!
//! A definite rejection travels as `ok: false` with its `errorCode`, one of
//! the plugin contract's codes: Core passes a user or staff refusal on only
//! under a code the manifest declares (`plugin.<id>.<snake_case>`). A refusal
//! the kit raises itself ([`KitRefusal`]) goes out under the plugin's own code
//! for it, never a kit spelling. An unknown outcome (storage failed
//! mid-command) is a gRPC `UNAVAILABLE`: the caller retries with the same
//! command id instead of assuming nothing happened.
//! A rejection may explain itself to staff: its `errorMessage` is then a
//! JSON object of text per locale, otherwise `plugin command rejected`.
use flare_im_core_protocol_grpc::capability::GenericResponse;
use serde_json::Value;
use std::collections::BTreeMap;
use tonic::{Response, Status};

#[derive(Debug, thiserror::Error)]
pub enum KitError {
    #[error("invalid plugin request")]
    Invalid,
    #[error("plugin access denied")]
    Denied,
    #[error("command id reused with another request")]
    Conflict,
    #[error("not a member of the conversation")]
    NotMember,
    #[error("host resource bridge unavailable")]
    ResourceUnavailable,
    #[error("plugin data schema is incompatible with this binary")]
    IncompatibleSchema,
    #[error("plugin persistence unavailable")]
    Storage(#[from] sqlx::Error),
}

/// A refusal the kit raises on its own. Each plugin answers it under a code
/// of its contract ([`plugin_error!`]'s `kit`), or as an unknown outcome.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KitRefusal {
    Invalid,
    Denied,
    Conflict,
    NotMember,
    ResourceUnavailable,
    IncompatibleSchema,
}

impl KitError {
    /// The definite refusal; `None` for a storage failure, whose outcome is unknown.
    pub fn refusal(&self) -> Option<KitRefusal> {
        Some(match self {
            Self::Invalid => KitRefusal::Invalid,
            Self::Denied => KitRefusal::Denied,
            Self::Conflict => KitRefusal::Conflict,
            Self::NotMember => KitRefusal::NotMember,
            Self::ResourceUnavailable => KitRefusal::ResourceUnavailable,
            Self::IncompatibleSchema => KitRefusal::IncompatibleSchema,
            Self::Storage(_) => return None,
        })
    }
}

/// An error that may carry a definite rejection code.
pub trait Rejection: std::fmt::Display {
    /// `None` when the outcome is unknown.
    fn code(&self) -> Option<&'static str>;
    /// What staff read for the rejection, per locale (`zh-CN`, `en-US`):
    /// at most 4 locales of at most 300 characters without control or
    /// format characters (bidi controls, zero-width characters) or line and
    /// paragraph separators, at most 1024 bytes as the serialized object (the
    /// protocol's `rejection` convention; Core forwards no longer one). Empty:
    /// none.
    fn message(&self) -> Vec<(&'static str, &'static str)> {
        Vec::new()
    }
}
/// An HTTP-style failure delivered through capability dispatch. The manifest
/// provides the status, retry policy and localized text for a declared code.
/// One converted from a [`KitError`] keeps its [`KitRefusal`] until
/// [`crate::http::HttpService`] spells it with the plugin's code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("plugin call failed: {code}")]
pub struct PluginError {
    pub code: &'static str,
    pub status: u16,
    pub retryable: bool,
    outcome_unknown: bool,
    kit: Option<KitRefusal>,
}

impl PluginError {
    pub const fn new(code: &'static str, status: u16, retryable: bool) -> Self {
        Self {
            code,
            status,
            retryable,
            outcome_unknown: false,
            kit: None,
        }
    }

    /// The outcome is unknown: the caller retries with the same command id.
    pub const fn unknown() -> Self {
        Self {
            outcome_unknown: true,
            ..Self::new("UNAVAILABLE", 503, true)
        }
    }

    /// The kit refusal this stands for, not yet spelled with the plugin's code.
    pub(crate) fn kit(&self) -> Option<KitRefusal> {
        self.kit
    }
}

impl Rejection for PluginError {
    fn code(&self) -> Option<&'static str> {
        (!self.outcome_unknown).then_some(self.code)
    }
}

impl From<KitError> for PluginError {
    fn from(error: KitError) -> Self {
        match error.refusal() {
            Some(refusal) => Self {
                kit: Some(refusal),
                ..Self::new("KIT_REFUSAL", 500, false)
            },
            None => Self::unknown(),
        }
    }
}

impl From<sqlx::Error> for PluginError {
    fn from(error: sqlx::Error) -> Self {
        KitError::Storage(error).into()
    }
}

const PAYLOAD_TYPE: &str = "type.googleapis.com/flare.capability.v1.PayloadJson";

/// The response to one plugin call: the JSON result, a definite rejection with
/// its code, or `UNAVAILABLE` for an unknown outcome.
pub fn respond<E: Rejection>(
    request_id: &str,
    outcome: Result<Value, E>,
) -> Result<Response<GenericResponse>, Status> {
    match outcome {
        Ok(value) => Ok(Response::new(GenericResponse {
            ok: true,
            request_id: request_id.into(),
            payload: Some(prost_types::Any {
                type_url: PAYLOAD_TYPE.into(),
                value: serde_json::to_vec(&value)
                    .map_err(|_| Status::internal("plugin response encoding"))?,
            }),
            ..Default::default()
        })),
        Err(error) => match error.code() {
            Some(code) => {
                let message = error.message();
                Ok(Response::new(GenericResponse {
                    ok: false,
                    request_id: request_id.into(),
                    error_code: code.into(),
                    error_message: if message.is_empty() {
                        "plugin command rejected".into()
                    } else {
                        serde_json::to_string(&message.into_iter().collect::<BTreeMap<_, _>>())
                            .map_err(|_| Status::internal("plugin response encoding"))?
                    },
                    ..Default::default()
                }))
            }
            None => Err(Status::unavailable("plugin outcome unknown")),
        },
    }
}

/// Decode a call payload into its typed request; malformed is `Invalid`.
pub fn decode<T: serde::de::DeserializeOwned>(payload: &[u8]) -> Result<T, KitError> {
    serde_json::from_slice(payload).map_err(|_| KitError::Invalid)
}

/// Encode a typed result.
pub fn encode<T: serde::Serialize>(value: &T) -> Result<Value, KitError> {
    serde_json::to_value(value).map_err(|_| KitError::Invalid)
}

/// The plugin's `Error` and `Result`: a definite rejection from its contract's
/// `RejectionCode` (anything with `as_str()`), or a kit error. `kit` names the
/// plugin's `fn(KitRefusal) -> Option<RejectionCode>`: its code for each
/// refusal the kit raises, `None` to answer that one as an unknown outcome.
#[macro_export]
macro_rules! plugin_error {
    ($name:literal, $code:ty, http = $convert:path, kit = $kit:path) => {
        $crate::plugin_error!($name, $code, kit = $kit);
        impl From<Error> for $crate::PluginError {
            fn from(error: Error) -> Self {
                match error {
                    Error::Rejected(code) => $convert(code),
                    Error::Kit(error) => error
                        .refusal()
                        .and_then($kit)
                        .map_or_else($crate::PluginError::unknown, $convert),
                }
            }
        }
    };
    ($module:ident { $($name:ident = ($code:literal, $status:literal, $retryable:literal, { $($locale:literal => $message:literal),+ $(,)? });)+ }) => {
        pub mod $module {
            $(pub const $name: $crate::PluginError = $crate::PluginError::new($code, $status, $retryable);)+
            pub fn declarations() -> Vec<$crate::protocol::manifest::PluginErrorDeclaration> {
                vec![$($crate::protocol::manifest::PluginErrorDeclaration {
                    code: $name.code.into(), status: $name.status, retryable: $name.retryable,
                    messages: [$(($locale.into(), $message.into())),+].into(),
                }),+]
            }
        }
    };
    ($name:literal, $code:ty, kit = $kit:path) => {
        #[derive(Debug)]
        pub enum Error {
            Rejected($code),
            Kit($crate::KitError),
        }
        impl ::std::fmt::Display for Error {
            fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
                match self {
                    Self::Rejected(code) => {
                        write!(f, concat!($name, " command rejected: {}"), code.as_str())
                    }
                    Self::Kit(error) => ::std::fmt::Display::fmt(error, f),
                }
            }
        }
        impl ::std::error::Error for Error {
            fn source(&self) -> Option<&(dyn ::std::error::Error + 'static)> {
                match self {
                    Self::Rejected(_) => None,
                    Self::Kit(error) => ::std::error::Error::source(error),
                }
            }
        }
        impl From<$code> for Error {
            fn from(code: $code) -> Self {
                Self::Rejected(code)
            }
        }
        impl From<$crate::KitError> for Error {
            fn from(error: $crate::KitError) -> Self {
                Self::Kit(error)
            }
        }
        impl From<$crate::dispatch::sqlx::Error> for Error {
            fn from(error: $crate::dispatch::sqlx::Error) -> Self {
                Self::Kit($crate::KitError::Storage(error))
            }
        }
        impl $crate::Rejection for Error {
            fn code(&self) -> Option<&'static str> {
                match self {
                    Self::Rejected(code) => Some(code.as_str()),
                    Self::Kit(error) => error.refusal().and_then($kit).map(|code| code.as_str()),
                }
            }
        }
        pub type Result<T> = ::std::result::Result<T, Error>;
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    mod generated {
        use crate::{KitRefusal, PluginError};
        #[derive(Debug, Clone, Copy)]
        pub enum Code {
            Closed,
            Invalid,
            NotMember,
        }
        impl Code {
            pub fn as_str(&self) -> &'static str {
                match self {
                    Self::Closed => "plugin.poll.closed",
                    Self::Invalid => "plugin.poll.invalid_request",
                    Self::NotMember => "plugin.poll.not_conversation_member",
                }
            }
        }
        /// Denied stays an unknown outcome here, to show a plugin may choose that.
        pub fn kit_code(refusal: KitRefusal) -> Option<Code> {
            match refusal {
                KitRefusal::Invalid => Some(Code::Invalid),
                KitRefusal::NotMember => Some(Code::NotMember),
                _ => None,
            }
        }
        pub fn into_http(code: Code) -> PluginError {
            PluginError::new(code.as_str(), 409, false)
        }
        crate::plugin_error!("poll", Code, http = into_http, kit = kit_code);
    }

    crate::plugin_error! {
        declared {
            INVALID_TITLE = ("plugin.orders.invalid_title", 422, false, {
                "en-US" => "Invalid title", "zh-CN" => "标题无效"
            });
        }
    }

    #[test]
    fn manifest_and_handler_share_the_declared_error() {
        let error = declared::INVALID_TITLE;
        let declarations = declared::declarations();
        assert_eq!(declarations[0].code, error.code);
        assert_eq!(declarations[0].status, error.status);
        assert_eq!(declarations[0].retryable, error.retryable);
        assert_eq!(declarations[0].message("zh-CN"), Some("标题无效"));
    }

    #[test]
    fn plugin_errors_keep_their_rejection_and_storage_codes() {
        use generated::{Code, Error, Result};
        let reject = || -> Result<()> { Err(Code::Closed.into()) };
        let Err(rejected) = reject() else {
            panic!("a rejection")
        };
        assert_eq!(rejected.code(), Some("plugin.poll.closed"));
        assert_eq!(
            rejected.to_string(),
            "poll command rejected: plugin.poll.closed"
        );
        // A kit refusal goes out under the plugin's code, or as the unknown
        // outcome the plugin chose for it; never under a kit spelling.
        assert_eq!(
            Error::from(KitError::NotMember).code(),
            Some("plugin.poll.not_conversation_member")
        );
        assert_eq!(Error::from(KitError::Denied).code(), None);
        assert_eq!(Error::from(sqlx::Error::RowNotFound).code(), None);
        let http = PluginError::from(Error::from(KitError::NotMember));
        assert_eq!(http.code(), Some("plugin.poll.not_conversation_member"));
        assert_eq!(
            PluginError::from(Error::from(KitError::Denied)).code(),
            None
        );
    }
    #[test]
    fn definite_rejections_carry_codes_and_unknown_outcomes_do_not() {
        use generated::Error;
        let refusals = [
            KitError::Invalid,
            KitError::Denied,
            KitError::Conflict,
            KitError::NotMember,
            KitError::ResourceUnavailable,
            KitError::IncompatibleSchema,
        ]
        .map(|e| format!("{:?}", e.refusal().unwrap()));
        assert_eq!(
            refusals
                .iter()
                .collect::<std::collections::BTreeSet<_>>()
                .len(),
            refusals.len()
        );
        assert_eq!(KitError::Storage(sqlx::Error::PoolClosed).refusal(), None);
        let rejected = respond::<Error>("r1", Err(KitError::NotMember.into()))
            .unwrap()
            .into_inner();
        assert!(!rejected.ok);
        assert_eq!(rejected.error_code, "plugin.poll.not_conversation_member");
        assert_eq!(rejected.request_id, "r1");
        let unknown = respond::<Error>("r1", Err(sqlx::Error::PoolClosed.into()));
        assert_eq!(unknown.unwrap_err().code(), tonic::Code::Unavailable);
        let ok = respond::<Error>("r1", Ok(serde_json::json!({"a": 1})))
            .unwrap()
            .into_inner();
        assert!(ok.ok);
        assert_eq!(ok.payload.unwrap().value, br#"{"a":1}"#);
    }

    #[test]
    fn a_rejection_with_an_explanation_carries_it_in_each_language() {
        struct Fixed;
        impl std::fmt::Display for Fixed {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("node fixed")
            }
        }
        impl Rejection for Fixed {
            fn code(&self) -> Option<&'static str> {
                Some("NODE_FIXED")
            }
            fn message(&self) -> Vec<(&'static str, &'static str)> {
                vec![
                    ("zh-CN", "触发条件不能移动。"),
                    ("en-US", "The trigger cannot move."),
                ]
            }
        }
        let rejected = respond::<Fixed>("r1", Err(Fixed)).unwrap().into_inner();
        assert!(!rejected.ok);
        assert_eq!(rejected.error_code, "NODE_FIXED");
        assert_eq!(
            rejected.error_message,
            r#"{"en-US":"The trigger cannot move.","zh-CN":"触发条件不能移动。"}"#
        );
        let plain = respond::<generated::Error>("r1", Err(generated::Code::Closed.into()))
            .unwrap()
            .into_inner();
        assert_eq!(plain.error_message, "plugin command rejected");
    }
}
