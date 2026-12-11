use flare_im_plugin_sdk_protocol::{
    bridge::{
        BridgeErrorCode, BridgeGrant, BridgeMethod, BridgeRequest, HostCapabilityParams,
        HostCapabilityResult,
    },
    bundle::{BundleManifest, WebBundleDecl},
    ui::{ClientPlugin, NativeCapability, UiDocument},
};
use serde_json::{Value, json};

const CHALLENGE: &str = "plugin.example.security_code.challenge";
const COMPLETE: &str = "plugin.example.security_code.complete";

fn input() -> Value {
    json!({"action":"reset","challengeOperation":CHALLENGE,"completeOperation":COMPLETE,
        "expectedRevision":"18446744073709551615","purpose":"securityCode"})
}

fn reauthenticate(params: Value) -> Result<BridgeRequest, BridgeErrorCode> {
    BridgeRequest::decode(
        BridgeMethod::HostCapability,
        json!({"name":"reauthenticate","params":params}),
    )
}

fn document() -> serde_json::Value {
    json!({"title":"Security", "inputs":[{"id":"pin","kind":"password","label":"PIN","maxLength":6}],
        "actions":[{"id":"verify","label":"Verify", "form":["pin"],
            "target":{"kind":"native","capability":"reauthenticate"}}]})
}

#[test]
fn native_reauthentication_is_a_closed_ephemeral_form_target() {
    let value: UiDocument = serde_json::from_value(document()).unwrap();
    value.validate().unwrap();
    assert_eq!(
        serde_json::to_value(NativeCapability::Reauthenticate).unwrap(),
        json!("reauthenticate")
    );
    for capability in ["camera", "clipboardWrite", "unknown"] {
        let mut raw = document();
        raw["actions"][0]["target"]["capability"] = json!(capability);
        assert!(
            !serde_json::from_value::<UiDocument>(raw)
                .map(|v| v.validate().is_ok())
                .unwrap_or(false)
        );
    }
    for property in ["command", "continuation"] {
        let mut raw = document();
        raw["actions"][0][property] = if property == "command" {
            json!({"slot":"example.plugin.secret"})
        } else {
            json!({"page":"example.plugin.next"})
        };
        assert!(
            serde_json::from_value::<UiDocument>(raw)
                .unwrap()
                .validate()
                .is_err()
        );
    }
}

#[test]
fn bridge_reauthenticates_from_the_five_bound_values() {
    let wire = input();
    let BridgeRequest::HostCapability(request) = reauthenticate(wire.clone()).unwrap() else {
        panic!("expected host capability");
    };
    let params = request.reauthenticate().unwrap();
    assert_eq!(params.expected_revision, "18446744073709551615");
    assert_eq!(serde_json::to_value(params).unwrap(), wire);
    for field in [
        "action",
        "challengeOperation",
        "completeOperation",
        "expectedRevision",
        "purpose",
    ] {
        let mut bad = input();
        bad.as_object_mut().unwrap().remove(field);
        assert_eq!(reauthenticate(bad), Err(BridgeErrorCode::InvalidParams));
    }
    for (field, value) in [
        ("into", json!("result")),
        ("handle", json!("sample")),
        ("action", json!(" ")),
        ("purpose", json!("line\nbreak")),
        ("challengeOperation", json!("challenge")),
        ("challengeOperation", json!("plugin..challenge")),
        ("challengeOperation", json!("plugin.example.Challenge")),
        (
            "challengeOperation",
            json!(format!("plugin.example.{}", "a".repeat(128))),
        ),
        ("completeOperation", json!("@funds.complete")),
        ("expectedRevision", json!(7)),
        ("expectedRevision", json!("-1")),
        ("expectedRevision", json!("18446744073709551616")),
    ] {
        let mut bad = input();
        bad[field] = value;
        assert_eq!(
            reauthenticate(bad),
            Err(BridgeErrorCode::InvalidParams),
            "{field}"
        );
    }
    assert_eq!(
        reauthenticate(Value::Null),
        Err(BridgeErrorCode::InvalidParams)
    );
}

