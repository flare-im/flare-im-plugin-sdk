use flare_im_plugin_sdk_protocol::PluginManifest;
use serde_json::{Value, json};

fn grouped_manifest() -> Value {
    let mut manifest: Value =
        serde_json::from_str(include_str!("fixtures/plugin-ui-v2-manifest.json")).unwrap();
    let navigation = manifest["admin"]["navigation"].as_array_mut().unwrap();
    navigation[0]["section"] = json!("operations");
    navigation[0]["group"] = json!({"id":"daily_ops", "label":{"en-US":"Daily operations"}});
    let mut analytics = navigation[0].clone();
    analytics["id"] = json!("reports");
    analytics["section"] = json!("analytics");
    navigation.push(analytics);
    manifest
}

fn parse(value: &Value) -> flare_im_plugin_sdk_protocol::Result<PluginManifest> {
    PluginManifest::from_json(&serde_json::to_vec(value).unwrap())
}

#[test]
fn one_group_can_span_operations_and_analytics() {
    let manifest = parse(&grouped_manifest()).unwrap();
    let entries = manifest.admin.unwrap().navigation;
    assert_eq!(entries[0].group, entries[1].group);
    assert_eq!(entries[0].group.as_ref().unwrap().id, "daily_ops");
}

#[test]
fn groups_reject_plugin_center_conflicting_labels_and_invalid_ids() {
    let valid = grouped_manifest();
    for (field, value, expected) in [
        (
            "/section",
            json!("plugins"),
            "require the operations or analytics",
        ),
        (
            "/group/label/en-US",
            json!("Reports"),
            "group labels must match",
        ),
        ("/group/id", json!("daily-ops"), "invalid navigation group"),
        ("/group/label/en-US", json!(" "), "invalid navigation group"),
    ] {
        let mut invalid = valid.clone();
        *invalid["admin"]["navigation"][1]
            .pointer_mut(field)
            .unwrap() = value;
        let error = parse(&invalid).unwrap_err().to_string();
        assert!(error.contains(expected), "{field}: {error}");
    }
}
