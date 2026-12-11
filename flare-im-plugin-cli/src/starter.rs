//! Runnable service starters. The publisher chooses each UI surface independently.
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use clap::ValueEnum;
use flare_im_plugin_sdk_protocol::PluginManifest;
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum Pages {
    None,
    App,
    Admin,
    Both,
}

const WEB: &[(&str, &str)] = &[
    (
        "package.json",
        include_str!("../../template/web-bundle/package.json"),
    ),
    (
        "tsconfig.json",
        include_str!("../../template/web-bundle/tsconfig.json"),
    ),
    (
        "src/main.ts",
        include_str!("../../template/web-bundle/src/main.ts"),
    ),
    (
        "src/env.d.ts",
        include_str!("../../template/web-bundle/src/env.d.ts"),
    ),
    (
        "src/app.css",
        include_str!("../../template/web-bundle/src/app.css"),
    ),
    (
        "index.html",
        include_str!("../../template/web-bundle/index.html"),
    ),
    (
        "vite.config.ts",
        include_str!("../../template/web-bundle/vite.config.ts"),
    ),
    (
        "test/dev-mocks.test.mjs",
        include_str!("../../template/web-bundle/test/dev-mocks.test.mjs"),
    ),
];

fn query(id: &str, permission: &str, output: Value) -> Value {
    json!({"id":id,"http":{"method":"GET","path":format!("/{id}")},"idempotent":true,"timeoutMs":3000,"permissionIds":[permission],
        "inputSchema":{"type":"object","additionalProperties":false},
        "outputSchema":output})
}

fn web_project(
    files: &mut Vec<(String, String)>,
    surface: &str,
    id: &str,
    page: &str,
    title: &str,
) {
    for (path, source) in WEB {
        files.push((format!("{surface}/{path}"), source.replace("example.notice.board", page)
            .replace("pluginManifest: \"../platform-plugin.template.json\"", "pluginManifest: \"../manifest.json\"")
            .replace("example.notice", id).replace("example-notice-web","flare-starter-page")
            .replace("\"@flareim/plugin-sdk-web\": \"^1.0.0\"", "\"@flareim/plugin-sdk-web\": \"file:../../flare-im-plugin-sdk/flare-im-plugin-web-sdk\"")
            .replace("Notices",title)));
    }
}

