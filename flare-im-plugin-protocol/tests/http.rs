use flare_im_plugin_sdk_protocol::{
    bridge::{BridgeEnvelope, BridgeErrorCode, BridgeRequest, PluginHttpParams},
    invocation::{
        PluginCallClaims, PluginCallSigner, PluginCallVerifier, input_sha256, verify_input_sha256,
    },
    manifest::{HttpBinding, HttpMethod, PluginManifest},
};
use serde_json::{Value, json};

#[test]
fn input_hash_is_canonical_and_checks_signed_claims() {
    let expected = "sha256:40b142284db2e216b8981b04c11af2978f9ecddb832b9109ef427b02c3cc2710";
    let input: Value =
        serde_json::from_str(r#" { "z": 2, "a": ["x", {"c": null, "b": true}] } "#).unwrap();
    let equivalent = json!({"a": ["x", {"b": true, "c": null}], "z": 2});
    assert_eq!(input_sha256(&input).unwrap(), expected);
    assert_eq!(
        input_sha256(&json!({})).unwrap(),
        "sha256:44136fa355b3678a1146ad16f7e8649e94fb4fc21fe77e8310c060f61caaff8a"
    );
    verify_input_sha256(expected, &equivalent).unwrap();
    let changed = json!({"a": [{"b": true, "c": null}, "x"], "z": 2});
    assert!(verify_input_sha256(expected, &changed).is_err());

    let claims: PluginCallClaims = serde_json::from_value(json!({
        "appId":"app", "pluginId":"example.notice", "pluginVersion":"1.0.0",
        "manifestDigest":expected, "deploymentId":"deployment", "grantId":"grant",
        "grantRevision":1, "configurationDigest":expected, "actorId":"alice",
        "operation":"example.notice.publish", "requestId":"request", "jti":"ticket",
        "inputSha256":expected, "issuedAtMs":1000, "expiresAtMs":2000
    }))
    .unwrap();
    let signer = PluginCallSigner::new("key".into(), [42; 32]).unwrap();
    let mut verifier = PluginCallVerifier::default();
    verifier.insert("key".into(), signer.public_key()).unwrap();
    let ticket = signer.sign(&claims, 1000).unwrap();
    let verified = verifier.verify(&ticket, 1000).unwrap();
    assert_eq!(verified.jti, "ticket");
    verified.matches_input(&input).unwrap();
    assert!(verified.matches_input(&changed).is_err());
}

#[test]
fn http_input_matches_a_concrete_route_and_rejects_conflicting_sources() {
    let route: HttpBinding = serde_json::from_value(json!({
        "method":"PATCH", "path":"/orders/{orderId}", "maxBodyBytes":64
    }))
    .unwrap();
    let mut params: PluginHttpParams = serde_json::from_value(json!({
        "method":"PATCH", "path":"/orders/%E4%B8%AD", "body":{"limit":3,"title":"new"}
    }))
    .unwrap();
    assert_eq!(
        Value::Object(params.input_for(&route).unwrap()),
        json!({"orderId":"中","limit":3,"title":"new"})
    );
    params
        .body
        .as_mut()
        .unwrap()
        .insert("orderId".into(), json!("different"));
    assert_eq!(
        params.input_for(&route),
        Err(BridgeErrorCode::InvalidParams)
    );
    params.body = Some(json!({"title":"x".repeat(64)}).as_object().unwrap().clone());
    assert_eq!(
        params.input_for(&route),
        Err(BridgeErrorCode::PayloadTooLarge)
    );
    for path in [
        "/orders/..",
        "/orders/%2f",
        "/orders/%",
        "/orders//abc",
        "/%5Fflare/test",
    ] {
        params.path = path.into();
        assert_eq!(
            params.input_for(&route),
            Err(BridgeErrorCode::InvalidParams),
            "{path}"
        );
    }
    let legacy_route = HttpBinding {
        path: "/orders/{order_id}".into(),
        ..route
    };
    assert!(legacy_route.path_params("/orders/123").is_none());
    assert!(legacy_route.path_params("/orders/%7Border_id%7D").is_none());
}

#[test]
fn command_identity_is_required_only_for_http_writes() {
    let mut envelope = json!({
        "bridge":1,"type":"request","id":"request","method":"plugin.http",
        "params":{"method":"POST","path":"/notices","idempotencyKey":"business-key"}
    });
    let parse = |value: &Value| {
        BridgeEnvelope::parse(&serde_json::to_vec(value).unwrap(), 1)
            .map_err(|(_, code)| code)?
            .request_body()
    };
    assert_eq!(parse(&envelope), Err(BridgeErrorCode::InvalidParams));
    envelope["commandId"] = json!("command");
    assert!(
        matches!(parse(&envelope), Ok(BridgeRequest::PluginHttp(p)) if p.method == HttpMethod::Post)
    );
    envelope["params"] = json!({"method":"HEAD","path":"/notices"});
    assert_eq!(parse(&envelope), Err(BridgeErrorCode::InvalidParams));
    envelope.as_object_mut().unwrap().remove("commandId");
    assert!(parse(&envelope).is_ok());
    for retired in ["plugin.query", "plugin.command"] {
        envelope["method"] = json!(retired);
        assert_eq!(parse(&envelope), Err(BridgeErrorCode::MethodNotFound));
    }
}

#[test]
fn workload_operations_are_disjoint_from_http_and_client_targets() {
    let mut raw: Value =
        serde_json::from_str(include_str!("../../template/platform-plugin.template.json")).unwrap();
    let mut inspect = raw["capabilities"][0]["operations"][1].clone();
    inspect["id"] = json!("inspect");
    inspect.as_object_mut().unwrap().remove("http");
    raw["capabilities"][0]["operations"]
        .as_array_mut()
        .unwrap()
        .push(inspect);
    let operation = "example.notice.inspect";
    raw["workloadOperations"] = json!([operation]);
    let parse = |value: &Value| PluginManifest::from_json(&serde_json::to_vec(value).unwrap());

    let manifest = parse(&raw).unwrap();
    assert!(manifest.operation_ids().contains(operation));
    assert!(manifest.is_workload_operation(operation));
    assert!(!manifest.user_operation_ids().contains(operation));
    assert!(manifest.operation(operation).unwrap().http.is_none());

    let mut http = raw.clone();
    http["capabilities"][0]["operations"][2]["http"] =
        json!({"method":"GET","path":"/inspections"});
    assert!(
        parse(&http)
            .unwrap_err()
            .to_string()
            .contains("internal operation cannot have an HTTP binding")
    );

    let mut service = raw.clone();
    service["serviceOperations"] = json!([{"operation":operation,"mode":"user"}]);
    assert!(
        parse(&service)
            .unwrap_err()
            .to_string()
            .contains("workloadOperations")
    );

    let mut staff = raw.clone();
    staff["admin"] = json!({"contractVersion":1,"permissions":[],"operations":[{"id":operation,"permission":"read"}]});
    assert!(
        parse(&staff)
            .unwrap_err()
            .to_string()
            .contains("workloadOperations")
    );

    let mut event = raw.clone();
    event["eventSubscriptions"] = json!([{
        "eventType":"im.message.created","schemaVersion":1,"operation":operation,"permissionIds":[]
    }]);
    assert!(
        parse(&event)
            .unwrap_err()
            .to_string()
            .contains("workloadOperations")
    );

    for invalid in [
        json!([operation, operation]),
        json!(["example.notice.missing"]),
    ] {
        let mut invalid_manifest = raw.clone();
        invalid_manifest["workloadOperations"] = invalid;
        assert!(
            parse(&invalid_manifest)
                .unwrap_err()
                .to_string()
                .contains("workloadOperations")
        );
    }

    let mut action = raw;
    action["clientExtensions"]["contributions"] = json!([{
        "id":"example.notice.inspect.entry", "kind":"composer-action", "schemaVersion":1,
        "schema":{"title":"Inspect","fields":[],"actions":[
            {"id":"inspect","label":"Inspect","target":{"kind":"operation","operation":operation}}
        ]}
    }]);
    assert!(
        parse(&action)
            .unwrap_err()
            .to_string()
            .contains("workloadOperations")
    );
}
