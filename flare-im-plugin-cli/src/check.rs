//! `flare-plugin check`: what is wrong is an error from [`crate::source::load`]; this reports what
//! the platform would accept but a release should not ship with.
use std::fmt::Write;

use flare_im_plugin_sdk_protocol::manifest::{PluginKind, PluginRuntime, UiContribution};
use flare_im_plugin_sdk_protocol::ui::{
    UI_VOCABULARY_VERSION, UiBlock, UiDocument, UiField, UiFieldFormat, UiRequires, base_vocabulary,
};
use serde_json::Value;

use crate::source::PluginSource;

const PLACEHOLDER_DIGEST: &str =
    "sha256:0000000000000000000000000000000000000000000000000000000000000000";
const PLACEHOLDER_SIGNATURE_PREFIX: &str = "REPLACE_";

/// What a client on a vocabulary older than the plugin's newest presentation cannot show: the
/// requirements of the presentation beyond version 1, in words.
fn describe(requires: &UiRequires) -> String {
    let sets = [
        ("blocks", &requires.blocks),
        ("inputs", &requires.inputs),
        ("formats", &requires.formats),
        ("actions", &requires.actions),
        ("native", &requires.native),
        ("renderers", &requires.renderers),
        ("kinds", &requires.kinds),
    ];
    let mut parts: Vec<String> = sets
        .iter()
        .filter(|(_, names)| !names.is_empty())
        .map(|(label, names)| {
            let names: Vec<&str> = names.iter().map(String::as_str).collect();
            format!("{label} {}", names.join(", "))
        })
        .collect();
    if let Some(bundle) = &requires.bundle {
        parts.push(format!("bundle {}", bundle.id));
    }
    parts.join("; ")
}

/// Why `preview` is not enough to render `contribution` (one presentation, variants already
/// expanded): a field whose path the preview lacks, a block that reads nothing the preview holds.
/// The sample is what the market renders, so each presentation must be fully fed by it.
pub(crate) fn preview_problems(contribution: &UiContribution, preview: &Value) -> Vec<String> {
    let view = contribution.resolve(preview, "", "");
    let mut found = Vec::new();
    if !view.available {
        found.push("the preview does not resolve".to_owned());
        return found;
    }
    for field in &contribution.schema.fields {
        if preview.pointer(&field.path).is_none_or(Value::is_null) {
            found.push(format!(
                "field {} reads {}, which the preview does not hold",
                field.label, field.path
            ));
        }
    }
    let shown: Vec<&str> = contribution
        .schema
        .blocks
        .iter()
        .filter(|block| !block.is_hidden_by(preview, ""))
        .map(|block| block.kind_name())
        .collect();
    if view.blocks.len() < shown.len() {
        found.push(format!(
            "{} of {} blocks read nothing the preview holds (blocks: {})",
            shown.len() - view.blocks.len(),
            shown.len(),
            shown.join(", ")
        ));
    }
    found
}

/// What makes a release wrong although the manifest parses: a variant that writes less
/// `requires` than its content uses, and a presentation the contribution's own `preview` cannot
/// render. A contribution without a `preview` is only warned about, in [`warnings`].
pub fn errors(source: &PluginSource) -> Vec<String> {
    let mut found = Vec::new();
    for contribution in &source.manifest.client_extensions.contributions {
        for variant in &contribution.variants {
            let missing = variant.missing_requires(contribution);
            if !missing.is_empty() {
                found.push(format!(
                    "contribution {} variant {} uses {} beyond what its requires states",
                    contribution.id,
                    variant.id,
                    describe(&missing)
                ));
            }
        }
        found.extend(asset_image_errors(contribution));
        let Some(preview) = &contribution.preview else {
            continue;
        };
        for (presentation, _) in contribution.expansions() {
            let name = presentation.variant.as_deref().unwrap_or("(only)");
            for problem in preview_problems(&presentation, preview) {
                found.push(format!(
                    "contribution {} variant {name}: {problem}",
                    contribution.id
                ));
            }
        }
    }
    found
}

