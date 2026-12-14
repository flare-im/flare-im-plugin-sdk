//! A plugin card's conversation preview by language (`UiCatalog::previews`).
use flare_im_plugin_sdk_protocol::{
    manifest::{ClientPlatform, UiContributionKind},
    state::SharedState,
    ui::*,
};
use serde_json::json;
use std::collections::BTreeMap;

fn catalog() -> UiCatalog {
    let status = |label: &str| json!({"label": label, "tone": "neutral"});
    serde_json::from_value(json!({
        "appId": "t1", "version": 1, "validUntilMs": 10_000,
        "plugins": [{
            "pluginId": "example.call", "version": "1.0.0",
            "manifestDigest": format!("sha256:{}", "0".repeat(64)), "grantRevision": 1,
            "extensions": {"platforms": ["android"], "contributions": [{
                "id": "example.call.card", "kind": "message-content", "schemaVersion": 1,
                "entityPath": "/callId", "requiredPermissions": [],
                "schema": {
                    "title": "通话", "actions": [],
                    "fields": [{"label": "类型", "path": "/media",
                                "values": {"audio": "语音通话", "video": "视频通话"}}],
                    "blocks": [
                        {"kind": "status", "path": "/state",
                         "values": {"ringing": status("呼叫中"), "ended": status("已结束")}},
                        {"kind": "status", "path": "/endReason",
                         "hiddenWhen": [{"path": "/endReason", "exists": true, "negate": true}],
                         "values": {"declined": status("已拒绝"), "completed": status("已接通")}}
                    ],
                    "translations": {"en-US": {"title": "Call", "fields": ["Type"], "actions": {},
                        "texts": {"语音通话": "Voice call", "视频通话": "Video call", "呼叫中": "Calling",
                                  "已结束": "Ended", "已拒绝": "Declined", "已接通": "Answered"}}}
                }
            }]},
            "operations": []
        }]
    }))
    .unwrap()
}
fn context() -> UiRenderContext<'static> {
    UiRenderContext {
        app: "t1",
        platform: ClientPlatform::Android,
        kind: UiContributionKind::MessageContent,
        locale: "",
        viewer: "u1",
        now_ms: 1,
    }
}
fn card(summary: &str) -> PluginMessage {
    PluginMessage {
        plugin_id: "example.call".into(),
        contribution_id: "example.call.card".into(),
        schema_version: 1,
        summary: summary.into(),
        payload: json!({"callId": "c-1", "state": "ringing", "media": "audio"}),
        display_name: Some("Flare Calls".into()),
    }
}

fn completed_preview(
    catalog: &UiCatalog,
    message: &PluginMessage,
    media: &str,
) -> BTreeMap<String, String> {
    let state = SharedState {
        entity: "c-1".into(),
        version: 3,
        values: serde_json::from_value(json!({
            "media": media, "state": "ended", "endReason": "completed"
        }))
        .unwrap(),
    };
    let layers = UiStateLayers {
        shared: Some(&state),
        local: None,
    };
    catalog.previews(message, layers, context())
}

#[test]
fn a_preview_follows_a_switch_to_video_on_the_same_card() {
    let message = card("语音通话");
    let lines = completed_preview(&catalog(), &message, "video");
    assert_eq!(lines[""], "[通话] 视频通话 · 已接通");
    assert_eq!(lines["en-US"], "[Call] Video call · Answered");
    assert_eq!(message.payload["media"], "audio");
    assert_eq!(message.summary, "语音通话");
}

#[test]
fn a_bracketed_field_label_has_one_prefix_before_and_after_a_switch() {
    let message = card("[语音通话]");
    let catalog = catalog();
    let original = catalog.previews(&message, UiStateLayers::default(), context());
    assert_eq!(original[""], "[通话] 语音通话 · 呼叫中");
    assert_eq!(original["en-US"], "[Call] Voice call · Calling");
    let lines = completed_preview(&catalog, &message, "video");
    assert_eq!(lines[""], "[通话] 视频通话 · 已接通");
    assert_eq!(lines["en-US"], "[Call] Video call · Answered");
}

#[test]
fn a_field_translation_takes_precedence_over_the_general_text() {
    let mut catalog = catalog();
    let schema = &mut catalog.plugins[0].extensions.contributions[0].schema;
    schema.translations.get_mut("en-US").unwrap().values.insert(
        "/media".into(),
        [("video".into(), "Video chat".into())].into(),
    );
    let lines = completed_preview(&catalog, &card("语音通话"), "video");
    assert_eq!(lines["en-US"], "[Call] Video chat · Answered");
}

#[test]
fn a_preview_preserves_free_text_and_never_exposes_an_unmapped_value() {
    let catalog = catalog();
    for summary in ["项目讨论", "[项目讨论]", "[语音通话] 项目讨论"] {
        let lines = completed_preview(&catalog, &card(summary), "video");
        assert_eq!(lines[""], format!("[通话] {summary} · 已接通"));
    }
    let lines = completed_preview(&catalog, &card("语音通话"), "unmapped");
    assert_eq!(lines[""], "[通话] 语音通话 · 已接通");
    assert_eq!(lines["en-US"], "[Call] Voice call · Answered");
}

#[test]
fn matching_two_fields_leaves_the_summary_unchanged() {
    let mut catalog = catalog();
    let schema = &mut catalog.plugins[0].extensions.contributions[0].schema;
    let mut second = schema.fields[0].clone();
    second.path = "/initialMedia".into();
    schema.fields.push(second);
    schema
        .translations
        .get_mut("en-US")
        .unwrap()
        .fields
        .push("Initial type".into());
    let mut message = card("语音通话");
    message.payload["initialMedia"] = json!("audio");
    let lines = completed_preview(&catalog, &message, "video");
    assert_eq!(lines[""], "[通话] 语音通话 · 已接通");
}

#[test]
fn a_card_preview_follows_the_language_and_the_shared_state() {
    let catalog = catalog();
    let message = card("语音通话");
    let ringing = catalog.previews(&message, UiStateLayers::default(), context());
    assert_eq!(ringing[""], "[通话] 语音通话 · 呼叫中");
    assert_eq!(ringing["en-US"], "[Call] Voice call · Calling");
    assert_eq!(ringing.len(), 2);

    let declined = SharedState {
        entity: "c-1".into(),
        version: 2,
        values: serde_json::from_value(json!({"state": "ended", "endReason": "declined"})).unwrap(),
    };
    let layers = UiStateLayers {
        shared: Some(&declined),
        local: None,
    };
    let ended = catalog.previews(&message, layers, context());
    assert_eq!(ended[""], "[通话] 语音通话 · 已拒绝");
    assert_eq!(ended["en-US"], "[Call] Voice call · Declined");

    // A summary the document does not translate stays as sent; an unmapped value adds nothing.
    let other = SharedState {
        values: serde_json::from_value(json!({"state": "unknown"})).unwrap(),
        ..declined.clone()
    };
    let layers = UiStateLayers {
        shared: Some(&other),
        local: None,
    };
    assert_eq!(
        catalog.previews(&card("新通话"), layers, context())["en-US"],
        "[Call] 新通话"
    );
}

#[test]
fn a_card_that_does_not_resolve_has_no_preview() {
    let mut message = card("语音通话");
    message.plugin_id = "example.other".into();
    assert!(
        catalog()
            .previews(&message, UiStateLayers::default(), context())
            .is_empty()
    );
}
