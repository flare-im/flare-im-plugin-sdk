//! A plugin card's conversation preview by language (`UiCatalog::previews`).
use flare_im_plugin_sdk_protocol::{
    manifest::{ClientPlatform, UiContributionKind},
    state::SharedState,
    ui::*,
};
use serde_json::json;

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
                    "title": "通话", "fields": [], "actions": [],
                    "blocks": [
                        {"kind": "status", "path": "/state",
                         "values": {"ringing": status("呼叫中"), "ended": status("已结束")}},
                        {"kind": "status", "path": "/endReason",
                         "hiddenWhen": [{"path": "/endReason", "exists": true, "negate": true}],
                         "values": {"declined": status("已拒绝")}}
                    ],
                    "translations": {"en-US": {"title": "Call", "fields": [], "actions": {},
                        "texts": {"语音通话": "Voice call", "呼叫中": "Calling", "已结束": "Ended",
                                  "已拒绝": "Declined"}}}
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
        payload: json!({"callId": "c-1", "state": "ringing"}),
        display_name: Some("Flare Calls".into()),
    }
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