pub fn project(
    parent: &Path,
    id: &str,
    meta: bool,
    pages: Pages,
    read_from: Option<&str>,
) -> Result<PathBuf> {
    // Validate the identifier before interpolating it into filenames or source.
    let mut manifest: Value = serde_json::from_str(&super::scaffold::manifest_for(id))?;
    let checked = PluginManifest::from_json(&serde_json::to_vec(&manifest)?)
        .context("invalid plugin identifier")?;
    anyhow::ensure!(checked.plugin_id == id, "invalid plugin identifier");
    let app = matches!(pages, Pages::App | Pages::Both);
    let admin = matches!(pages, Pages::Admin | Pages::Both);
    let (title, english) = if meta {
        ("服务说明", "Service information")
    } else {
        ("应用公告", "Application notice")
    };
    let label = json!({"zh-CN":title,"en-US":english});
    let read = format!("{id}.read");
    let inspect = format!("{id}.inspect");
    let facts = format!("{id}.facts");
    let string_output = |key: &str| json!({"type":"object","required":[key],"properties":{(key):{"type":"string"}}});
    let mut operations = vec![query("read", &read, string_output("text"))];
    if admin {
        let mut inspect_query = query(
            "inspect",
            &read,
            json!({"type":"object","required":["items"],
            "properties":{"items":{"type":"array","items":{"type":"object"}}}}),
        );
        inspect_query["http"]["audience"] = json!("staff");
        inspect_query["inputSchema"] = json!({"type":"object"});
        operations.push(inspect_query);
    }
    if meta {
        let mut operation = query("facts", &read, string_output("message"));
        operation.as_object_mut().unwrap().remove("http");
        operations.push(operation);
        manifest["serviceOperations"] = json!([{"operation":facts,"mode":"user"}]);
    }
    manifest["displayName"] = json!(english);
    manifest["displayNameI18n"] = label.clone();
    manifest["description"] = json!(english);
    manifest["capabilities"][0]["operations"] = json!(operations);
    manifest["permissions"] = json!([{"id":read,"description":english,"dataScopes":[format!("{id}.view")],"riskLevel":"low"}]);
    manifest["configurationSchema"] = json!({"type":"object","additionalProperties":false,"properties":{
        "message":{"type":"string","maxLength":160,"title":title,"default":title}}});
    if let Some(target) = read_from {
        anyhow::ensure!(
            !meta && target != id,
            "expected a different metaservice as the read target"
        );
        anyhow::ensure!(
            flare_im_plugin_sdk_protocol::service::valid_id(&format!("{target}.facts")),
            "invalid target service operation"
        );
        manifest["dependencies"] =
            json!([{"pluginId":target,"versionRange":"^1.0.0","optional":true}]);
        manifest["capabilities"][0]["operations"][0]["hostCapabilities"] =
            json!(["plugin.service.dispatch"]);
        manifest["permissions"][0]["dataScopes"] =
            json!([format!("{id}.view"), "plugin.service.dispatch"]);
        manifest["configurationSchema"]["properties"]["useServiceMessage"] =
            json!({"type":"boolean","title":"从元服务读取内容","default":false});
    }
    let mut gates = json!({"operations":[read]});
    if app {
        gates["contributions"] = json!([format!("{id}.entry"), format!("{id}.home")]);
    }
    if meta {
        gates["serviceOperations"] = json!([facts]);
    }
    manifest["features"] = json!([{"id":"read","label":label,"description":label,
        "risk":"low","defaultEnabled":true,"gates":gates}]);
    let mut files: Vec<(String, String)> = Vec::new();
    if let Some(target) = read_from {
        files.push((
            "src/delegation.rs".into(),
            include_str!("../templates/starter/delegation.rs.tmpl").replace("{{target}}", target),
        ));
    }
    if app {
        let page_id = format!("{id}.home");
        manifest["clientExtensions"]["contributions"] = json!([
            {"id":format!("{id}.entry"),"kind":"account-entry","schemaVersion":1,"icon":"star","requiredPermissions":[read],
                "preview":{},"schema":{"title":title,"actions":[{"id":"open","label":title,"target":{"kind":"page","page":page_id}}]}},
            {"id":page_id,"kind":"page","schemaVersion":1,"requiredPermissions":[read],"source":{"operation":read},
                "schema":{"title":title,"fields":[{"label":title,"path":"/text"}]},
                "preview":{"text":title},"variants":[
                {"id":"vue","requires":{"bundle":{"id":"app","bridge":1}},"bundle":{"id":"app","route":"/"}},
                {"id":"basic","schema":{"title":title,"fields":[{"label":title,"path":"/text"}]}}]}]);
        manifest["clientExtensions"]["webBundles"] =
            json!([{"id":"app","sha256":"0".repeat(64),"size":1,"bridge":1}]);
        web_project(&mut files, "app", id, &page_id, english);
        files.push(("app/bundle.json".into(),serde_json::to_string_pretty(&json!({"id":"app","entry":"index.html",
            "bridge":1,"permissions":["plugin.http"],"operations":[read],"capabilities":[],"locales":["zh-CN","en"]}))?));
        files.push((
            "app/src/App.vue".into(),
            include_str!("../templates/starter/App.vue.tmpl")
                .replace("{{title}}", title)
                .replace("{{english}}", english),
        ));
        files.push((
            "app/dev-mocks.mjs".into(),
            format!(
                "export default {{ http: {{ '{}': async () => ({{ text: '{}' }}) }} }};\n",
                read, title
            ),
        ));
    }
    if admin {
        files.push((
            "examples/admin-page.http".into(),
            include_str!("../templates/starter/admin-page.http.tmpl").replace("{{id}}", id),
        ));
        manifest["admin"] = json!({"contractVersion":1,
            "permissions":[{"id":"view","label":label,"risk":"low","defaultRoles":["tenant_owner"]}],
            "operations":[{"id":inspect,"permission":"view"}],
            "navigation":[{"id":"home","section":"operations","label":label,"page":"home"}],
            "pages":[{"id":"home","kind":"list","permission":"view","document":{"title":title,"blocks":[{"kind":"rows","source":inspect,"path":"/items","keyPath":"/id","columns":[{"label":title,"path":"/message"}]}]}}]});
        let bundles = &mut manifest["clientExtensions"]["webBundles"];
        if bundles.is_null() {
            *bundles = json!([]);
        }
        bundles
            .as_array_mut()
            .unwrap()
            .push(json!({"id":"admin","sha256":"0".repeat(64),"size":1,"bridge":1}));
        manifest["admin"]["pageBundles"] = json!({"home":"admin"});
        web_project(&mut files, "admin", id, "home", english);
        let preview = json!({"hello":{"arguments":{"page":{"title":title,"blocks":[
            {"kind":"rows","rows":[{"key":"settings","cells":[{"text":title}]}]}
        ]}}}});
        files.push((
            "admin/dev-mocks.mjs".into(),
            format!("export default {preview};\n"),
        ));
        files.push(("admin/bundle.json".into(),serde_json::to_string_pretty(&json!({
            "id":"admin","entry":"index.html","bridge":1,"permissions":[],"operations":[],"capabilities":[],"locales":["zh-CN","en"]}))?));
        files.push((
            "admin/src/App.vue".into(),
            include_str!("../templates/starter/Admin.vue.tmpl")
                .replace("{{title}}", title)
                .replace("{{english}}", english),
        ));
    }
    let raw = serde_json::to_string_pretty(&manifest)? + "\n";
    PluginManifest::from_json(raw.as_bytes()).context("invalid starter manifest")?;
    const STAFF_HANDLER: &str = r#"            STAFF => {
                let staff = flare_im_plugin_sdk::host::verify_staff_call(&request, &self.0).await?;
                json!({"items": [{"id": "settings", "message": configured_message(&staff.configuration)}]})
            }
