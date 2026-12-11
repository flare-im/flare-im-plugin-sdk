#[path = "declarative/flow_continuation.rs"]
mod flow_continuation;

use flare_im_plugin_sdk_protocol::{
    PluginManifest, ProtocolError,
    bridge::*,
    bundle::{BundleError, BundleManifest},
    manifest::{FlowRef, SealedKind},
    runtime::ProjectedWebBundle,
    ui::{ClientPlugin, MAX_UI_ACTION_INPUT_BYTES, MAX_UI_TEXT_BYTES},
};
use serde_json::{Value, json};

const PLUGIN: &str = "plugin.example";
const ENTRY: &str = "plugin.example.page.begin";
const FLOW: &str = "plugin.example.flow.verify";
const OPERATION: &str = "plugin.example.verify";
const BUNDLE_VARIANT: &str = r#"{"id":"web","requires":{"bundle":{"id":"page","bridge":1}},"bundle":{"id":"page","route":"/"}}"#;

fn manifest() -> Value {
    json!({
        "manifestVersion": 1, "pluginId": PLUGIN, "version": "1.0.0",
        "apiVersion": "1.0", "displayName": "Example",
        "publisher": {"publisherId": "example", "displayName": "Example"},
        "runtime": {"kind": "client"},
        "dependencies": [{"pluginId": "plugin.identity", "versionRange": "^1"}],
        "dependencyChoices": [{
            "alias": "funds",
            "oneOf": [{"pluginId": "plugin.first", "versionRange": "^1"},
                      {"pluginId": "plugin.second", "versionRange": "^1"}]
        }],
        "permissions": [{"id": "plugin.example.use", "description": "Use", "dataScopes": [], "riskLevel": "low"}],
        "capabilities": [{"id": PLUGIN, "operations": [{
            "id": "verify", "http":{"method":"POST","path":"/verify"}, "idempotent": false, "timeoutMs": 1000,
            "permissionIds": ["plugin.example.use"],
            "inputSchema": {"type": "object", "properties": {"code": {"type": "string"}}},
            "outputSchema": {"type": "object"},
            "sealed": {"field": "code", "kind": "pin", "prompt": "Enter your code to verify"}
        }]}],
        "features": [{"id": "verify", "label": {"en": "Verify"}, "gates": {"operations": [OPERATION]}}],
        "clientExtensions": {
            "platforms": ["web"],
            "nativeCapabilities": ["documentCapture", "reauthenticate"],
            "contributions": [
                {"kind": "page", "id": ENTRY, "schemaVersion": 1,
                 "schema": {"title": "Verify", "actions": [
                     {"id": "verify", "label": "Verify",
                      "target": {"kind": "operation", "operation": OPERATION}},
                     {"id": "done", "label": "Done", "target": {"kind": "complete", "output": {"state": "ok"}}}
                 ]}, "requiredPermissions": []},
                {"kind": "flow", "id": FLOW, "entry": ENTRY,
                 "inputSchema": {"type": "object"}, "outputSchema": {"type": "object"}}
            ]
        }
    })
}

fn parse(raw: &Value) -> Result<PluginManifest, flare_im_plugin_sdk_protocol::ProtocolError> {
    PluginManifest::from_json(&serde_json::to_vec(raw).unwrap())
}

fn op(raw: &mut Value) -> &mut Value {
    &mut raw["capabilities"][0]["operations"][0]
}

fn page(raw: &mut Value) -> &mut Value {
    &mut raw["clientExtensions"]["contributions"][0]
}

fn flow(raw: &mut Value) -> &mut Value {
    &mut raw["clientExtensions"]["contributions"][1]
}

#[test]
fn sealed_requires_a_non_transient_command_and_a_top_level_string() {
    for kind in ["pin", "password"] {
        let mut raw = manifest();
        op(&mut raw)["sealed"]["kind"] = json!(kind);
        parse(&raw).unwrap();
    }
    for (key, value) in [
        ("mode", json!("query")),
        ("transient", json!(true)),
        (
            "sealed",
            json!({"field":"code","kind":"number","prompt":"Enter your code to verify"}),
        ),
        (
            "sealed",
            json!({"field":"wrong","kind":"pin","prompt":"Enter your code to verify"}),
        ),
        (
            "sealed",
            json!({"field":"code","kind":"pin","prompt":"Enter your code to verify","extra":true}),
        ),
        (
            "inputSchema",
            json!({"type":"object","properties":{"code":{"type":"integer"}}}),
        ),
        (
            "inputSchema",
            json!({"type":"object","properties":{"nested":{"properties":{"code":{"type":"string"}}}}}),
        ),
    ] {
        let mut raw = manifest();
        op(&mut raw)[key] = value;
        assert!(parse(&raw).is_err(), "{key}");
    }
}