/// An image block may name a package asset (`source.asset`), but no client
/// can read package files yet: the engine keeps no copy of the package. Until
/// one does, an image comes from a private upload (`source.filePath`, a
/// `{fileId}` in the data), and a package asset is refused here rather than
/// shown as "unavailable" on every client.
pub(crate) fn asset_image_errors(contribution: &UiContribution) -> Vec<String> {
    let mut found = Vec::new();
    for (presentation, _) in contribution.expansions() {
        let name = presentation.variant.as_deref().unwrap_or("(only)");
        for block in presentation.schema.all_blocks() {
            if let UiBlock::Image(image) = block
                && let Some(asset) = &image.source.asset
            {
                found.push(format!(
                    "contribution {} variant {name}: image {asset} is a package asset, which clients cannot read yet; use a fileId source (filePath)",
                    contribution.id
                ));
            }
        }
    }
    found
}

/// Last path segments that name an enumerated value: a field or column reading one shows the wire
/// value unless it labels its values (docs/plugin-experience.md R3).
const ENUMERATED: [&str; 6] = ["status", "state", "kind", "type", "reason", "reasonCode"];

/// The fields and columns of `document` that read an enumerated value without labelling it.
pub(crate) fn unlabelled_enums(document: &UiDocument) -> Vec<String> {
    let enumerated = |path: &str| {
        path.rsplit('/')
            .next()
            .is_some_and(|last| ENUMERATED.contains(&last))
    };
    let labelled = |values: bool, format: &Option<UiFieldFormat>| {
        values || matches!(format, Some(UiFieldFormat::Enum(_)))
    };
    let mut fields: Vec<&UiField> = document.fields.iter().collect();
    let mut found = Vec::new();
    for block in document.all_blocks() {
        match block {
            UiBlock::Fields(block) => fields.extend(&block.fields),
            UiBlock::Rows(rows) => found.extend(
                rows.columns
                    .iter()
                    .filter(|c| {
                        enumerated(&c.path) && !labelled(!c.values.is_empty(), &c.value_format)
                    })
                    .map(|c| format!("column {} ({})", c.label, c.path)),
            ),
            _ => {}
        }
    }
    found.extend(
        fields
            .into_iter()
            .filter(|f| enumerated(&f.path) && !labelled(!f.values.is_empty(), &f.format))
            .map(|f| format!("field {} ({})", f.label, f.path)),
    );
    found
}

pub fn warnings(source: &PluginSource) -> Vec<String> {
    let manifest = &source.manifest;
    let mut found = Vec::new();
    match &manifest.artifact {
        Some(artifact)
            if artifact.digest == PLACEHOLDER_DIGEST
                || artifact
                    .signature_ref
                    .starts_with(PLACEHOLDER_SIGNATURE_PREFIX) =>
        {
            found.push("artifact still holds the template placeholders".to_owned());
        }
        None if !matches!(manifest.runtime, PluginRuntime::Client) => {
            found.push(
                "no artifact: a shared deployment cannot be bound to this version".to_owned(),
            );
        }
        _ => {}
    }
    if manifest.host_version_range.is_none() {
        found.push("no hostVersionRange: every host counts as compatible".to_owned());
    }
    for contribution in &manifest.client_extensions.contributions {
        if let Some((last, written)) = contribution.expansions().last() {
            let mut needs = last.derived_requires();
            needs.union(written);
            let beyond = needs.beyond(&base_vocabulary());
            if !beyond.is_empty() {
                let who = if contribution.variants.is_empty() {
                    "the only presentation (no variants)"
                } else {
                    "the last variant"
                };
                found.push(format!(
                    "contribution {}: {who} uses {} beyond vocabulary 1 (current: {UI_VOCABULARY_VERSION}): \
                     clients without it get the upgrade placeholder; end with a variant that stays \
                     within vocabulary 1",
                    contribution.id,
                    describe(&beyond)
                ));
            }
        }
        if contribution.preview.is_none() {
            found.push(format!(
                "contribution {} has no preview: the market cannot render a sample",
                contribution.id
            ));
        }
        let mut unlabelled = Vec::new();
        for (presentation, _) in contribution.expansions() {
            unlabelled.extend(unlabelled_enums(&presentation.schema));
            if let Some(detail) = &presentation.detail {
                unlabelled.extend(unlabelled_enums(&detail.document));
            }
        }
        unlabelled.sort();
        unlabelled.dedup();
        for item in unlabelled {
            found.push(format!(
                "contribution {}: {item} shows an enumerated value without `values`: clients \
                 would show its wire value",
                contribution.id
            ));
        }
    }
    if !source.asset_table_is_current() {
        found.push(
            "assets in the manifest differ from assets/: pack will sign the table of assets/"
                .to_owned(),
        );
    }
    if source.readme.is_none() {
        found.push("no README.md".to_owned());
    }
    if source.changelog.is_none() {
        found.push("no CHANGELOG.md".to_owned());
    }
    found
}

