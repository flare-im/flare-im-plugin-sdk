//! What `flare-plugin check` says about the console pages (`admin`): the navigation rule the
//! console relies on, and each page resolved against its `preview` the way the console renders it.
use std::fmt::Write;

use flare_im_plugin_sdk_protocol::admin::{
    AdminLabel, AdminNavigationPlacement, AdminPage, AdminPageKind, PluginAdmin,
};

use crate::check::document_problems;

/// A navigation entry's tabs are one table seen through different filters: each is a list page
/// with the same ordered columns. Anything else belongs in its own menu entry (contracts §8).
fn tab_errors(admin: &PluginAdmin) -> Vec<String> {
    let columns = |id: &str| -> Option<Vec<&str>> {
        let page = admin
            .pages
            .iter()
            .find(|page| page.id == id && page.kind == AdminPageKind::List)?;
        let columns = &page.document.rows()?.columns;
        (!columns.is_empty()).then(|| columns.iter().map(|c| c.path.as_str()).collect())
    };
    let mut found = Vec::new();
    for entry in &admin.navigation {
        let tabs: Vec<&str> = entry
            .pages
            .iter()
            .filter(|page| page.placement == AdminNavigationPlacement::Tab)
            .map(|page| page.page.as_str())
            .collect();
        if tabs.len() < 2 {
            continue;
        }
        let first = columns(tabs[0]);
        if first.is_none() || tabs[1..].iter().any(|page| columns(page) != first) {
            found.push(format!(
                "admin navigation {} has tabs with different list columns or non-list pages ({}): \
                 give each table its own navigation entry",
                entry.id,
                tabs.join(", ")
            ));
        }
    }
    found
}

/// Why a page's `preview` does not feed what the page shows.
fn preview_errors(page: &AdminPage) -> Vec<String> {
    let Some(preview) = &page.preview else {
        return Vec::new();
    };
    let mut found: Vec<String> = document_problems(
        &page.document,
        &page.resolve(&preview.data, "", ""),
        &preview.data,
    )
    .into_iter()
    .map(|problem| format!("admin page {}: {problem}", page.id))
    .collect();
    if let (Some(detail), Some(data)) = (&page.detail, &preview.detail)
        && let Some(view) = page.resolve_detail(data, "", "")
    {
        found.extend(
            document_problems(&detail.document, &view, data)
                .into_iter()
                .map(|problem| format!("admin page {} detail: {problem}", page.id)),
        );
    }
    found
}

pub fn errors(admin: &PluginAdmin) -> Vec<String> {
    let mut found = tab_errors(admin);
    for page in &admin.pages {
        found.extend(preview_errors(page));
    }
    found
}

pub fn warnings(admin: &PluginAdmin) -> Vec<String> {
    let mut found = Vec::new();
    for page in &admin.pages {
        if page.preview.is_none() && page.kind != AdminPageKind::Dashboard {
            found.push(format!(
                "admin page {} has no preview: check cannot resolve it",
                page.id
            ));
        } else if page.detail.is_some() && page.preview.as_ref().is_some_and(|p| p.detail.is_none())
        {
            found.push(format!(
                "admin page {} has no preview of its detail",
                page.id
            ));
        }
    }
    found
}

fn label(label: &AdminLabel) -> &str {
    label
        .get("zh-CN")
        .or_else(|| label.values().next())
        .map_or("", String::as_str)
}

/// The value as the manifest spells it, such as `operations` or `drillDown`.
fn wire(value: &impl serde::Serialize) -> String {
    serde_json::to_value(value)
        .ok()
        .and_then(|value| value.as_str().map(str::to_owned))
        .unwrap_or_default()
}