#[test]
fn transient_sealed_confirmation_names_a_distinct_string() {
    let mut raw = manifest();
    page(&mut raw)["schema"]["actions"]
        .as_array_mut()
        .unwrap()
        .remove(0);
    op(&mut raw)["transient"] = json!(true);
    op(&mut raw)["inputSchema"]["properties"]["repeatedCode"] = json!({"type":"string"});
    op(&mut raw)["sealed"]["confirmation"] = json!({
        "field": "repeatedCode", "prompt": "Confirm code", "promptI18n": {"zh-CN": "再次输入"}
    });
    let parsed = parse(&raw).unwrap();
    let field = parsed
        .operation(OPERATION)
        .unwrap()
        .sealed
        .as_ref()
        .unwrap();
    assert_eq!(
        field
            .confirmation
            .as_ref()
            .unwrap()
            .localized_prompt("zh-CN"),
        "再次输入"
    );
    op(&mut raw)["sealed"]["confirmation"]["field"] = json!("code");
    assert!(parse(&raw).is_err());
}

#[test]
fn sealed_prompt_is_required_bounded_and_localized() {
    let mut raw = manifest();
    let parsed = parse(&raw).unwrap();
    let sealed = parsed
        .operation(OPERATION)
        .unwrap()
        .sealed
        .as_ref()
        .unwrap();
    assert_eq!(
        sealed.localized_prompt("zh-CN"),
        "Enter your code to verify"
    );
    assert!(
        serde_json::to_value(sealed)
            .unwrap()
            .get("promptI18n")
            .is_none()
    );

    let title = "x".repeat(MAX_UI_TEXT_BYTES);
    op(&mut raw)["sealed"]["prompt"] = json!(title);
    op(&mut raw)["sealed"]["promptI18n"] = json!({
        "en-US": "Enter your verification code", "zh-CN": "输入安全码以核验"
    });
    let parsed = parse(&raw).unwrap();
    let sealed = parsed
        .operation(OPERATION)
        .unwrap()
        .sealed
        .as_ref()
        .unwrap();
    assert_eq!(
        sealed.localized_prompt("EN-us"),
        "Enter your verification code"
    );
    assert_eq!(sealed.localized_prompt("zh-TW"), "输入安全码以核验");
    assert_eq!(sealed.localized_prompt("fr"), title);
    assert_eq!(
        serde_json::to_value(sealed).unwrap(),
        op(&mut raw)["sealed"]
    );

    let mut missing = raw.clone();
    op(&mut missing)["sealed"]
        .as_object_mut()
        .unwrap()
        .remove("prompt");
    assert!(matches!(parse(&missing), Err(ProtocolError::InvalidJson)));
    for invalid in [
        " ".to_owned(),
        "Repeat\ncode".to_owned(),
        "密".repeat(MAX_UI_TEXT_BYTES / 3 + 1),
    ] {
        let mut bad = raw.clone();
        op(&mut bad)["sealed"]["prompt"] = json!(invalid);
        assert!(
            matches!(parse(&bad), Err(ProtocolError::InvalidManifest { field, .. })
            if field == "operations.sealed.prompt")
        );
    }
    for invalid in [
        json!({"zh_CN":"输入安全码"}),
        json!({"":"Enter your code"}),
        json!({"en-US":"x".repeat(MAX_UI_TEXT_BYTES + 1)}),
        json!({"en-US":" "}),
        json!(
            (0..17)
                .map(|i| (format!("en-{i}"), "Enter your code"))
                .collect::<std::collections::BTreeMap<_, _>>()
        ),
    ] {
        let mut bad = raw.clone();
        op(&mut bad)["sealed"]["promptI18n"] = invalid;
        assert!(
            matches!(parse(&bad), Err(ProtocolError::InvalidManifest { field, .. })
            if field == "operations.sealed.promptI18n")
        );
    }
}

#[test]
fn sealed_prompt_schema_requires_default_and_bounds_translations() {
    let schema = serde_json::to_value(schemars::schema_for!(PluginManifest)).unwrap();
    let sealed = &schema["$defs"]["SealedField"];
    let required = sealed["required"].as_array().unwrap();
    assert!(required.contains(&json!("prompt")));
    assert!(!required.contains(&json!("promptI18n")));
    let fields = &sealed["properties"];
    assert_eq!(fields["prompt"]["maxLength"], MAX_UI_TEXT_BYTES);
    assert_eq!(fields["promptI18n"]["maxProperties"], 16);
    assert_eq!(
        fields["promptI18n"]["propertyNames"]["pattern"],
        "^[A-Za-z0-9-]{1,32}$"
    );
    assert_eq!(
        fields["promptI18n"]["additionalProperties"]["maxLength"],
        MAX_UI_TEXT_BYTES
    );
}