pub fn report(source: &PluginSource) -> String {
    let manifest = &source.manifest;
    let kind = match manifest.kind() {
        PluginKind::Im => "im",
        PluginKind::Business => "business",
    };
    let mut text = format!(
        "{} {}\nkind: {kind}\nassets: {}\n",
        manifest.plugin_id,
        manifest.version,
        source.assets.len()
    );
    for error in errors(source) {
        let _ = writeln!(text, "error: {error}");
    }
    for warning in warnings(source) {
        // Writing to a String cannot fail.
        let _ = writeln!(text, "warning: {warning}");
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{scaffold, source};

    #[test]
    fn a_fresh_scaffold_is_valid_and_says_what_is_left_to_fill_in() {
        let parent = tempfile::tempdir().unwrap();
        let dir = scaffold::plugin(parent.path(), "acme.poll").unwrap();
        let text = report(&source::load(&dir).unwrap());
        assert!(
            text.starts_with("acme.poll 1.0.0\nkind: business\n"),
            "{text}"
        );
        assert!(text.contains("warning: artifact still holds"), "{text}");
        assert!(!text.contains("no README.md"), "{text}");
    }

    #[test]
    fn a_stale_asset_table_is_reported() {
        let parent = tempfile::tempdir().unwrap();
        let dir = scaffold::plugin(parent.path(), "acme.poll").unwrap();
        std::fs::create_dir(dir.join("assets")).unwrap();
        std::fs::write(dir.join("assets/icon.png"), b"icon").unwrap();
        let found = warnings(&source::load(&dir).unwrap());
        assert!(
            found.iter().any(|warning| warning.contains("assets/")),
            "{found:?}"
        );
    }

    /// A scaffolded plugin whose manifest gains one `message-content` contribution built from
    /// `contribution`, completed with the identity every contribution needs.
    fn with_contribution(edit: impl FnOnce(&mut serde_json::Value)) -> PluginSource {
        let parent = tempfile::tempdir().unwrap();
        let dir = scaffold::plugin(parent.path(), "acme.poll").unwrap();
        let path = dir.join("manifest.json");
        let mut manifest: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        let mut contribution = serde_json::json!({
            "id": "acme.poll.card",
            "kind": "message-content",
            "entityPath": "/noticeId",
            "requiredPermissions": ["acme.poll.publish"],
            "schemaVersion": 1,
            "schema": {
                "title": "Notice",
                "fields": [{"label": "Title", "path": "/title"}],
                "blocks": [{"kind": "text", "path": "/title", "style": "title"}]
            },
            "preview": {"noticeId": "n1", "title": "Hello", "visits": 12, "series": [1, 2]},
            "variants": [
                {
                    "id": "stats",
                    "requires": {"blocks": ["stats"], "formats": ["count"]},
                    "schema": {
                        "title": "Notice",
                        "blocks": [{"kind": "stats", "items": [
                            {"label": "Visits", "valuePath": "/visits", "format": {"kind": "count"}},
                            {"label": "Again", "valuePath": "/visits"}
                        ]}]
                    }
                },
                {"id": "basic"}
            ]
        });
        edit(&mut contribution);
        manifest["clientExtensions"]["contributions"] = serde_json::json!([contribution]);
        std::fs::write(&path, serde_json::to_vec_pretty(&manifest).unwrap()).unwrap();
        source::load(&dir).unwrap()
    }

    #[test]
    fn an_enumerated_field_without_values_is_a_warning() {
        let unlabelled = |source: &PluginSource| {
            warnings(source)
                .into_iter()
                .filter(|warning| warning.contains("enumerated value"))
                .collect::<Vec<_>>()
        };
        let bare = with_contribution(|c| {
            c["schema"]["fields"] = serde_json::json!([
                {"label": "Title", "path": "/title"},
                {"label": "Status", "path": "/order/status"}
            ]);
            c["preview"]["order"] = serde_json::json!({"status": "open"});
        });
        let found = unlabelled(&bare);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(
            found[0].contains("field Status (/order/status)"),
            "{found:?}"
        );

        let labelled = with_contribution(|c| {
            c["schema"]["fields"] = serde_json::json!([
                {"label": "Title", "path": "/title"},
                {"label": "Status", "path": "/order/status",
                 "values": {"open": {"label": "Open", "tone": "info"}}}
            ]);
            c["preview"]["order"] = serde_json::json!({"status": "open"});
        });
        assert!(unlabelled(&labelled).is_empty());
    }

    #[test]
    fn variants_that_the_preview_feeds_pass_and_the_last_one_stays_in_vocabulary_1() {
        let source = with_contribution(|_| {});
        assert!(errors(&source).is_empty(), "{:?}", errors(&source));
        let found = warnings(&source);
        assert!(
            !found.iter().any(|warning| warning.contains("vocabulary 1")),
            "{found:?}"
        );
    }

    #[test]
    fn a_variant_that_states_less_than_it_uses_is_refused_before_check_runs() {
        // `source::load` validates the manifest, and validation refuses the missing `requires`.
        let parent = tempfile::tempdir().unwrap();
        let dir = scaffold::plugin(parent.path(), "acme.poll").unwrap();
        let path = dir.join("manifest.json");
        let mut manifest: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        manifest["clientExtensions"]["contributions"] = serde_json::json!([{
            "id": "acme.poll.card",
            "kind": "message-content",
            "entityPath": "/noticeId",
            "requiredPermissions": ["acme.poll.publish"],
            "schemaVersion": 1,
            "schema": {"title": "Notice", "blocks": [{"kind": "text", "path": "/title"}]},
            "variants": [
                {"id": "stats", "schema": {"title": "Notice", "blocks": [{"kind": "stats", "items": [
                    {"label": "A", "valuePath": "/a"}, {"label": "B", "valuePath": "/b"}]}]}},
                {"id": "basic"}
            ]
        }]);
        std::fs::write(&path, serde_json::to_vec_pretty(&manifest).unwrap()).unwrap();
        assert!(source::load(&dir).is_err());
    }

    #[test]
    fn a_variant_reading_a_field_the_preview_lacks_is_an_error() {
        let source = with_contribution(|contribution| {
            contribution["variants"][1] = serde_json::json!({
                "id": "basic",
                "schema": {
                    "title": "Notice",
                    "fields": [{"label": "Owner", "path": "/missing"}]
                }
            });
        });
        let found = errors(&source);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].contains("variant basic"), "{found:?}");
        assert!(found[0].contains("/missing"), "{found:?}");
        assert!(report(&source).contains("error: contribution acme.poll.card"));
    }

    #[test]
    fn an_image_from_a_package_asset_is_an_error_until_clients_can_read_one() {
        let page = |source: serde_json::Value| -> UiContribution {
            serde_json::from_value(serde_json::json!({
                "kind": "page", "id": "acme.poll.page", "schemaVersion": 1, "requiredPermissions": [],
                "schema": {"title": "Board", "blocks": [{"kind": "section", "label": "Cover", "blocks": [
                    {"kind": "image", "source": source, "aspect": "16:9", "alt": "Cover"}]}]}
            }))
            .unwrap()
        };
        let found = asset_image_errors(&page(serde_json::json!({"asset": "assets/cover.png"})));
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].contains("assets/cover.png"), "{found:?}");
        assert!(asset_image_errors(&page(serde_json::json!({"filePath": "/cover"}))).is_empty());
    }

    #[test]
    fn a_block_the_preview_does_not_feed_is_an_error() {
        let source = with_contribution(|contribution| {
            for item in 0..2 {
                contribution["variants"][0]["schema"]["blocks"][0]["items"][item]["valuePath"] =
                    serde_json::json!("/nope");
            }
        });
        let found = errors(&source);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].contains("variant stats"), "{found:?}");
        assert!(found[0].contains("read nothing"), "{found:?}");
    }

    #[test]
    fn a_last_variant_beyond_vocabulary_1_is_a_warning() {
        let source = with_contribution(|contribution| {
            contribution["variants"] = serde_json::json!([{
                "id": "stats",
                "requires": {"blocks": ["stats"], "formats": ["count"]},
                "schema": {"title": "Notice", "blocks": [{"kind": "stats", "items": [
                    {"label": "Visits", "valuePath": "/visits", "format": {"kind": "count"}},
                    {"label": "Again", "valuePath": "/visits"}]}]}
            }]);
        });
        let found = warnings(&source);
        let hit = found
            .iter()
            .find(|warning| warning.contains("the last variant"))
            .unwrap_or_else(|| panic!("{found:?}"));
        assert!(
            hit.contains("blocks stats") && hit.contains("formats count"),
            "{hit}"
        );
        assert!(errors(&source).is_empty());
    }
}
