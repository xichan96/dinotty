use super::*;
use serde_json::json;

fn make_template(id: &str, name: &str, scope: TemplateScope, ws: Option<&str>) -> Template {
    let ts = crate::util::chrono_now();
    Template {
        id: id.into(),
        name: name.into(),
        scope,
        workspace_id: ws.map(str::to_string),
        created_at: ts.clone(),
        updated_at: ts,
        layout: json!({
            "type": "split",
            "direction": "horizontal",
            "children": [{
                "type": "leaf",
                "kind": "terminal",
                "paneId": "p1",
                "title": "T",
                "ratio": 1.0,
                "zoomed": false
            }],
            "ratios": [1.0]
        }),
    }
}

fn fresh_store() -> TemplateStore {
    let dir = tempfile::tempdir().unwrap().keep();
    TemplateStore::new_with_base(dir)
}

#[test]
fn save_load_roundtrip_global() {
    let store = fresh_store();
    let tpl = make_template("t1", "T1", TemplateScope::Global, None);
    store.save(&tpl).unwrap();
    let loaded = store.load(TemplateScope::Global, None, "t1").unwrap();
    assert_eq!(loaded.name, "T1");
}

#[test]
fn list_returns_saved_templates() {
    let store = fresh_store();
    store.save(&make_template("a", "A", TemplateScope::Global, None)).unwrap();
    store.save(&make_template("b", "B", TemplateScope::Global, None)).unwrap();
    let list = store.list(TemplateScope::Global, None).unwrap();
    assert_eq!(list.len(), 2);
}

#[test]
fn delete_removes_template_and_index_entry() {
    let store = fresh_store();
    store.save(&make_template("c", "C", TemplateScope::Global, None)).unwrap();
    store.delete(TemplateScope::Global, None, "c").unwrap();
    assert!(store.load(TemplateScope::Global, None, "c").is_err());
    // List should be empty.
    assert!(store.list(TemplateScope::Global, None).unwrap().is_empty());
}

#[test]
fn corrupt_index_is_rebuilt() {
    let store = fresh_store();
    store.save(&make_template("d", "D", TemplateScope::Global, None)).unwrap();
    // Corrupt the index file.
    let idx_path = store.index_path(TemplateScope::Global, None);
    std::fs::write(&idx_path, b"not json").unwrap();
    // list triggers rebuild via load_index.
    let list = store.list(TemplateScope::Global, None).unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].id, "d");
}

#[test]
fn workspace_scope_uses_workspace_subdir() {
    let store = fresh_store();
    store.save(&make_template("w1", "W1", TemplateScope::Workspace, Some("ws-1"))).unwrap();
    let loaded = store.load(TemplateScope::Workspace, Some("ws-1"), "w1").unwrap();
    assert_eq!(loaded.name, "W1");
    // Global scope should not see it.
    let global = store.list(TemplateScope::Global, None).unwrap();
    assert!(global.is_empty());
}

#[test]
fn save_upserts_existing_template() {
    let store = fresh_store();
    let mut tpl = make_template("e", "E", TemplateScope::Global, None);
    store.save(&tpl).unwrap();
    tpl.name = "E2".into();
    tpl.updated_at = crate::util::chrono_now();
    store.save(&tpl).unwrap();
    let list = store.list(TemplateScope::Global, None).unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].name, "E2");
}

#[test]
fn load_missing_returns_not_found() {
    let store = fresh_store();
    let err = store.load(TemplateScope::Global, None, "ghost").unwrap_err();
    assert!(matches!(err, StoreError::NotFound));
}

#[test]
fn delete_missing_returns_not_found() {
    let store = fresh_store();
    let err = store.delete(TemplateScope::Global, None, "ghost").unwrap_err();
    assert!(matches!(err, StoreError::NotFound));
}