#[test]
fn declarative_sealed_command_uses_a_host_panel_and_rejects_ui_supplied_secrets() {
    parse(&manifest()).unwrap();
    let mut raw = manifest();
    let schema = &mut page(&mut raw)["schema"];
    schema["inputs"] = json!([{"id":"note","kind":"text","label":"Note"}]);
    schema["actions"][0]["form"] = json!(["note"]);
    parse(&raw).unwrap();

    for (key, value) in [
        ("form", json!(["code"])),
        ("input", json!({"code":"/code"})),
        ("command", json!({"slot":"plugin.example.verify"})),
    ] {
        let mut raw = manifest();
        let schema = &mut page(&mut raw)["schema"];
        schema["inputs"] = json!([{"id":"code","kind":"password","label":"Test code"}]);
        schema["actions"][0][key] = value;
        assert!(
            parse(&raw)
                .unwrap_err()
                .to_string()
                .contains("sealed fields"),
            "{key}"
        );
    }
    let mut raw = manifest();
    page(&mut raw)["schema"]["blocks"] = json!([{
        "kind":"choices", "optionsPath":"/options", "action":"verify", "inputName":"code"
    }]);
    assert!(
        parse(&raw)
            .unwrap_err()
            .to_string()
            .contains("sealed fields")
    );
}

#[test]
fn declarative_action_cannot_call_a_transient_operation() {
    let mut raw = manifest();
    op(&mut raw).as_object_mut().unwrap().remove("sealed");
    parse(&raw).unwrap();
    op(&mut raw)["transient"] = json!(true);
    assert!(
        parse(&raw)
            .unwrap_err()
            .to_string()
            .contains("target must be declared")
    );
}

#[test]
fn flow_definition_requires_a_namespaced_id_local_page_and_schemas() {
    let raw = manifest();
    let parsed = parse(&raw).unwrap();
    let wire = serde_json::to_value(parsed.contribution(FLOW).unwrap()).unwrap();
    assert_eq!(wire["entry"], ENTRY);
    assert_eq!(wire["inputSchema"], json!({"type":"object"}));
    assert!(wire.get("schema").is_none());
    for (key, value) in [
        ("id", json!("plugin.example.verify-flow")),
        ("id", json!("plugin.other.flow.verify")),
        ("entry", json!(FLOW)),
        ("entry", json!("plugin.identity.page.start")),
        ("inputSchema", json!(["object"])),
        ("outputSchema", json!(null)),
        ("outputSchema", json!({"$ref":"https://example.com/schema"})),
    ] {
        let mut raw = manifest();
        flow(&mut raw)[key] = value;
        assert!(parse(&raw).is_err(), "{key}");
    }
    let mut raw = manifest();
    page(&mut raw)["entry"] = json!(ENTRY);
    assert!(parse(&raw).is_err());
}

#[test]
fn flow_action_targets_allow_self_dependencies_and_aliases_and_complete_only_at_entry() {
    for target in [
        json!({"kind":"flow","flow":"flow.verify"}),
        json!({"kind":"flow","pluginId":PLUGIN,"flow":"flow.verify"}),
        json!({"kind":"flow","pluginId":"plugin.identity","flow":"flow.check","input":{"how":"manual"}}),
        json!({"kind":"flow","pluginId":"@funds","flow":"flow.pay"}),
    ] {
        let mut raw = manifest();
        page(&mut raw)["schema"]["actions"]
            .as_array_mut()
            .unwrap()
            .push(json!({
                "id":"go","label":"Start","target":target,
                "continuation":{"page": ENTRY}
            }));
        parse(&raw).unwrap();
    }
    for target in [
        json!({"kind":"flow","flow":"flow.missing"}),
        json!({"kind":"flow","flow":FLOW}),
        json!({"kind":"flow","pluginId":"plugin.unknown","flow":"flow.check"}),
        json!({"kind":"flow","pluginId":"@unknown","flow":"flow.check"}),
        json!({"kind":"flow","flow":"flow.verify","extra":1}),
        json!({"kind":"complete","extra":1}),
    ] {
        let mut raw = manifest();
        page(&mut raw)["schema"]["actions"][1]["target"] = target;
        assert!(parse(&raw).is_err());
    }
    let mut raw = manifest();
    let mut other = page(&mut raw).clone();
    other["id"] = json!("plugin.example.page.other");
    raw["clientExtensions"]["contributions"]
        .as_array_mut()
        .unwrap()
        .push(other);
    assert!(
        parse(&raw)
            .unwrap_err()
            .to_string()
            .contains("target must be declared")
    );
}

fn bundle_variant() -> Value {
    serde_json::from_str(BUNDLE_VARIANT).unwrap()
}

fn declare_bundle(raw: &mut Value) {
    raw["clientExtensions"]["webBundles"] =
        json!([{"id":"page","sha256":"a".repeat(64),"size":50,"bridge":1}]);
}

