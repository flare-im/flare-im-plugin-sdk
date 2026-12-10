use std::collections::BTreeSet;

use flare_im_plugin_sdk_protocol::{
    PluginManifest,
    manifest::{KIT_ICONS, is_kit_icon},
    ui::{
        UiBlock, engine_vocabulary,
        lenient::{Prepared, prepare_contribution},
    },
};
use serde_json::{Value, json};

#[test]
fn kit_icons_match_the_shared_contract_order() {
    let expected = "
search send more back close check add remove edit delete heart comment chats moments
share camera image location mic phone video settings person people person-add star
download link emoji file folder notification mute copy forward reply refresh
chevron-down chevron-right arrow-down warning info success error calendar clock eye
eye-off lock qr block tag announcement theme language devices logout pin poll recall
unpin merge-forward multi-select quote reaction translate mention read mark rich-text
attachment mark-unread archive unarchive clear-history mic-off camera-off speaker
speaker-off end-call switch-camera screen-share play pause expand collapse zoom-in
zoom-out rotate group admin remove-member transfer-owner silence report chevron-up
chevron-left keyboard mini-app pin-self diagnostics card id join-request storage
red-packet plugin locate wallet scan flashlight chart gift
    ";
    assert_eq!(KIT_ICONS.len(), 113);
    assert!(KIT_ICONS.into_iter().eq(expected.split_whitespace()));
    assert_eq!(KIT_ICONS.into_iter().collect::<BTreeSet<_>>().len(), 113);
    for name in KIT_ICONS {
        assert!(is_kit_icon(name), "{name}");
        assert!(
            name.split('-').all(|part| {
                !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_lowercase())
            }),
            "{name}",
        );
    }
    assert!(!is_kit_icon("rocket"));
}

#[test]
fn manifests_reject_unknown_icons_at_every_kit_surface() {
    let manifest: Value =
        serde_json::from_str(include_str!("fixtures/plugin-ui-v2-manifest.json")).unwrap();
    for path in [
        "/clientExtensions/contributions/0/icon",
        "/clientExtensions/contributions/0/schema/actions/0/icon",
        "/admin/navigation/0/icon",
        "/admin/pages/0/document/actions/0/icon",
        "/admin/pages/0/document/blocks/0/icon",
    ] {
        let (parent, field) = path.rsplit_once('/').unwrap();
        let mut raw = manifest.clone();
        let parse = |raw: &Value| PluginManifest::from_json(&serde_json::to_vec(raw).unwrap());
        raw.pointer_mut(parent).unwrap()[field] = json!("chart");
        parse(&raw).unwrap_or_else(|error| panic!("{path}: {error}"));
        raw.pointer_mut(parent).unwrap()[field] = json!("rocket");
        let error = parse(&raw).unwrap_err().to_string();
        assert!(
            error.contains("expected a kit icon name"),
            "{path}: {error}"
        );
    }
}

#[test]
fn catalog_reading_omits_unknown_icons_and_keeps_the_surfaces() {
    let raw = json!({
        "kind": "page", "id": "example.poll.page", "schemaVersion": 1,
        "schema": {
            "title": "Polls",
            "actions": [
                {"id": "first", "label": "First", "icon": "rocket",
                 "target": {"kind": "operation", "operation": "example.poll.first"}},
                {"id": "second", "label": "Second", "icon": "gift",
                 "target": {"kind": "operation", "operation": "example.poll.second"}}
            ],
            "blocks": [{"kind": "rows", "source": "example.poll.list", "path": "/items",
                        "keyPath": "/id", "columns": [{"label": "Name", "path": "/name"}],
                        "icon": "rocket"}]
        },
        "icon": "rocket"
    });
    let vocabulary = engine_vocabulary();
    let Prepared::Ready(contribution) = prepare_contribution(&raw, &vocabulary) else {
        panic!("page with unknown icons must stay readable");
    };
    contribution.schema.validate().unwrap();
    assert_eq!(contribution.icon, None);
    assert_eq!(contribution.schema.actions[0].icon, None);
    assert_eq!(contribution.schema.actions[1].icon.as_deref(), Some("gift"));
    let UiBlock::Rows(rows) = &contribution.schema.blocks[0] else {
        panic!("rows block must stay readable");
    };
    assert_eq!(rows.icon, None);

    let mut unreadable = raw;
    unreadable["schema"]["inputs"] = json!([{"kind": "future"}]);
    let Prepared::Upgrade(contribution) = prepare_contribution(&unreadable, &vocabulary) else {
        panic!("unreadable page must show its upgrade placeholder");
    };
    assert_eq!(contribution.icon, None);
}

#[test]
fn manifest_schema_shares_the_kit_icon_enum() {
    let schema = serde_json::to_value(schemars::schema_for!(PluginManifest)).unwrap();
    assert_eq!(schema["$defs"]["KitIcon"]["enum"], json!(&KIT_ICONS[..]));
    for path in [
        "/$defs/UiContribution/properties/icon",
        "/$defs/AdminNavigation/properties/icon",
        "/$defs/UiAction/properties/icon",
    ] {
        let alternatives = schema.pointer(path).unwrap()["anyOf"].as_array().unwrap();
        assert!(alternatives.contains(&json!({"$ref": "#/$defs/KitIcon"})));
        assert!(alternatives.contains(&json!({"type": "null"})));
    }
    let blocks = schema["$defs"]["UiBlock"]["oneOf"].as_array().unwrap();
    let rows = blocks
        .iter()
        .find(|block| block["properties"]["kind"]["const"] == "rows")
        .expect("rows schema");
    let alternatives = rows["properties"]["icon"]["anyOf"].as_array().unwrap();
    assert!(alternatives.contains(&json!({"$ref": "#/$defs/KitIcon"})));
    assert!(alternatives.contains(&json!({"type": "null"})));
}
