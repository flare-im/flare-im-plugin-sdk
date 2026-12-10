//! Native capabilities and their parameters, and audiences.
use super::*;

/// A capability the host provides to every plugin, named for what it does,
/// never for who uses it. Secrets stay in the host: a plugin gets a result
/// its server can verify (a `fileId` or a completed operation result).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum NativeCapability {
    SelectImage,
    SelectFile,
    Camera,
    /// Scan one QR code with a host-owned camera or image picker.
    ScanCode,
    Microphone,
    ClipboardWrite,
    /// Host-owned verification. Secrets remain in an ephemeral host flow.
    Reauthenticate,
    /// The host frames, compresses and strips an identity document photo,
    /// uploads it privately and writes `{fileId}` into a `document` input.
    DocumentCapture,
    /// One position fix, confirmed by the viewer each time, truncated to the
    /// declared precision and written into a `location` input of the same
    /// precision ([`UiLocationValue`]).
    LocationOnce,
    /// A host-held audio/video session; signalling goes through plugin
    /// operations.
    RtcSession,
}
impl NativeCapability {
    /// Every capability, in declaration order: the vocabulary source of
    /// [`engine_vocabulary`].
    pub const ALL: &'static [Self] = &[
        Self::SelectImage,
        Self::SelectFile,
        Self::Camera,
        Self::ScanCode,
        Self::Microphone,
        Self::ClipboardWrite,
        Self::Reauthenticate,
        Self::DocumentCapture,
        Self::LocationOnce,
        Self::RtcSession,
    ];
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|known| known.name() == name)
    }
    /// The wire name (`selectImage`, ...).
    pub fn name(self) -> &'static str {
        match self {
            Self::SelectImage => "selectImage",
            Self::SelectFile => "selectFile",
            Self::Camera => "camera",
            Self::ScanCode => "scanCode",
            Self::Microphone => "microphone",
            Self::ClipboardWrite => "clipboardWrite",
            Self::Reauthenticate => "reauthenticate",
            Self::DocumentCapture => "documentCapture",
            Self::LocationOnce => "locationOnce",
            Self::RtcSession => "rtcSession",
        }
    }
    /// The input kinds an action's `into` may name: what the result is
    /// written to. Empty: the capability takes no `into`.
    pub fn into_kinds(self) -> &'static [UiInputKind] {
        match self {
            Self::SelectImage | Self::Camera => &[UiInputKind::Image, UiInputKind::File],
            Self::SelectFile | Self::Microphone => &[UiInputKind::File],
            Self::DocumentCapture => &[UiInputKind::Document],
            Self::LocationOnce => &[UiInputKind::Location],
            _ => &[],
        }
    }
    /// Whether a declared action may target the capability with `params` and
    /// `into`: `documentCapture` and `locationOnce` take their parameters and
    /// an `into`; `rtcSession` takes its parameters; the others take none;
    /// `scanCode` is never a declared target.
    pub fn accepts(self, params: Option<&NativeParams>, into: Option<&str>) -> bool {
        let into_ok = match into {
            None => !self.needs_into(),
            Some(id) => !self.into_kinds().is_empty() && valid_name(id),
        };
        into_ok
            && match (self, params) {
                (Self::ScanCode, _) => false,
                (Self::DocumentCapture, Some(NativeParams::DocumentCapture(_))) => true,
                (Self::LocationOnce, Some(NativeParams::LocationOnce(_))) => true,
                (Self::RtcSession, Some(NativeParams::RtcSession(p))) => p.is_valid(),
                (Self::DocumentCapture | Self::LocationOnce | Self::RtcSession, _) => false,
                (_, params) => params.is_none(),
            }
    }
    /// Whether the capability only writes into an input, so a target of it
    /// names one (`documentCapture`, `locationOnce`).
    pub fn needs_into(self) -> bool {
        matches!(self, Self::DocumentCapture | Self::LocationOnce)
    }
    /// Capabilities an application approves like a permission: they enter the
    /// permission difference of an upgrade request.
    pub fn is_sensitive(self) -> bool {
        matches!(
            self,
            Self::ScanCode
                | Self::Microphone
                | Self::DocumentCapture
                | Self::LocationOnce
                | Self::RtcSession
        )
    }
    /// Whether the host asks the viewer's consent the first time a plugin
    /// uses the capability. Picking a file or an image, writing the
    /// clipboard and answering a verification prompt are the viewer's own
    /// gestures and need none.
    pub fn needs_consent(self) -> bool {
        !matches!(
            self,
            Self::SelectImage | Self::SelectFile | Self::ClipboardWrite | Self::Reauthenticate
        )
    }
}
/// The parameters of a native capability target, one shape per capability
/// ([`NativeCapability::accepts`]). Each shape has a required field of its
/// own, so a value reads as at most one of them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum NativeParams {
    DocumentCapture(DocumentCaptureParams),
    LocationOnce(LocationOnceParams),
    RtcSession(RtcSessionParams),
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DocumentCaptureParams {
    /// Must equal the `side` of the `document` input named by `into`.
    pub side: UiDocumentSide,
}
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum UiLocationPrecision {
    /// About a kilometre: a city, a district.
    Coarse,
    /// As precise as the device gives, for a check-in at a place.
    Fine,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LocationOnceParams {
    /// The host truncates the fix to this precision before the plugin sees it.
    pub precision: UiLocationPrecision,
}
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum UiRtcMedia {
    Audio,
    Video,
    Screen,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RtcSessionParams {
    /// What the session may carry (`1..=3`, unique).
    pub media: Vec<UiRtcMedia>,
}
impl RtcSessionParams {
    pub fn is_valid(&self) -> bool {
        let unique: BTreeSet<_> = self.media.iter().collect();
        !self.media.is_empty() && unique.len() == self.media.len()
    }
}
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "lowercase")]
pub enum UiConversationType {
    Single,
    Group,
}
/// Roles per [`UiAudience::conversation_roles`].
pub const MAX_UI_AUDIENCE_ROLES: usize = 16;
/// Who sees a composer-action entry. An empty list admits everyone.
/// `conversationRoles` are opaque role ids the business layer gives its
/// members in a group conversation (for example `owner`, `admin`, `member`);
/// they apply in group conversations only, and the host matches them against
/// the viewer's roles there without interpreting them.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiAudience {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub conversation_types: Vec<UiConversationType>,
    /// `1..=16` unique ids, each `[a-z][a-z0-9_-]*` of at most 32 bytes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub conversation_roles: Vec<String>,
}
impl UiAudience {
    pub fn validate(&self) -> Result<()> {
        let types: BTreeSet<_> = self.conversation_types.iter().collect();
        let roles: BTreeSet<_> = self.conversation_roles.iter().collect();
        if types.len() != self.conversation_types.len()
            || roles.len() != self.conversation_roles.len()
            || self.conversation_roles.len() > MAX_UI_AUDIENCE_ROLES
            || !self
                .conversation_roles
                .iter()
                .all(|role| valid_audience_role(role))
            || (!self.conversation_roles.is_empty()
                && self.conversation_types == [UiConversationType::Single])
        {
            return Err(ProtocolError::Denied("invalid UI audience"));
        }
        Ok(())
    }
    /// Whether the entry is shown in a conversation of `conversation` type to a
    /// viewer holding `roles` there (empty when the host does not know them; a
    /// group entry restricted by role is then hidden).
    pub fn admits(&self, conversation: UiConversationType, roles: &[&str]) -> bool {
        (self.conversation_types.is_empty() || self.conversation_types.contains(&conversation))
            && (conversation != UiConversationType::Group
                || self.conversation_roles.is_empty()
                || roles
                    .iter()
                    .any(|role| self.conversation_roles.iter().any(|wanted| wanted == role)))
    }
}
fn valid_audience_role(role: &str) -> bool {
    let bytes = role.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 32
        && bytes[0].is_ascii_lowercase()
        && bytes
            .iter()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-'))
}