#[test]
fn only_cards_require_a_v1_final_variant_and_detail_can_be_web_only() {
    let mut raw = manifest();
    page(&mut raw)["schema"] = json!({"title":"Entry"});
    page(&mut raw)["variants"] = json!([bundle_variant()]);
    declare_bundle(&mut raw);
    parse(&raw).unwrap();

    let mut composer = page(&mut raw).clone();
    composer["kind"] = json!("composer-action");
    composer["id"] = json!("plugin.example.compose");
    raw["clientExtensions"]["contributions"]
        .as_array_mut()
        .unwrap()
        .push(composer.clone());
    parse(&raw).unwrap();

    let mut card = composer;
    card["kind"] = json!("message-content");
    card["id"] = json!("plugin.example.card");
    raw["clientExtensions"]["contributions"][2] = card;
    assert!(
        parse(&raw)
            .unwrap_err()
            .to_string()
            .contains("vocabulary 1")
    );

    raw["clientExtensions"]["contributions"][2]["variants"] =
        json!([bundle_variant(), {"id":"card"}]);
    let passed = parse(&raw).unwrap();
    let card = passed.contribution("plugin.example.card").unwrap();
    assert!(card.expand(&card.variants[0]).bundle.is_some());
    assert!(card.expand(&card.variants[1]).detail.is_none());
    raw["clientExtensions"]["contributions"][2]["variants"][1]["schema"] = json!({"title":"Card","blocks":[{"kind":"stats","items":[
        {"label":"Total","valuePath":"/total"}, {"label":"Count","valuePath":"/count"}
    ]}]});
    raw["clientExtensions"]["contributions"][2]["variants"][1]["requires"] =
        json!({"blocks":["stats"]});
    let mut implicit = raw.clone();
    let card = &mut implicit["clientExtensions"]["contributions"][2];
    let schema = card["variants"][1]["schema"].take();
    card["variants"] = json!([]);
    card["schema"] = schema;
    assert!(
        parse(&implicit)
            .unwrap_err()
            .to_string()
            .contains("vocabulary 1")
    );
    assert!(
        parse(&raw)
            .unwrap_err()
            .to_string()
            .contains("vocabulary 1")
    );
}

fn bundle(raw: &Value) -> Result<BundleManifest, BundleError> {
    BundleManifest::from_json(&serde_json::to_vec(raw).unwrap())
}

fn bundle_json() -> Value {
    json!({
        "id":"page","bridge":1,"permissions":["plugin.http","flow","ui.navigate","media.read"],
        "operations":[OPERATION,"plugin.example.transient","plugin.example.other"],
        "capabilities":["documentCapture","reauthenticate"],
        "flows":[{"flow":"flow.verify"},{"pluginId":"@funds","flow":"flow.pay"}]
    })
}

#[test]
fn signed_bundle_flows_require_declared_targets_and_reach_the_catalog() {
    let mut raw = manifest();
    declare_bundle(&mut raw);
    page(&mut raw)["variants"] = json!([bundle_variant()]);
    page(&mut raw)["variants"][0]["requires"]["actions"] = json!(["complete"]);
    let bundle = &mut raw["clientExtensions"]["webBundles"][0];
    bundle["flows"] = json!([
        {"flow":"flow.verify"},
        {"pluginId":"plugin.identity","flow":"flow.check"},
        {"pluginId":"@funds","flow":"flow.pay"}
    ]);
    let parsed = parse(&raw).unwrap();
    let decl = parsed.client_extensions.web_bundle("page").unwrap();
    assert_eq!(
        serde_json::to_value(decl).unwrap()["flows"],
        raw["clientExtensions"]["webBundles"][0]["flows"]
    );
    let projected: ProjectedWebBundle = serde_json::from_value(json!({
        "id":"page","sha256":"a".repeat(64),"urls":["https://example.com/page.fwb"]
    }))
    .unwrap();
    assert_eq!(projected.catalog_entry(decl).flows, decl.flows);
    assert_eq!(projected.catalog_entry(decl).declared(), *decl);

    for rejected in [
        json!([{"flow":"flow.missing"}]),
        json!([{"pluginId":"plugin.unknown","flow":"flow.check"}]),
        json!([{"pluginId":"@unknown","flow":"flow.pay"}]),
        json!([{"flow":"flow.verify"},{"flow":"flow.verify"}]),
        json!([{"flow":FLOW}]),
    ] {
        raw["clientExtensions"]["webBundles"][0]["flows"] = rejected;
        assert!(parse(&raw).unwrap_err().to_string().contains("flows"));
    }
}

