use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use serde_json::{Value, json};

fn manifest() -> Value {
    let mut manifest: Value = serde_json::from_str(
        &include_str!("../../template/platform-plugin.template.json")
            .replace("example.notice", "plugin.notice"),
    )
    .unwrap();
    let op = &mut manifest["capabilities"][0]["operations"][1];
    op["http"]["path"] = json!("/notices/{noticeId}");
    op["inputSchema"] = json!({
        "type": "object",
        "required": ["noticeId"],
        "properties": {
            "noticeId": {"$ref": "#/$defs/NoticeId"},
            "limit": {"type": "integer"}
        },
        "additionalProperties": false,
        "$defs": {"NoticeId": {"type": "string"}}
    });
    op["outputSchema"] = json!({
        "$ref": "#/$defs/Notice",
        "$defs": {"Notice": {"type":"object","required":["title"],"properties":{"title":{"type":"string"}}}}
    });
    manifest["errors"] = json!([{
        "code": "plugin.notice.invalid_title",
        "status": 422, "messages": {"en": "Invalid title", "zh-CN": "标题无效"}, "retryable": false
    }]);
    manifest
}

fn command(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_flare-plugin"))
        .args(args)
        .arg(dir)
        .output()
        .unwrap()
}

fn save(dir: &Path, manifest: &Value) {
    fs::write(
        dir.join("manifest.json"),
        serde_json::to_vec(manifest).unwrap(),
    )
    .unwrap();
}

fn check_invalid(manifest: &Value, reason: &str) {
    let dir = tempfile::tempdir().unwrap();
    save(dir.path(), manifest);
    let result = command(dir.path(), &["check"]);
    let error = String::from_utf8_lossy(&result.stderr);
    assert!(!result.status.success(), "accepted {reason}");
    assert!(error.contains(reason), "expected {reason}: {error}");
}

#[test]
fn check_rejects_invalid_http_contracts() {
    let mut raw = manifest();
    let mut other = raw["capabilities"][0]["operations"][1].clone();
    other["id"] = json!("other");
    for path in ["/notices/{noticeId}", "/notices/latest"] {
        let mut overlap = raw.clone();
        other["http"]["path"] = json!(path);
        overlap["capabilities"][0]["operations"]
            .as_array_mut()
            .unwrap()
            .push(other.clone());
        check_invalid(&overlap, "duplicate or overlapping HTTP routes");
    }
    for path in ["/notices/{missing}", "/notices/{limit}"] {
        let mut invalid = raw.clone();
        invalid["capabilities"][0]["operations"][1]["http"]["path"] = json!(path);
        check_invalid(&invalid, "required string in inputSchema");
    }
    for field in ["notice_id", "NoticeId"] {
        let mut invalid = raw.clone();
        let op = &mut invalid["capabilities"][0]["operations"][1];
        op["http"]["path"] = json!(format!("/notices/{{{field}}}"));
        op["inputSchema"] = json!({
            "type": "object", "required": [field], "properties": { (field): {"type": "string"} }
        });
        check_invalid(&invalid, "lowerCamelCase path parameters");
    }
    let mut optional = raw.clone();
    optional["capabilities"][0]["operations"][1]["inputSchema"]["required"] = json!([]);
    check_invalid(&optional, "required string in inputSchema");
    let mut reserved = raw.clone();
    reserved["capabilities"][0]["operations"][1]["http"]["path"] = json!("/_flare/config");
    check_invalid(&reserved, "operations.http.path");
    let mut write_on_read = raw.clone();
    write_on_read["capabilities"][0]["operations"][1]["transient"] = json!(true);
    check_invalid(&write_on_read, "command operations only");
    let mut read_on_write = raw.clone();
    read_on_write["capabilities"][0]["operations"][0]["ownerScoped"] = json!(true);
    check_invalid(&read_on_write, "query operations only");
    let mut invalid_method = raw.clone();
    invalid_method["capabilities"][0]["operations"][0]["http"]["method"] = json!("OPTIONS");
    check_invalid(&invalid_method, "invalid manifest JSON");
    let mut missing = raw.clone();
    missing["capabilities"][0]["operations"][1]
        .as_object_mut()
        .unwrap()
        .remove("http");
    check_invalid(&missing, "missing HTTP binding");
    for (field, value, reason) in [
        ("code", json!("plugin.foreign.invalid_title"), "errors.code"),
        (
            "code",
            json!("plugin.plugin.notice.invalid_title"),
            "errors.code",
        ),
        ("code", json!("plugin.notice.invalidTitle"), "errors.code"),
        ("status", json!(302), "errors.status"),
        ("messages", json!({}), "errors.messages"),
    ] {
        let mut invalid = raw.clone();
        invalid["errors"][0][field] = value;
        check_invalid(&invalid, reason);
    }
    let error = raw["errors"][0].clone();
    raw["errors"].as_array_mut().unwrap().push(error);
    check_invalid(&raw, "errors.code");
}

#[test]
fn check_accepts_contract_and_generated_client_drift_fails() {
    let dir = tempfile::tempdir().unwrap();
    save(dir.path(), &manifest());
    for args in [
        &["check"][..],
        &["generate-web-client"][..],
        &["generate-web-client", "--check"][..],
    ] {
        let result = command(dir.path(), args);
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
    }
    let path = dir.path().join("sdk/web/generated/client.ts");
    let code = fs::read_to_string(&path).unwrap();
    assert!(code.contains("function pluginNoticeListRequest(input: pluginNoticeListInput)"));
    assert!(code.contains("pluginNoticeListInputRef0 = (string)"));
    assert!(code.contains("const { noticeId: path2, ...fields } = input"));
    assert!(code.contains("encodeURIComponent(path2)"));
    assert!(code.contains("return client.api.post<pluginNoticePublishOutput>"));
    assert!(code.contains("export const pluginErrors"));
    assert!(code.contains("标题无效"));
    fs::write(&path, "stale").unwrap();
    let result = command(dir.path(), &["generate-web-client", "--check"]);
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("generated client is out of date"));
    assert_eq!(fs::read_to_string(path).unwrap(), "stale");
}

#[test]
fn cli_accepts_a_single_dependency_candidate_and_rejects_an_empty_alias() {
    let dir = tempfile::tempdir().unwrap();
    let mut manifest = manifest();
    manifest["dependencyChoices"] = json!([{
        "alias":"provider", "oneOf":[{"pluginId":"plugin.provider", "versionRange":"^1"}]
    }]);
    save(dir.path(), &manifest);
    let result = command(dir.path(), &["check"]);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    manifest["dependencyChoices"][0]["oneOf"] = json!([]);
    check_invalid(&manifest, "expected 1..=8 members");
}
