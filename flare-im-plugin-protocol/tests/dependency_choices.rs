use flare_im_plugin_sdk_protocol::{
    PluginManifest,
    manifest::{ChoiceError, TargetRef},
    runtime::digest_bytes,
    service::{PluginServiceRequest, ServiceTarget},
};
use serde_json::{Value, json};

const BASELINE_MANIFEST_DIGEST: &str =
    "sha256:15e4de8afee279d2f32301d7aee91c4cd56d6b03d586fa059387288e074eea54";
const MANIFEST: &[u8] = include_bytes!("fixtures/plugin-ui-manifest.json");

#[test]
fn declarations_without_choices_keep_their_serialized_digest() {
    let mut source: Value = serde_json::from_slice(MANIFEST).unwrap();
    for empty in [false, true] {
        if empty {
            source["dependencyChoices"] = json!([]);
            source["conflicts"] = json!([]);
        }
        let manifest = PluginManifest::from_json(&serde_json::to_vec(&source).unwrap()).unwrap();
        let bytes = serde_json::to_vec(&manifest).unwrap();
        assert_eq!(digest_bytes(&bytes), BASELINE_MANIFEST_DIGEST);
        let serialized: Value = serde_json::from_slice(&bytes).unwrap();
        assert!(serialized.get("dependencyChoices").is_none());
        assert!(serialized.get("conflicts").is_none());
    }
}

fn choice() -> Value {
    json!({"alias":"ledger", "oneOf":[
        {"pluginId":"plugin.example.ledger", "versionRange":"^1"},
        {"pluginId":"plugin.example.catalog", "versionRange":"^2"}
    ], "optional": false})
}

#[test]
fn choices_and_conflicts_use_their_camel_case_fields() {
    let mut source: Value = serde_json::from_slice(MANIFEST).unwrap();
    source["dependencyChoices"] = json!([choice()]);
    source["conflicts"] = json!(["plugin.example.archive"]);
    let manifest = PluginManifest::from_json(&serde_json::to_vec(&source).unwrap()).unwrap();
    let encoded = serde_json::to_value(manifest).unwrap();
    assert_eq!(encoded["dependencyChoices"], source["dependencyChoices"]);
    assert_eq!(encoded["conflicts"], source["conflicts"]);
}

#[test]
fn singleton_alias_selects_the_reachable_provider_without_application_configuration() {
    let mut source: Value = serde_json::from_slice(MANIFEST).unwrap();
    source["dependencyChoices"] =
        json!([{"alias":"ledger", "oneOf":[choice()["oneOf"][0].clone()]}]);
    let manifest = PluginManifest::from_json(&serde_json::to_vec(&source).unwrap()).unwrap();
    assert_eq!(
        manifest.resolve_choice("ledger", |_| Some("1.1.0")),
        Ok("plugin.example.ledger")
    );
    assert_eq!(
        manifest.resolve_choice("ledger", |_| None),
        Err(ChoiceError::Missing("ledger".into()))
    );
    assert_eq!(
        manifest.resolve_choice("ledger", |_| Some("2.0.0")),
        Err(ChoiceError::VersionMismatch("ledger".into()))
    );
}

#[test]
fn invalid_alias_members_conflicts_and_edge_counts_are_rejected() {
    let mut source: Value = serde_json::from_slice(MANIFEST).unwrap();
    source["dependencyChoices"] = json!([choice()]);
    for choices in [
        json!([choice(), choice()]),
        json!([{"alias":"ledger", "oneOf":[]}]),
        json!([{"alias":"ledger", "oneOf":vec![choice()["oneOf"][0].clone(); 2]}]),
        json!([{"alias":"ledger", "oneOf":(0..9).map(|i| json!({
            "pluginId":format!("plugin.example.member_{i}"),"versionRange":"^1"
        })).collect::<Vec<_>>()}]),
    ] {
        let mut invalid = source.clone();
        invalid["dependencyChoices"] = choices;
        assert!(PluginManifest::from_json(&serde_json::to_vec(&invalid).unwrap()).is_err());
    }
    for (path, value) in [
        ("/dependencyChoices/0/alias", json!("invalid-alias")),
        (
            "/dependencyChoices/0/oneOf/0/pluginId",
            source["pluginId"].clone(),
        ),
        (
            "/dependencyChoices/0/oneOf/0/versionRange",
            json!("invalid"),
        ),
        ("/dependencies", json!([choice()["oneOf"][0].clone()])),
    ] {
        let mut invalid = source.clone();
        if path == "/dependencies" {
            invalid["dependencies"] = value;
        } else {
            *invalid.pointer_mut(path).unwrap() = value;
        }
        assert!(PluginManifest::from_json(&serde_json::to_vec(&invalid).unwrap()).is_err());
    }
    for conflicts in [
        json!([source["pluginId"].clone()]),
        json!(["plugin.example.ledger"]),
        json!(["invalid..id"]),
        json!(["example.other", "example.other"]),
        json!(
            (0..63)
                .map(|i| format!("plugin.example.other_{i}"))
                .collect::<Vec<_>>()
        ),
    ] {
        source["conflicts"] = conflicts;
        assert!(PluginManifest::from_json(&serde_json::to_vec(&source).unwrap()).is_err());
    }
}

#[test]
fn service_targets_keep_one_wire_field_and_enforce_relative_alias_operations() {
    let request = json!({
        "targetPluginId": ServiceTarget::Dependency("ledger".into()).into_wire(),
        "operation": "service.entries.get", "businessRef": "record-1", "mode": "recovery",
        "actorTicket": null, "input": {}
    });
    let parsed: PluginServiceRequest = serde_json::from_value(request.clone()).unwrap();
    assert_eq!(parsed.target(), Some(TargetRef::Dependency("ledger")));
    parsed.validate().unwrap();
    assert_eq!(serde_json::to_value(parsed).unwrap(), request);

    for target in ["@", "@1ledger", "@bad-alias", "@a.b", "plugin@alias"] {
        let mut invalid = request.clone();
        invalid["targetPluginId"] = json!(target);
        let parsed: PluginServiceRequest = serde_json::from_value(invalid).unwrap();
        assert!(parsed.validate().is_err(), "{target}");
    }
    let mut concrete = request.clone();
    concrete["operation"] = json!("plugin.example.ledger.service.entries.get");
    let parsed: PluginServiceRequest = serde_json::from_value(concrete.clone()).unwrap();
    assert!(parsed.validate().is_err());
    concrete["targetPluginId"] = json!(ServiceTarget::from("plugin.example.ledger").into_wire());
    let parsed: PluginServiceRequest = serde_json::from_value(concrete).unwrap();
    assert_eq!(
        parsed.target(),
        Some(TargetRef::Plugin("plugin.example.ledger"))
    );
    parsed.validate().unwrap();

    let mut unknown_field = request;
    unknown_field["targetDependency"] = json!("ledger");
    assert!(serde_json::from_value::<PluginServiceRequest>(unknown_field).is_err());
}