#[test]
fn bundle_accepts_sealed_commands_flows_and_capabilities_but_refuses_invalid_references() {
    let mut raw = manifest();
    declare_bundle(&mut raw);
    page(&mut raw)["variants"] = json!([bundle_variant()]);
    let variant = &mut page(&mut raw)["variants"][0];
    variant["requires"]["actions"] = json!(["complete"]);

    let mut transient = op(&mut raw).clone();
    let transient = transient.as_object_mut().unwrap();
    transient.remove("sealed");
    transient.insert("id".into(), json!("transient"));
    transient.insert("http".into(), json!({"method":"POST","path":"/transient"}));
    transient.insert("transient".into(), json!(true));
    raw["capabilities"][0]["operations"]
        .as_array_mut()
        .unwrap()
        .push(json!(transient));
    let mut payload = bundle_json();
    payload["operations"] = json!([OPERATION]);
    payload["flows"]
        .as_array_mut()
        .unwrap()
        .push(json!({"pluginId":"plugin.identity","flow":"flow.check"}));
    raw["clientExtensions"]["webBundles"][0]["flows"] = payload["flows"].clone();
    let manifest = parse(&raw).unwrap();
    let declaration = manifest.client_extensions.web_bundle("page").unwrap();
    let mut raw = payload;
    assert_eq!(
        bundle(&raw).unwrap().validate_for(declaration, &manifest),
        Ok(())
    );

    for reference in [
        json!({"pluginId":"plugin.unknown","flow":"flow.verify"}),
        json!({"pluginId":"@missing","flow":"flow.verify"}),
        json!({"flow":"flow.missing"}),
    ] {
        let mut bad = raw.clone();
        bad["flows"] = json!([reference]);
        assert!(matches!(
            bundle(&bad).unwrap().validate_for(declaration, &manifest),
            Err(BundleError::UndeclaredFlow { .. })
        ));
    }
    for flows in [
        json!([{"flow":FLOW}]),
        json!([{"flow":"flow.verify","extra":true}]),
        json!([{"flow":"flow.verify"},{"flow":"flow.verify"}]),
    ] {
        let mut bad = raw.clone();
        bad["flows"] = flows;
        assert!(bundle(&bad).is_err());
    }
    let mut mismatched = raw.clone();
    mismatched["flows"].as_array_mut().unwrap().reverse();
    assert_eq!(
        bundle(&mismatched)
            .unwrap()
            .validate_for(declaration, &manifest),
        Err(BundleError::DeclarationMismatch("flows"))
    );
    mismatched["flows"] = json!([
        {"pluginId":PLUGIN,"flow":"flow.verify"},
        {"pluginId":"@funds","flow":"flow.pay"},
        {"pluginId":"plugin.identity","flow":"flow.check"}
    ]);
    assert_eq!(
        bundle(&mismatched)
            .unwrap()
            .validate_for(declaration, &manifest),
        Err(BundleError::DeclarationMismatch("flows"))
    );
    let mut bad = raw.clone();
    bad["capabilities"] = json!(["camera"]);
    assert!(matches!(
        bundle(&bad).unwrap().validate_for(declaration, &manifest),
        Err(BundleError::UndeclaredCapability(_))
    ));
    raw["operations"] = json!(["plugin.example.transient"]);
    assert!(matches!(
        bundle(&raw).unwrap().validate_for(declaration, &manifest),
        Err(BundleError::TransientOperation(_))
    ));
}

fn catalog_plugin() -> ClientPlugin {
    serde_json::from_value(json!({
        "pluginId":PLUGIN, "version":"1.0.0", "manifestDigest":"sha256:00", "grantRevision":1,
        "operations":[OPERATION,"plugin.example.other","plugin.example.transient"],
        "transientOperations":["plugin.example.transient"],
        "httpRoutes":{"plugin.example.other":{"method":"POST","path":"/other"}},
        "sealedOperations":{(OPERATION):{"field":"code","kind":"pin","prompt":"Enter your code to verify"}},
        "navigationTargets":["@funds","plugin.identity"],
        "flowTargets":[{"flow":"flow.verify"},{"pluginId":"plugin.identity","flow":"flow.check"}],
        "extensions":{"platforms":["web"],"contributions":[],"nativeCapabilities":["documentCapture","reauthenticate"],
          "webBundles":[{"id":"page","sha256":"a".repeat(64),"size":50,"bridge":1,
                          "permissions":["plugin.http","flow","ui.navigate","media.read"]}]}
    })).unwrap()
}

fn grant() -> BridgeGrant {
    let plugin = catalog_plugin();
    BridgeGrant::new(
        &bundle(&bundle_json()).unwrap(),
        plugin.web_bundle("page").unwrap(),
        &plugin,
        &["documentCapture".to_owned(), "reauthenticate".to_owned()]
            .into_iter()
            .collect(),
    )
}

