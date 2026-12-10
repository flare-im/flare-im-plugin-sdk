use std::{fs, process::Command};

use flare_im_plugin_sdk_protocol::ui::MAX_UI_TEXT_BYTES;
use serde_json::{Value, json};

#[test]
fn check_accepts_a_localized_sealed_prompt_and_rejects_bad_prompts() {
    let temp = tempfile::tempdir().unwrap();
    let cli = env!("CARGO_BIN_EXE_flare-plugin");
    let created = Command::new(cli)
        .current_dir(temp.path())
        .args(["new", "plugin", "acme.poll"])
        .output()
        .unwrap();
    assert!(created.status.success());
    let dir = temp.path().join("acme.poll");
    let path = dir.join("manifest.json");
    let original: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();

    for (sealed, error) in [
        (
            json!({"field":"code","kind":"pin","prompt":"Enter your code to publish"}),
            None,
        ),
        (
            json!({"field":"code","kind":"pin","prompt":"Enter your code to publish",
                "promptI18n":{"zh-CN":"输入安全码以发布"}}),
            None,
        ),
        (
            json!({"field":"code","kind":"pin"}),
            Some("invalid manifest JSON"),
        ),
        (
            json!({"field":"code","kind":"pin","prompt":"x".repeat(MAX_UI_TEXT_BYTES + 1)}),
            Some("operations.sealed.prompt"),
        ),
        (
            json!({"field":"code","kind":"pin","prompt":"Enter your code to publish",
                "promptI18n":{"zh_CN":"输入安全码以发布"}}),
            Some("invalid locale"),
        ),
    ] {
        let mut manifest = original.clone();
        let operation = &mut manifest["capabilities"][0]["operations"][0];
        operation["inputSchema"] = json!({"type":"object","properties":{"code":{"type":"string"}}});
        operation["sealed"] = sealed;
        fs::write(&path, serde_json::to_vec(&manifest).unwrap()).unwrap();
        let checked = Command::new(cli).arg("check").arg(&dir).output().unwrap();
        let stderr = String::from_utf8_lossy(&checked.stderr);
        if let Some(error) = error {
            assert!(
                !checked.status.success() && stderr.contains(error),
                "{stderr}"
            );
        } else {
            assert!(checked.status.success(), "{stderr}");
        }
    }
}