"#;
    const SERVICE_HANDLER: &str = r#"            FACTS => {
                let service = self.0.verify_service_call(&request).await?;
                json!({"message": configured_message(&service.configuration)})
            }
"#;
    let mut operations = vec!["READ"];
    if admin {
        operations.push("STAFF");
    }
    if meta {
        operations.push("FACTS");
    }
    let product = id.replace(['.', '-'], "_");
    let service = include_str!("../templates/starter/main.rs.tmpl")
        .replace("{{delegate_module}}", if read_from.is_some() { "mod delegation;\n" } else { "" })
        .replace("{{config_keys}}", if read_from.is_some() { "\"message\" | \"useServiceMessage\"" } else { "\"message\"" })
        .replace("{{delegate_validation}}", if read_from.is_some() {
            "    if config.get(\"useServiceMessage\").is_some_and(|v| !v.is_boolean()) {\n        return Err(\"useServiceMessage must be a boolean\");\n    }\n"
        } else { "" })
        .replace("{{user_read}}", if read_from.is_some() {
            "delegation::message(&self.0, self.1.as_ref(), &user).await?"
        } else { "configured_message(&user.configuration)" })
        .replace("{{bridge_field}}", if read_from.is_some() { ", Option<flare_im_plugin_sdk::host::resource::HostResourceClient>" } else { "" })
        .replace("{{bridge_arg}}", if read_from.is_some() { ", flare_im_plugin_sdk::membership::bridge(&host).await?" } else { "" })
        .replace("{{product}}", &product)
        .replace("{{prefix}}", &format!("FLARE_PLUGIN_{}", product.to_ascii_uppercase()))
        .replace("{{default}}", title)
        .replace(
            "{{staff_const}}",
            if admin {
                "const STAFF: &str = \"{{id}}.inspect\";\n"
            } else {
                ""
            },
        )
        .replace(
            "{{service_const}}",
            if meta {
                "const FACTS: &str = \"{{id}}.facts\";\n"
            } else {
                ""
            },
        )
        .replace("{{staff_handler}}", if admin { STAFF_HANDLER } else { "" })
        .replace(
            "{{service_handler}}",
            if meta { SERVICE_HANDLER } else { "" },
        )
        .replace("{{operations}}", &operations.join(", "))
        .replace("{{id}}", id);
    let service_example = match read_from {
        Some(target) => format!("本插件的 `src/delegation.rs` 通过 Core 资源桥委托调用 `{target}.facts`。应用配置 `useServiceMessage` 默认为 false，读取本地公告。设为 true 时，须先在同一应用启用并发布目标服务功能，并给本插件部署配置 `product.bridge_url`、运行时签名凭据及配套的 Core 验签公钥。打开 App 页即可读取元服务的文字。目标不可用或缺少授权时返回查询错误。"),
        None if meta => "本元服务通过 `verify_service_call` 验证委托，向获准的调用方提供 `{{id}}.facts`，返回本应用的 `message`。".to_owned(),
        None => "要生成附带跨插件委托示例的项目，在 new plugin 命令中加入 `--read-from example.directory`。".to_owned(),
    };
    files.extend([
        ("manifest.json".into(), raw),
        (
            "Cargo.toml".into(),
            include_str!("../templates/starter/Cargo.toml.tmpl")
                .replace("{{crate}}", &id.replace('.', "-")),
        ),
        ("src/main.rs".into(), service),
        (
            "README.md".into(),
            include_str!("../templates/starter/README.md.tmpl")
                .replace("{{service_example}}", &service_example)
                .replace(
                    "{{prefix}}",
                    &format!("FLARE_PLUGIN_{}", product.to_ascii_uppercase()),
                )
                .replace("{{id}}", id)
                .replace("{{title}}", title),
        ),
        (
            "CHANGELOG.md".into(),
            "# 1.0.0\n\nInitial release.\n".into(),
        ),
        (
            ".gitignore".into(),
            "target/\nnode_modules/\ndist/\n*.fpkg\n*.fwb\n*.pem\n".into(),
        ),
    ]);
    let content: Vec<_> = files
        .iter()
        .map(|(p, v)| (p.as_str(), v.as_str()))
        .collect();
    super::scaffold::write_new(&parent.join(id), &content)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn both_starters_keep_independent_surfaces_and_delegation() {
        for meta in [false, true] {
            for pages in [Pages::None, Pages::App, Pages::Admin, Pages::Both] {
                let tmp = tempfile::tempdir().unwrap();
                let dir = project(tmp.path(), "demo.notice", meta, pages, None).unwrap();
                let raw = fs::read(dir.join("manifest.json")).unwrap();
                let manifest = PluginManifest::from_json(&raw).unwrap();
                let source: Value = serde_json::from_slice(&raw).unwrap();
                let app = matches!(pages, Pages::Both | Pages::App);
                let admin = matches!(pages, Pages::Both | Pages::Admin);
                assert_eq!(dir.join("app/src/App.vue").is_file(), app);
                assert_eq!(dir.join("admin/src/App.vue").is_file(), admin);
                assert_eq!(!manifest.client_extensions.contributions.is_empty(), app);
                assert_eq!(manifest.admin.is_some(), admin);
                assert_eq!(manifest.service_operations.len(), usize::from(meta));
                if app {
                    let variants = &source["clientExtensions"]["contributions"][1]["variants"];
                    assert_eq!(variants[0]["bundle"]["id"], "app");
                    assert_eq!(variants[1]["id"], "basic");
                    assert!(variants[1].get("bundle").is_none());
                    let package = fs::read_to_string(dir.join("app/package.json")).unwrap();
                    assert!(
                        package.contains("file:../../flare-im-plugin-sdk/flare-im-plugin-web-sdk")
                    );
                }
                assert_eq!(source["admin"]["pageBundles"]["home"] == "admin", admin);
                let service = fs::read_to_string(dir.join("src/main.rs")).unwrap();
                assert_eq!(service.contains("verify_staff_call"), admin);
                assert_eq!(service.contains("verify_service_call"), meta);
                assert!(!service.contains("{{id}}"));
                assert_eq!(dir.join("examples/admin-page.http").is_file(), admin);
                assert!(project(tmp.path(), "demo.notice", meta, pages, None).is_err());
            }
        }
    }

    #[test]
    fn paired_read_declares_the_optional_dependency_and_dispatch_scope() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = project(
            tmp.path(),
            "example.bulletin",
            false,
            Pages::Both,
            Some("example.directory"),
        )
        .unwrap();
        let raw = fs::read(dir.join("manifest.json")).unwrap();
        let manifest: Value = serde_json::from_slice(&raw).unwrap();
        // Core reserves top-level data.message for posting a chat card.
        let output = &manifest["capabilities"][0]["operations"][0]["outputSchema"];
        assert_eq!(output["required"], json!(["text"]));
        assert_eq!(output["properties"]["text"]["type"], "string");
        let page = &manifest["clientExtensions"]["contributions"][1];
        assert_eq!(page["schema"]["fields"][0]["path"], "/text");
        assert_eq!(page["variants"][1]["schema"]["fields"][0]["path"], "/text");
        assert_eq!(
            manifest["dependencies"][0],
            json!({"pluginId":"example.directory","versionRange":"^1.0.0","optional":true})
        );
        assert_eq!(
            manifest["configurationSchema"]["properties"]["useServiceMessage"]["default"],
            false
        );
        assert_eq!(
            manifest["capabilities"][0]["operations"][0]["hostCapabilities"],
            json!(["plugin.service.dispatch"])
        );
        assert_eq!(
            manifest["permissions"][0]["dataScopes"],
            json!(["example.bulletin.view", "plugin.service.dispatch"])
        );
        let long_target = format!("demo.{}", "a".repeat(120));
        assert!(
            project(
                tmp.path(),
                "demo.long",
                false,
                Pages::Both,
                Some(&long_target)
            )
            .is_err()
        );
        assert!(!tmp.path().join("demo.long").exists());
        assert!(
            fs::read_to_string(dir.join("src/delegation.rs"))
                .unwrap()
                .contains("\"example.directory.facts\"")
        );
        assert!(
            project(
                tmp.path(),
                "demo.self",
                false,
                Pages::Both,
                Some("demo.self")
            )
            .is_err()
        );
    }
}