#[test]
fn catalog_aliases_resolve_granted_journeys_and_navigation_to_concrete_plugins() {
    let mut plugin = catalog_plugin();
    assert!(
        serde_json::to_value(&plugin)
            .unwrap()
            .get("dependencyAliases")
            .is_none()
    );
    let bindings = json!({"funds":"plugin.first","unlisted":"plugin.other"});
    let mut catalog = serde_json::to_value(&plugin).unwrap();
    catalog["dependencyAliases"] = bindings.clone();
    plugin = serde_json::from_value(catalog).unwrap();
    assert_eq!(
        serde_json::to_value(&plugin).unwrap()["dependencyAliases"],
        bindings
    );
    let schema = serde_json::to_value(schemars::schema_for!(ClientPlugin)).unwrap();
    assert_eq!(
        schema["properties"]["dependencyAliases"]["additionalProperties"]["type"],
        "string"
    );

    let reference = |target: Option<&str>, flow: &str| FlowRef {
        plugin_id: target.map(str::to_owned),
        flow: flow.to_owned(),
    };
    let alias = reference(Some("@funds"), "flow.pay");
    let direct = reference(Some("plugin.identity"), "flow.check");
    let local = reference(None, "flow.verify");
    plugin.flow_targets.insert(alias.clone());
    let mut bundle = bundle(&bundle_json()).unwrap();
    bundle.flows.push(direct.clone());

    let mut grant = BridgeGrant::new(
        &bundle,
        plugin.web_bundle("page").unwrap(),
        &plugin,
        &Default::default(),
    );
    assert_eq!(
        serde_json::to_value(&grant).unwrap()["dependencyAliases"],
        bindings
    );
    for (flow, provider) in [
        (&local, PLUGIN),
        (&direct, "plugin.identity"),
        (&alias, "plugin.first"),
    ] {
        assert_eq!(grant.resolve_flow_plugin_id(flow), Some(provider));
    }
    assert_eq!(grant.resolve_navigation_plugin_id(None), Some(PLUGIN));
    assert_eq!(
        grant.resolve_navigation_plugin_id(Some("plugin.identity")),
        Some("plugin.identity")
    );
    assert_eq!(
        grant.resolve_navigation_plugin_id(Some("@funds")),
        Some("plugin.first")
    );
    assert_eq!(grant.resolve_navigation_plugin_id(Some("@unlisted")), None);
    assert_eq!(
        grant.resolve_flow_plugin_id(&reference(Some("@funds"), "flow.unlisted")),
        None
    );

    // The reference remains authorized even when no specific provider can be found.
    grant.dependency_aliases.remove("funds");
    assert_eq!(
        call(
            &grant,
            BridgeMethod::FlowStart,
            serde_json::to_value(&alias).unwrap()
        ),
        Ok(())
    );
    assert_eq!(
        call(
            &grant,
            BridgeMethod::UiNavigate,
            json!({"pluginId":"@funds","page":"page.home"})
        ),
        Ok(())
    );
    assert_eq!(grant.resolve_flow_plugin_id(&alias), None);
    assert_eq!(grant.resolve_navigation_plugin_id(Some("@funds")), None);

    grant
        .dependency_aliases
        .insert("funds".into(), "@unlisted".into());
    assert_eq!(grant.resolve_flow_plugin_id(&alias), None);
    assert_eq!(grant.resolve_navigation_plugin_id(Some("@funds")), None);
}

fn call(grant: &BridgeGrant, method: BridgeMethod, params: Value) -> Result<(), BridgeErrorCode> {
    grant.authorize(&BridgeRequest::decode(method, params)?)
}

#[test]
fn sealed_authorization_uses_only_granted_local_sealed_commands_and_forbids_the_field() {
    use BridgeErrorCode::{InvalidParams, PermissionDenied};
    use BridgeMethod::{PluginHttp, SealedRun};
    let grant = grant();
    let sealed =
        |operation, input| json!({"operation":operation,"input":input,"commandId":"test-1"});
    assert_eq!(
        call(&grant, SealedRun, sealed(OPERATION, json!({}))),
        Ok(())
    );
    assert_eq!(
        call(&grant, PluginHttp, json!({"method":"POST","path":"/other"})),
        Ok(())
    );
    assert_eq!(
        call(
            &grant,
            PluginHttp,
            json!({"method":"POST","path":"/verify"})
        ),
        Err(BridgeErrorCode::NotFound)
    );
    for operation in [
        "plugin.example.other",
        "plugin.example.transient",
        "plugin.identity.verify",
    ] {
        assert_eq!(
            call(&grant, SealedRun, sealed(operation, json!({}))),
            Err(PermissionDenied)
        );
    }
    assert_eq!(
        call(&grant, SealedRun, sealed(OPERATION, json!({"code":null}))),
        Err(InvalidParams)
    );
    assert_eq!(
        call(
            &BridgeGrant::default(),
            SealedRun,
            sealed(OPERATION, json!({}))
        ),
        Err(PermissionDenied)
    );
}

