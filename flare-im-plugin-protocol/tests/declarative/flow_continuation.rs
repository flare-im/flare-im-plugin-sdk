use super::*;
use flare_im_plugin_sdk_protocol::ui::{
    UiActionContinuation, UiActionTarget, UiVocabulary, engine_vocabulary,
    lenient::{Prepared, prepare_contribution},
};

fn prepare() -> Value {
    let mut raw = manifest();
    op(&mut raw).as_object_mut().unwrap().remove("sealed");
    page(&mut raw)["schema"]["actions"][0]["continuation"] = json!({
        "pluginId":"@funds", "flow":"flow.pay", "input":{"intentId":"/intentId"},
        "next":{"page":ENTRY,"input":{
            "packetId":"/operation/arguments/packetId", "authorizationId":"/output/authorizationId"
        }}
    });
    raw
}

fn continuation(raw: &mut Value) -> &mut Value {
    &mut page(raw)["schema"]["actions"][0]["continuation"]
}

#[test]
fn operation_continues_to_an_aliased_flow_and_opens_a_page_only_when_completed() {
    let parsed = parse(&prepare()).unwrap();
    let action = &parsed.contribution(ENTRY).unwrap().schema.actions[0];
    let Some(UiActionContinuation::Flow(flow)) = &action.continuation else {
        panic!("expected a flow continuation");
    };
    assert_eq!(
        flow.flow_ref(),
        FlowRef {
            plugin_id: Some("@funds".into()),
            flow: "flow.pay".into()
        }
    );
    let data = json!({"intentId":"i-1", "arguments":{"packetId":"p-1"}});
    assert_eq!(flow.bind_input(&data).unwrap(), json!({"intentId":"i-1"}));
    let output = Some(json!({"authorizationId":"a-1", "ignored":"value"}));
    let completed = FlowResult {
        status: FlowStatus::Completed,
        output: output.clone(),
    };
    assert_eq!(
        flow.resolve_next(&data, &completed).unwrap(),
        Some(json!({
            "kind":"host", "target":{"kind":"page","page":ENTRY},
            "payload":{"packetId":"p-1","authorizationId":"a-1"}
        }))
    );
    for status in [FlowStatus::Cancelled, FlowStatus::Failed] {
        assert_eq!(
            flow.resolve_next(
                &data,
                &FlowResult {
                    status,
                    output: output.clone()
                }
            )
            .unwrap(),
            None
        );
    }
    let mut raw = prepare();
    continuation(&mut raw)["pluginId"] = Value::Null;
    continuation(&mut raw)["flow"] = json!("flow.verify");
    parse(&raw).unwrap();

    // The completed journey approves the page's finishing action: it runs on landing.
    let mut raw = prepare();
    continuation(&mut raw)["next"]["run"] = json!("done");
    let parsed = parse(&raw).unwrap();
    let Some(UiActionContinuation::Flow(flow)) =
        &parsed.contribution(ENTRY).unwrap().schema.actions[0].continuation
    else {
        panic!("expected a flow continuation");
    };
    assert_eq!(
        flow.resolve_next(&data, &completed).unwrap().unwrap()["run"],
        json!("done")
    );
}

#[test]
fn continuation_rejects_invalid_destinations_and_bindings() {
    for (pointer, value) in [
        ("/pluginId", json!("@missing")),
        ("/pluginId", json!("plugin.undeclared")),
        ("/flow", json!("pay")),
        ("/input/intentId", json!("intentId")),
        ("/next/page", json!("plugin.example.page.undeclared")),
        ("/next/input/authorizationId", json!("/authorizationId")),
    ] {
        let mut raw = prepare();
        *continuation(&mut raw).pointer_mut(pointer).unwrap() = value;
        assert!(parse(&raw).is_err(), "{pointer}");
    }
    let mut raw = prepare();
    continuation(&mut raw)["pluginId"] = Value::Null;
    assert!(
        parse(&raw)
            .unwrap_err()
            .to_string()
            .contains("target flow must be declared")
    );

    let mut raw = prepare();
    continuation(&mut raw)
        .as_object_mut()
        .unwrap()
        .remove("next");
    assert!(parse(&raw).is_err());
    let mut raw = prepare();
    continuation(&mut raw)["page"] = json!(ENTRY);
    assert!(parse(&raw).is_err());
    let mut raw = prepare();
    continuation(&mut raw)["next"]["run"] = json!("missing");
    assert!(parse(&raw).is_err());
    let mut raw = prepare();
    continuation(&mut raw)["next"]["actionId"] = json!("verify");
    assert!(parse(&raw).is_err());
    let mut raw = prepare();
    page(&mut raw)["schema"]["actions"][0]["target"] = json!({"kind":"flow","flow":"flow.verify"});
    assert!(parse(&raw).is_err());
}

#[test]
fn continuation_requires_flow_vocabulary_and_an_available_target() {
    let parsed = parse(&prepare()).unwrap();
    let page = parsed.contribution(ENTRY).unwrap();
    assert!(page.derived_requires().actions.contains("flow"));
    let mut retained = page.clone();
    retained.retain_targets(|_| true);
    assert!(retained.schema.actions.iter().any(|a| a.id == "verify"));
    retained.retain_targets(|target| !matches!(target, UiActionTarget::Flow { .. }));
    assert!(retained.schema.actions.iter().all(|a| a.id != "verify"));

    let mut older = engine_vocabulary();
    older.actions.remove("flow");
    let mut stripped = page.clone();
    stripped.strip_for(&older);
    assert!(stripped.schema.actions.iter().all(|a| a.id != "verify"));
    let read = |vocabulary: &UiVocabulary| {
        let Prepared::Ready(page) =
            prepare_contribution(&serde_json::to_value(page).unwrap(), vocabulary)
        else {
            panic!("expected a readable page");
        };
        page
    };
    assert!(
        read(&engine_vocabulary())
            .schema
            .actions
            .iter()
            .any(|a| a.id == "verify")
    );
    assert!(read(&older).schema.actions.iter().all(|a| a.id != "verify"));
}
