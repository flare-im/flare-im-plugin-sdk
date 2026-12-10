//! Kit icon names shared by manifest validation and the JSON Schema.

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use std::borrow::Cow;

/// The semantic icon names in the four design kits, in their contract order.
pub const KIT_ICONS: [&str; 113] = [
    "search",
    "send",
    "more",
    "back",
    "close",
    "check",
    "add",
    "remove",
    "edit",
    "delete",
    "heart",
    "comment",
    "chats",
    "moments",
    "share",
    "camera",
    "image",
    "location",
    "mic",
    "phone",
    "video",
    "settings",
    "person",
    "people",
    "person-add",
    "star",
    "download",
    "link",
    "emoji",
    "file",
    "folder",
    "notification",
    "mute",
    "copy",
    "forward",
    "reply",
    "refresh",
    "chevron-down",
    "chevron-right",
    "arrow-down",
    "warning",
    "info",
    "success",
    "error",
    "calendar",
    "clock",
    "eye",
    "eye-off",
    "lock",
    "qr",
    "block",
    "tag",
    "announcement",
    "theme",
    "language",
    "devices",
    "logout",
    "pin",
    "poll",
    "recall",
    "unpin",
    "merge-forward",
    "multi-select",
    "quote",
    "reaction",
    "translate",
    "mention",
    "read",
    "mark",
    "rich-text",
    "attachment",
    "mark-unread",
    "archive",
    "unarchive",
    "clear-history",
    "mic-off",
    "camera-off",
    "speaker",
    "speaker-off",
    "end-call",
    "switch-camera",
    "screen-share",
    "play",
    "pause",
    "expand",
    "collapse",
    "zoom-in",
    "zoom-out",
    "rotate",
    "group",
    "admin",
    "remove-member",
    "transfer-owner",
    "silence",
    "report",
    "chevron-up",
    "chevron-left",
    "keyboard",
    "mini-app",
    "pin-self",
    "diagnostics",
    "card",
    "id",
    "join-request",
    "storage",
    "red-packet",
    "plugin",
    "locate",
    "wallet",
    "scan",
    "flashlight",
    "chart",
    "gift",
];

/// Whether `value` is a name in the design kit's icon registry.
pub fn is_kit_icon(value: &str) -> bool {
    KIT_ICONS.contains(&value)
}

pub(crate) fn validate_kit_icon(icon: Option<&str>, field: &str) -> crate::Result<()> {
    super::ensure(
        icon.is_none_or(is_kit_icon),
        field,
        "expected a kit icon name",
    )
}

struct KitIcon;

impl JsonSchema for KitIcon {
    fn schema_name() -> Cow<'static, str> {
        "KitIcon".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({"type": "string", "enum": KIT_ICONS.as_slice()})
    }
}

pub(crate) fn kit_icon_schema(generator: &mut SchemaGenerator) -> Schema {
    generator.subschema_for::<Option<KitIcon>>()
}