#[test]
fn bridge_flow_navigation_and_protected_view_require_their_respective_grants() {
    use BridgeErrorCode::PermissionDenied;
    use BridgeMethod::{FlowComplete, FlowStart, HostCapability, UiNavigate, UiViewProtected};
    let mut grant = grant();
    assert_eq!(
        call(&grant, FlowStart, json!({"flow":"flow.verify","input":7})),
        Ok(())
    );
    for target in [
        json!({"pluginId":"@funds","flow":"flow.pay"}),
        json!({"pluginId":"plugin.identity","flow":"flow.check"}),
    ] {
        assert_eq!(call(&grant, FlowStart, target), Err(PermissionDenied));
    }
    assert_eq!(call(&grant, FlowComplete, json!({})), Err(PermissionDenied));
    grant.flow_entry = true;
    assert!(grant.permissions.remove(&BridgePermission::Flow));
    assert_eq!(
        call(&grant, FlowStart, json!({"flow":"flow.verify"})),
        Err(PermissionDenied)
    );
    assert_eq!(
        call(&grant, FlowComplete, json!({"output":{"state":"ok"}})),
        Ok(())
    );
    assert_eq!(
        call(
            &grant,
            UiNavigate,
            json!({"pluginId":"@funds","page":"page.home"})
        ),
        Ok(())
    );
    assert_eq!(
        call(
            &grant,
            UiNavigate,
            json!({"pluginId":"plugin.identity","page":"plugin.identity.page.home"})
        ),
        Ok(())
    );
    assert_eq!(
        call(
            &grant,
            UiNavigate,
            json!({"pluginId":"plugin.unknown","page":"plugin.unknown.page.home"})
        ),
        Err(PermissionDenied)
    );
    let view = json!({"fileId":"private-1","upload":"photo"});
    assert_eq!(call(&grant, UiViewProtected, view.clone()), Ok(()));
    assert_eq!(
        call(&BridgeGrant::default(), UiViewProtected, view),
        Err(PermissionDenied)
    );
    let capture = json!({"name":"documentCapture","params":{"upload":"result"}});
    assert_eq!(call(&grant, HostCapability, capture.clone()), Ok(()));
    assert_eq!(
        call(&BridgeGrant::default(), HostCapability, capture),
        Err(PermissionDenied)
    );
}

#[test]
fn new_bridge_methods_are_v1_with_strict_bounded_parameters_and_typed_results() {
    use BridgeErrorCode::{InvalidParams, PayloadTooLarge};
    use BridgeMethod::*;
    for (method, valid) in [
        (
            SealedRun,
            json!({"operation":OPERATION,"input":{},"commandId":"test-1"}),
        ),
        (FlowStart, json!({"flow":"flow.verify","pluginId":"@funds"})),
        (FlowComplete, json!({"output":true})),
        (
            UiViewProtected,
            json!({"fileId":"private-1","upload":"photo"}),
        ),
        (UiNavigate, json!({"page":"page.home","pluginId":"@funds"})),
    ] {
        assert_eq!(method.since(), BRIDGE_VERSION);
        assert_eq!(
            method.is_operation(),
            matches!(method, SealedRun | FlowStart | UiViewProtected)
        );
        assert_eq!(
            BridgeRequest::decode(method, valid.clone())
                .unwrap()
                .method(),
            method
        );
        let mut extra = valid;
        extra["unexpected"] = json!(true);
        assert_eq!(BridgeRequest::decode(method, extra), Err(InvalidParams));
    }
    for (method, invalid) in [
        (SealedRun, json!({"operation":OPERATION,"input":{}})),
        (
            UiViewProtected,
            json!({"fileId":"f".repeat(129),"upload":"photo"}),
        ),
        (UiViewProtected, json!({"fileId":"file:photo"})),
        (
            UiViewProtected,
            json!({"fileId":"file:photo","upload":"other/path"}),
        ),
        (UiNavigate, json!({"pluginId":"@funds","bundleRoute":"/"})),
        (FlowStart, json!({"flow":FLOW})),
    ] {
        assert_eq!(BridgeRequest::decode(method, invalid), Err(InvalidParams));
    }
    for (method, oversized) in [
        (
            FlowStart,
            json!({"flow":"flow.verify","input":"a".repeat(MAX_UI_ACTION_INPUT_BYTES)}),
        ),
        (
            FlowComplete,
            json!({"output":"a".repeat(MAX_UI_ACTION_INPUT_BYTES)}),
        ),
        (
            SealedRun,
            json!({"operation":OPERATION,"input":{"a":"a".repeat(MAX_UI_ACTION_INPUT_BYTES)},"commandId":"test-1"}),
        ),
    ] {
        assert_eq!(
            BridgeRequest::decode(method, oversized),
            Err(PayloadTooLarge)
        );
    }
    assert_eq!(
        BridgeEvent::parse("flow.result"),
        Some(BridgeEvent::FlowResult)
    );
    assert!(BridgeRequest::decode(EventsSubscribe, json!({"topics":["flow.result"]})).is_ok());
    assert!(BridgeRequest::decode(EventsSubscribe, json!({"topics":["flow.unknown"]})).is_err());
    for status in ["completed", "cancelled", "failed"] {
        let result = json!({"status":status});
        let parsed: FlowResult = serde_json::from_value(result.clone()).unwrap();
        assert_eq!(serde_json::to_value(parsed).unwrap(), result);
    }
    assert!(serde_json::from_value::<FlowResult>(json!({"status":"unknown"})).is_err());
    assert!(serde_json::from_value::<FlowResult>(json!({"status":"failed","extra":true})).is_err());
    for code in ["offline", "outcome_unknown"] {
        let code = BridgeErrorCode::parse(code).unwrap();
        let parsed: BridgeError =
            serde_json::from_value(serde_json::to_value(BridgeError::new(code)).unwrap()).unwrap();
        assert_eq!(parsed.code, code);
        assert!(!code.retryable());
    }
    assert!(serde_json::from_value::<BridgeErrorCode>(json!("outcome-unknown")).is_err());
}