/// The console menu as staff see it: each entry with its pages, in section and order.
pub fn navigation(admin: &PluginAdmin) -> String {
    let mut text = String::new();
    let mut entries: Vec<_> = admin.navigation.iter().collect();
    entries.sort_by_key(|entry| (wire(&entry.section), entry.order));
    let kind = |id: &str| {
        admin
            .pages
            .iter()
            .find(|page| page.id == id)
            .map_or("missing".to_owned(), |page| wire(&page.kind))
    };
    for entry in entries {
        let group = entry
            .group
            .as_ref()
            .map(|group| format!("{} / ", label(&group.label)))
            .unwrap_or_default();
        // Writing to a String cannot fail.
        let _ = writeln!(
            text,
            "admin: {} / {group}{} → {} ({})",
            wire(&entry.section),
            label(&entry.label),
            entry.page,
            kind(&entry.page)
        );
        for page in &entry.pages {
            let _ = writeln!(
                text,
                "  {} {} → {} ({})",
                wire(&page.placement),
                label(&page.label),
                page.page,
                kind(&page.page)
            );
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn list(id: &str, columns: serde_json::Value) -> serde_json::Value {
        json!({
            "id": id, "kind": "list", "permission": "read", "document": {
                "title": "Wallet features", "blocks": [{
                    "kind": "rows", "source": "plugin.wallet.admin.list",
                    "path": "/featureItems", "keyPath": "/policy", "columns": columns
                }]
            }
        })
    }

    fn columns() -> serde_json::Value {
        json!([{"path":"/policy", "label":"Feature"}, {"path":"/enabled", "label":"Status"},
            {"path":"/scope", "label":"Scope"}, {"path":"/revision", "label":"Revision"}])
    }

    fn admin(pages: serde_json::Value) -> PluginAdmin {
        serde_json::from_value(json!({
            "contractVersion": 1, "permissions": [], "operations": [], "pages": pages,
            "navigation": [{
                "id": "wallet_settings", "section": "operations", "label": {"en-US":"Wallet features"},
                "page": "tenant_policy", "pages": [
                    {"page": "tenant_policy", "label": {"zh-CN":"租户", "en-US":"Tenant"}},
                    {"page": "application_policy", "label": {"zh-CN":"应用"}, "placement": "tab"},
                    {"page": "detail", "label": {"en-US":"Details"}, "placement": "drillDown", "parentPage": "tenant_policy"},
                    {"page": "edit", "label": {"en-US":"Edit"}, "placement": "tool", "parentPage": "tenant_policy"}
                ]
            }]
        }))
        .unwrap()
    }

    #[test]
    fn tabs_of_one_entry_must_be_lists_with_the_same_ordered_columns() {
        let same = admin(json!([
            list("tenant_policy", columns()),
            list("application_policy", columns())
        ]));
        assert!(tab_errors(&same).is_empty());

        let reordered = json!([{"path":"/enabled", "label":"Status"}, {"path":"/policy", "label":"Feature"},
            {"path":"/scope", "label":"Scope"}, {"path":"/revision", "label":"Revision"}]);
        for other in [json!([{"path":"/other", "label":"Other table"}]), reordered] {
            let found = tab_errors(&admin(json!([
                list("tenant_policy", columns()),
                list("application_policy", other)
            ])));
            assert_eq!(found.len(), 1, "{found:?}");
            assert!(
                found[0].contains("wallet_settings has tabs with different list columns"),
                "{found:?}"
            );
        }
    }

    #[test]
    fn a_page_is_resolved_against_its_preview() {
        let mut page = list("tenant_policy", columns());
        page["preview"] = json!({"data": {"featureItems": [
            {"policy": "redpacket", "enabled": true, "scope": "tenant", "revision": 3}
        ]}});
        let fed: AdminPage = serde_json::from_value(page.clone()).unwrap();
        assert!(
            preview_errors(&fed).is_empty(),
            "{:?}",
            preview_errors(&fed)
        );

        page["preview"] = json!({"data": {"items": []}});
        let starved: AdminPage = serde_json::from_value(page).unwrap();
        let found = preview_errors(&starved);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(
            found[0].starts_with("admin page tenant_policy: 1 of 1 blocks read nothing"),
            "{found:?}"
        );
    }

    #[test]
    fn the_menu_lists_each_entry_with_its_pages() {
        let text = navigation(&admin(json!([list("tenant_policy", columns())])));
        assert!(
            text.starts_with("admin: operations / Wallet features → tenant_policy (list)\n"),
            "{text}"
        );
        assert!(
            text.contains("  drillDown Details → detail (missing)\n"),
            "{text}"
        );
    }
}