#[test]
fn bridge_reauthentication_authorizes_only_the_opening_plugins_transient_commands() {
    const ORDINARY: &str = "plugin.example.ordinary";
    const READ: &str = "plugin.example.read";
    const UNAVAILABLE: &str = "plugin.example.unavailable";
    const FOREIGN: &str = "plugin.foreign.security_code.challenge";
    let plugin: ClientPlugin = serde_json::from_value(json!({
        "pluginId":"plugin.example","version":"1.0.0","manifestDigest":"sha256:00","grantRevision":1,
        "operations":[CHALLENGE,COMPLETE,ORDINARY,READ],
        "queryOperations":[READ],
        "transientOperations":[CHALLENGE,COMPLETE,READ,UNAVAILABLE,FOREIGN],
        "extensions":{"platforms":["web"],"contributions":[],"nativeCapabilities":["reauthenticate"]}
    })).unwrap();
    let bundle: BundleManifest = serde_json::from_value(json!({
        "id":"page","bridge":1,"permissions":["plugin.http"],"operations":[ORDINARY],
        "capabilities":["reauthenticate"]
    }))
    .unwrap();
    let decl: WebBundleDecl = serde_json::from_value(json!({
        "id":"page","sha256":"a".repeat(64),"size":1,"bridge":1,"permissions":["plugin.http"]
    }))
    .unwrap();
    let offered = ["reauthenticate".to_owned()].into_iter().collect();
    let grant = BridgeGrant::new(&bundle, &decl, &plugin, &offered);
    assert!(grant.authorize(&reauthenticate(input()).unwrap()).is_ok());
    let unavailable_host = BridgeGrant::new(&bundle, &decl, &plugin, &Default::default());
    assert_eq!(
        unavailable_host.authorize(&reauthenticate(input()).unwrap()),
        Err(BridgeErrorCode::PermissionDenied)
    );
    let direct = BridgeRequest::decode(
        BridgeMethod::PluginHttp,
        json!({"method":"POST","path":"/security-code/complete"}),
    )
    .unwrap();
    assert_eq!(grant.authorize(&direct), Err(BridgeErrorCode::NotFound));
    for field in ["challengeOperation", "completeOperation"] {
        for operation in [ORDINARY, READ, UNAVAILABLE, FOREIGN] {
            let mut bad = input();
            bad[field] = json!(operation);
            assert_eq!(
                grant.authorize(&reauthenticate(bad).unwrap()),
                Err(BridgeErrorCode::PermissionDenied)
            );
        }
    }
}

#[test]
fn bridge_capture_uses_upload_and_capability_results_keep_their_wire_shapes() {
    let capture = |params| {
        BridgeRequest::decode(
            BridgeMethod::HostCapability,
            json!({
                "name":"documentCapture","params":params
            }),
        )
    };
    assert!(capture(json!({"upload":"front"})).is_ok());
    for params in [
        json!({}),
        json!({"into":"front"}),
        json!({"upload":"invalid/path"}),
        json!({"upload":"front","side":"invalid"}),
        Value::Null,
    ] {
        assert_eq!(capture(params), Err(BridgeErrorCode::InvalidParams));
    }
    for (wire, operation) in [
        (json!({"data":{"verified":true}}), true),
        (
            json!({"fileId":"private-1","contentType":"image/jpeg","size":12}),
            false,
        ),
    ] {
        let result: HostCapabilityResult = serde_json::from_value(wire.clone()).unwrap();
        assert_eq!(
            matches!(result, HostCapabilityResult::Operation { .. }),
            operation
        );
        assert_eq!(serde_json::to_value(result).unwrap(), wire);
    }
}

#[test]
fn capability_schema_discriminates_reauthentication_and_capture_by_name() {
    let schema = serde_json::to_value(schemars::schema_for!(HostCapabilityParams)).unwrap();
    let schema = &schema["oneOf"];
    assert_eq!(schema[0]["properties"]["name"]["const"], "reauthenticate");
    assert_eq!(
        schema[0]["properties"]["params"]["$ref"],
        "#/$defs/ReauthenticateParams"
    );
    assert_eq!(schema[1]["properties"]["name"]["const"], "documentCapture");
    assert_eq!(
        schema[1]["properties"]["params"]["$ref"],
        "#/$defs/BridgeDocumentCaptureParams"
    );
    assert!(
        !schema[5]["properties"]["name"]["enum"]
            .as_array()
            .unwrap()
            .contains(&json!("reauthenticate"))
    );
}