#[test]
fn hello_methods_intersect_host_support_permissions_and_opening_grants() {
    use BridgeMethod::*;
    use std::collections::BTreeSet;
    let mut grant = grant();
    grant.flow_entry = true;
    let host: BTreeSet<_> = BridgeMethod::ALL.iter().copied().collect();
    let pins = BTreeSet::from([SealedKind::Pin]);
    let methods = grant.available_methods(&host, &pins);
    for method in [
        HostHello,
        PluginHttp,
        SealedRun,
        MediaRead,
        UiViewProtected,
        FlowStart,
        FlowComplete,
        HostCapability,
        UiNavigate,
    ] {
        assert!(methods.contains(&method), "{method:?}");
    }
    assert!(!methods.contains(&StorageGet));

    let mut limited_host = host.clone();
    for method in [SealedRun, UiViewProtected, FlowStart, FlowComplete] {
        limited_host.remove(&method);
    }
    let methods = grant.available_methods(&limited_host, &pins);
    assert!(methods.contains(&PluginHttp) && methods.contains(&MediaRead));
    for method in [SealedRun, UiViewProtected, FlowStart, FlowComplete] {
        assert!(!methods.contains(&method), "{method:?}");
    }

    let kinds = BTreeSet::from([SealedKind::Password]);
    assert!(!grant.available_methods(&host, &kinds).contains(&SealedRun));
    assert!(
        !grant
            .available_methods(&host, &BTreeSet::new())
            .contains(&SealedRun)
    );
    grant.operations.remove("plugin.example.other");
    grant.http_routes.clear();
    grant.capabilities.clear();
    grant.flows.clear();
    let methods = grant.available_methods(&host, &pins);
    assert!(methods.contains(&SealedRun) && methods.contains(&FlowComplete));
    for method in [PluginHttp, HostCapability, FlowStart] {
        assert!(!methods.contains(&method), "{method:?}");
    }

    grant.permissions.remove(&BridgePermission::PluginHttp);
    grant.permissions.remove(&BridgePermission::MediaRead);
    grant.permissions.remove(&BridgePermission::Flow);
    let methods = grant.available_methods(&host, &pins);
    assert!(methods.contains(&FlowComplete));
    for method in [SealedRun, MediaRead, UiViewProtected] {
        assert!(!methods.contains(&method), "{method:?}");
    }
    grant.flow_entry = false;
    assert!(
        !grant
            .available_methods(&host, &pins)
            .contains(&FlowComplete)
    );
}

#[test]
fn hello_methods_and_sealed_kinds_are_strict_wire_arrays() {
    let mut raw = json!({
        "bridge":BRIDGE_VERSION,"pluginId":PLUGIN,"version":"1.0.0","route":"/",
        "contributionId":ENTRY,"locale":"en","theme":{"mode":"light"},"presentation":"page",
        "permissions":["media.read"],"methods":["host.hello","media.read","ui.viewProtected"],
        "sealedKinds":["pin","password"]
    });
    let hello: HelloResult = serde_json::from_value(raw.clone()).unwrap();
    assert!(hello.methods.contains(&BridgeMethod::UiViewProtected));
    assert!(hello.sealed_kinds.contains(&SealedKind::Pin));
    let serialized = serde_json::to_value(hello).unwrap();
    assert_eq!(serialized["methods"], raw["methods"]);
    assert_eq!(serialized["sealedKinds"], raw["sealedKinds"]);
    for method in BridgeMethod::ALL {
        let wire = serde_json::to_value(method).unwrap();
        assert_eq!(wire, method.name());
        assert_eq!(BridgeMethod::parse(wire.as_str().unwrap()), Some(*method));
    }
    raw["methods"] = json!(["host.hello", "UiViewProtected"]);
    assert!(serde_json::from_value::<HelloResult>(raw.clone()).is_err());
    raw["methods"] = json!(["host.hello"]);
    raw["sealedKinds"] = json!([]);
    assert!(serde_json::from_value::<HelloResult>(raw.clone()).is_ok());
    raw["sealedKinds"] = json!(["unknown"]);
    assert!(serde_json::from_value::<HelloResult>(raw).is_err());
}
