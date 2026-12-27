use super::*;
use crate::html_preview::{HtmlPreview, PreviewAsset};
use crate::models::*;
use crate::rtf::PARSER_VERSION;
use base64::{engine::general_purpose::STANDARD, Engine};
use rusqlite::params;
use sha2::{Digest, Sha256};

#[path = "recovery_tests.rs"]
mod recovery;
#[path = "scale_tests.rs"]
mod scale;

pub struct TestDir(crate::files::Scratch, PathBuf);

impl TestDir {
    pub fn new() -> Self {
        let scratch = crate::files::Scratch::new(&std::env::temp_dir()).unwrap();
        let path = scratch.file("fixture");
        fs::create_dir(&path).unwrap();
        Self(scratch, path)
    }

    pub fn path(&self) -> &Path {
        &self.1
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.1);
        let _ = &self.0;
    }
}

fn create(db: &Database, parent_id: Option<i64>, title: &str) -> NodeSummary {
    db.create_node(CreateNodeInput {
        layout_columns: None,
        parent_id, title: title.into(), condition_note: None, tags: None, kind: None,
    
        platform_id: None,
    }).unwrap()
}

fn create_parallel(db: &Database, parent_id: i64, title: &str) -> NodeSummary {
    db.create_node(CreateNodeInput {
        layout_columns: None,
        parent_id: Some(parent_id),
        title: title.into(),
        condition_note: None,
        tags: None,
        kind: Some(NodeKind::Parallel),
    
        platform_id: None,
    }).unwrap()
}

fn create_tagged(db: &Database, parent_id: Option<i64>, title: &str, tags: &[&str]) -> NodeSummary {
    db.create_node(CreateNodeInput {
        layout_columns: None,
        parent_id,
        title: title.into(),
        condition_note: None,
        tags: Some(tags.iter().map(|tag| (*tag).to_owned()).collect()),
        kind: None,
    
        platform_id: None,
    }).unwrap()
}

#[test]
fn node_layout_columns_migration_defaults_legacy_nodes_and_is_idempotent() {
    let conn = Connection::open_in_memory().unwrap();
    conn.execute_batch(
        "CREATE TABLE nodes (id INTEGER PRIMARY KEY);
         INSERT INTO nodes (id) VALUES (1);",
    ).unwrap();
    let columns = || conn.query_row("SELECT layout_columns FROM nodes WHERE id = 1", [], |row| {
        row.get::<_, i64>(0)
    }).unwrap();
    nodes::migrate_nodes(&conn).unwrap();
    assert_eq!(columns(), 1);
    assert!(conn.execute("UPDATE nodes SET layout_columns = 0 WHERE id = 1", []).is_err());
    conn.execute("UPDATE nodes SET layout_columns = 2 WHERE id = 1", []).unwrap();
    nodes::migrate_nodes(&conn).unwrap();
    assert_eq!(columns(), 2);
}

#[test]
fn node_layout_columns_validate_and_survive_updates_and_subtree_duplication() {
    let dir = TestDir::new();
    let db = Database::open(&dir.path().join("columns.db")).unwrap();
    let root = create(&db, None, "Root");
    assert_eq!(root.layout_columns, 1);
    let create_child = |layout_columns| db.create_node(CreateNodeInput {
        parent_id: Some(root.id), title: "Child".into(), kind: None, condition_note: None,
        tags: None, layout_columns: Some(layout_columns),
    
        platform_id: None,
    });
    let update_root = |layout_columns| db.update_node(UpdateNodeInput {
        id: root.id, title: None, kind: None, condition_note: Some("Updated".into()),
        tags: None, layout_columns,
    
        platform_id: None,
    });
    for invalid in [0, 3] {
        for error in [
            create_child(invalid).unwrap_err(),
            update_root(Some(invalid)).unwrap_err(),
        ] {
            assert_eq!(error.code, "INVALID_INPUT");
            assert_eq!(error.message, "章节分栏仅支持单栏(1)或两栏(2)");
        }
    }
    assert_eq!(db.node_layout_columns(root.id).unwrap(), 1);
    assert_eq!(update_root(Some(2)).unwrap().layout_columns, 2);
    assert_eq!(update_root(None).unwrap().layout_columns, 2);
    assert_eq!(create_child(2).unwrap().layout_columns, 2);
    let duplicate = db.duplicate_node(root.id, true).unwrap();
    let cloned_root = duplicate.iter().find(|node| node.parent_id.is_none() && node.id != root.id).unwrap();
    let cloned_child = duplicate.iter().find(|node| node.parent_id == Some(cloned_root.id)).unwrap();
    assert_eq!((cloned_root.layout_columns, cloned_child.layout_columns), (2, 2));
}

fn chapter_by_id(chapters: &[NodeSummary], id: i64) -> &NodeSummary {
    chapters.iter().find(|chapter| chapter.id == id).unwrap()
}

fn variable(db: &Database) -> VariableDefDto {
    db.upsert_variable(UpsertVariableInput {
        id: None, key: "model".into(), label: "机型".into(), default_value: "default".into(),
        category: "通用".into(), description: String::new(),
    }).unwrap()
}

fn batch_item(title: &str, depth: i64) -> BatchCreateNodeItemInput {
    BatchCreateNodeItemInput {
        title: title.into(), depth, kind: None, tags: None, condition_note: None,
    }
}

#[test]
fn batch_create_appends_nested_chapters_at_root_and_under_existing_parent() {
    let dir = TestDir::new();
    let db = Database::open(&dir.path().join("tmanual.db")).unwrap();
    let existing = create(&db, None, "Existing");
    let existing_child = create(&db, Some(existing.id), "Existing child");
    db.connection().unwrap().execute(
        "UPDATE nodes SET sort_order = 10 WHERE id IN (?1, ?2)",
        params![existing.id, existing_child.id],
    ).unwrap();

    for (parent_id, existing_id) in [(None, existing.id), (Some(existing.id), existing_child.id)] {
        let mut child = batch_item("  Child  ", 1);
        child.tags = Some(vec![" service ".into(), "service".into(), " ".into()]);
        child.condition_note = Some("When installed".into());
        let result = db.batch_create_nodes(BatchCreateNodesInput {
            parent_id,
            items: vec![batch_item("Chapter", 0), child, batch_item("Detail", 2), batch_item("Next", 0)],
        
        platform_id: None,
    }).unwrap();
        assert_eq!(result.created_count, 4);
        assert!(result.warnings.is_empty());
        let nodes = db.list_nodes().unwrap();
        let rows: Vec<_> = result.created_node_ids.iter().map(|&id| chapter_by_id(&nodes, id)).collect();
        assert_eq!(rows.iter().map(|row| row.title.as_str()).collect::<Vec<_>>(), ["Chapter", "Child", "Detail", "Next"]);
        assert_eq!(rows.iter().map(|row| row.parent_id).collect::<Vec<_>>(), [
            parent_id, Some(rows[0].id), Some(rows[1].id), parent_id,
        ]);
        assert_eq!(rows.iter().map(|row| row.sort_order).collect::<Vec<_>>(), [1, 0, 0, 2]);
        assert_eq!(chapter_by_id(&nodes, existing_id).sort_order, 0);
        assert_eq!(rows[1].condition_note, "When installed");
        assert_eq!(rows[1].tags, ["service"]);
    }
}

#[test]
fn batch_create_keeps_items_with_skipped_depths_as_siblings() {
    let dir = TestDir::new();
    let db = Database::open(&dir.path().join("tmanual.db")).unwrap();
    let result = db.batch_create_nodes(BatchCreateNodesInput {
        parent_id: None,
        items: vec![batch_item("Chapter", 0), batch_item("First", 2), batch_item("Second", 2)],
    
        platform_id: None,
    }).unwrap();
    let nodes = db.list_nodes().unwrap();
    for (sort_order, &id) in result.created_node_ids[1..].iter().enumerate() {
        let node = chapter_by_id(&nodes, id);
        assert_eq!(node.parent_id, Some(result.created_node_ids[0]));
        assert_eq!(node.sort_order, sort_order as i64);
    }
}

#[test]
fn batch_create_converts_parallel_roots_and_keeps_parallel_children() {
    let dir = TestDir::new();
    let db = Database::open(&dir.path().join("tmanual.db")).unwrap();
    let mut root = batch_item("  并列章节  ", -1);
    root.kind = Some(NodeKind::Parallel);
    let mut child = batch_item("并列子章节", 1);
    child.kind = Some(NodeKind::Parallel);
    let result = db.batch_create_nodes(BatchCreateNodesInput {
        parent_id: None,
        items: vec![root, child],
    
        platform_id: None,
    }).unwrap();
    assert_eq!(result.warnings, ["「并列章节」位于根目录，已改为普通章节"]);
    let nodes = db.list_nodes().unwrap();
    assert_eq!(chapter_by_id(&nodes, result.created_node_ids[0]).kind, NodeKind::Normal);
    assert_eq!(chapter_by_id(&nodes, result.created_node_ids[1]).kind, NodeKind::Parallel);
}

#[test]
fn batch_create_rolls_back_on_blank_title_and_validates_nonempty_batch_parent() {
    let dir = TestDir::new();
    let db = Database::open(&dir.path().join("tmanual.db")).unwrap();
    let invalid = db.batch_create_nodes(BatchCreateNodesInput {
        parent_id: None,
        items: vec![batch_item("Valid first item", 0), batch_item(" \t ", 1)],
    
        platform_id: None,
    }).unwrap_err();
    assert_eq!(invalid.code, "INVALID_INPUT");
    assert!(db.list_nodes().unwrap().is_empty());

    let empty = db.batch_create_nodes(BatchCreateNodesInput { parent_id: Some(100), items: vec![],
        platform_id: None,
    }).unwrap();
    assert_eq!(empty.created_count, 0);
    assert!(empty.created_node_ids.is_empty() && empty.warnings.is_empty());
    assert!(db.batch_create_nodes(BatchCreateNodesInput {
        parent_id: Some(100), items: vec![batch_item("Missing parent", 0)],
    
        platform_id: None,
    }).is_err());
    assert!(db.list_nodes().unwrap().is_empty());
}

#[test]
fn chapter_crud_reorders_and_rejects_cycles() {
    let dir = TestDir::new();
    let db = Database::open(&dir.path().join("tmanual.db")).unwrap();
    let root = create(&db, None, "Root");
    let other = create(&db, None, "Other");
    let child = create(&db, Some(root.id), "Child");
    let grandchild = create(&db, Some(child.id), "Grandchild");
    let error = db.move_node(MoveNodeInput {
        id: root.id, new_parent_id: Some(grandchild.id), new_sort_order: 0,
    
        new_platform_id: None,
    }).unwrap_err();
    assert_eq!(error.code, "NODE_CYCLE");
    let updated = db.update_node(UpdateNodeInput {
        layout_columns: None,
        id: child.id, title: Some("Updated".into()), condition_note: Some("condition".into()),
        tags: Some(vec!["tag".into()]), kind: None,
    
        platform_id: None,
    }).unwrap();
    assert_eq!(updated.tags, ["tag"]);
    let reordered = db.move_node(MoveNodeInput { id: other.id, new_parent_id: None, new_sort_order: 0,
        new_platform_id: None,
    }).unwrap();
    assert_eq!(reordered[0].id, other.id);
    let duplicates = db.duplicate_node(root.id, true).unwrap();
    let clone = duplicates.iter().find(|n| n.title == root.title && n.id != root.id).unwrap();
    let cloned_child = duplicates.iter().find(|n| n.parent_id == Some(clone.id)).unwrap();
    assert_eq!(cloned_child.title, "Updated");
    assert!(duplicates.iter().any(|n| n.parent_id == Some(cloned_child.id) && n.title == grandchild.title));
    db.delete_node(root.id).unwrap();
    assert_eq!(db.list_nodes().unwrap().len(), 4);
}

#[test]
fn chapter_kind_can_change_on_children_and_rejects_parallel_roots() {
    let dir = TestDir::new();
    let db = Database::open(&dir.path().join("tmanual.db")).unwrap();
    let root = create(&db, None, "Root");
    let child = create(&db, Some(root.id), "Child");
    let parallel = create_parallel(&db, root.id, "Alternative");
    assert_eq!(root.kind, NodeKind::Normal);
    assert_eq!(child.kind, NodeKind::Normal);
    assert_eq!(parallel.kind, NodeKind::Parallel);

    let rejected_create = db.create_node(CreateNodeInput {
        layout_columns: None,
        parent_id: None,
        title: "Invalid root".into(),
        condition_note: None,
        tags: None,
        kind: Some(NodeKind::Parallel),
    
        platform_id: None,
    }).unwrap_err();
    let update_kind = |id, kind| db.update_node(UpdateNodeInput {
        layout_columns: None,
        id, title: None, condition_note: None, tags: None, kind,
    
        platform_id: None,
    });
    let rejected_update = update_kind(root.id, Some(NodeKind::Parallel)).unwrap_err();
    for error in [rejected_create, rejected_update] {
        assert_eq!(error.code, "INVALID_INPUT");
        assert_eq!(error.message, "Root chapters cannot be parallel child chapters");
    }

    for (kind, expected) in [
        (Some(NodeKind::Parallel), NodeKind::Parallel),
        (None, NodeKind::Parallel),
        (Some(NodeKind::Normal), NodeKind::Normal),
    ] {
        assert_eq!(update_kind(child.id, kind).unwrap().kind, expected);
    }
    let chapters = db.list_nodes().unwrap();
    assert_eq!(chapters.len(), 3);
    assert_eq!(chapter_by_id(&chapters, root.id).kind, NodeKind::Normal);
    assert_eq!(chapter_by_id(&chapters, child.id).kind, NodeKind::Normal);
    assert_eq!(chapter_by_id(&chapters, parallel.id).kind, NodeKind::Parallel);
}

#[test]
fn duplicate_chapter_preserves_kinds_in_nested_subtree() {
    let dir = TestDir::new();
    let db = Database::open(&dir.path().join("tmanual.db")).unwrap();
    let root = create(&db, None, "Root");
    let parallel = create_parallel(&db, root.id, "Alternative");
    let normal = create(&db, Some(parallel.id), "Regular child");
    let nested_parallel = create_parallel(&db, normal.id, "Nested alternative");

    let chapters = db.duplicate_node(root.id, true).unwrap();
    let mut parent_id = None;
    for original in [root, parallel, normal, nested_parallel] {
        let cloned = chapters.iter().find(|chapter| {
            chapter.id != original.id && chapter.parent_id == parent_id && chapter.title == original.title
        }).unwrap();
        assert_eq!(cloned.kind, original.kind);
        parent_id = Some(cloned.id);
    }
}

#[test]
fn moving_parallel_chapter_preserves_kind_under_parent_and_resets_at_root() {
    let dir = TestDir::new();
    let db = Database::open(&dir.path().join("tmanual.db")).unwrap();
    let root = create(&db, None, "Root");
    let other = create(&db, None, "Other");
    let parallel = create_parallel(&db, root.id, "Alternative");

    for (new_parent_id, expected) in [(Some(other.id), NodeKind::Parallel), (None, NodeKind::Normal)] {
        let chapters = db.move_node(MoveNodeInput {
            id: parallel.id, new_parent_id, new_sort_order: 0,
        
        new_platform_id: None,
    }).unwrap();
        let moved = chapter_by_id(&chapters, parallel.id);
        assert_eq!(moved.parent_id, new_parent_id);
        assert_eq!(moved.kind, expected);
    }
}

#[test]
fn create_and_update_normalize_root_and_child_tags() {
    let dir = TestDir::new();
    let db = Database::open(&dir.path().join("tmanual.db")).unwrap();
    let root = create_tagged(&db, None, "Root", &[" second ", "", "first", "second", "\t"]);
    let child = create_tagged(&db, Some(root.id), "Child", &[" beta\t", " ", "alpha", " beta"]);
    assert_eq!(root.tags, ["second", "first"]);
    assert_eq!(child.tags, ["beta", "alpha"]);

    for (id, tags, expected) in [
        (root.id, [" zeta ", "\n", "eta", "zeta\t"], ["zeta", "eta"]),
        (child.id, [" delta ", "  ", "gamma", "delta\n"], ["delta", "gamma"]),
    ] {
        let updated = db.update_node(UpdateNodeInput {
            layout_columns: None,
            id,
            title: None,
            condition_note: None,
            tags: Some(tags.map(str::to_owned).to_vec()),
            kind: None,
        
        platform_id: None,
    }).unwrap();
        assert_eq!(updated.tags, expected);
    }

    db.update_node(UpdateNodeInput {
        layout_columns: None,
        id: root.id,
        title: Some("Updated root".into()),
        condition_note: None,
        tags: None,
        kind: None,
    
        platform_id: None,
    }).unwrap();
    let chapters = db.list_nodes().unwrap();
    assert_eq!(chapter_by_id(&chapters, root.id).tags, ["zeta", "eta"]);
    assert_eq!(chapter_by_id(&chapters, child.id).tags, ["delta", "gamma"]);
}

#[test]
fn duplicate_chapter_preserves_root_and_child_tags() {
    let dir = TestDir::new();
    let db = Database::open(&dir.path().join("tmanual.db")).unwrap();
    let root = create_tagged(&db, None, "Root", &["root", "shared"]);
    let child = create_tagged(&db, Some(root.id), "Child", &["shared", "child"]);

    let chapters = db.duplicate_node(root.id, true).unwrap();
    let root_copy = chapters.iter().find(|chapter| chapter.parent_id.is_none() && chapter.id != root.id).unwrap();
    let child_copy = chapters.iter().find(|chapter| chapter.parent_id == Some(root_copy.id)).unwrap();
    assert_ne!(child_copy.id, child.id);
    assert_eq!(root_copy.tags, root.tags);
    assert_eq!(child_copy.tags, child.tags);
}

#[test]
fn rename_tag_updates_root_and_child_and_merges_existing_tag() {
    let dir = TestDir::new();
    let db = Database::open(&dir.path().join("tmanual.db")).unwrap();
    let root = create_tagged(&db, None, "Root", &["old", "keep", "new"]);
    let child = create_tagged(&db, Some(root.id), "Child", &["child", "old"]);
    let unrelated = create_tagged(&db, None, "Other", &["oldest", "new"]);
    let timestamp = "2000-01-01T00:00:00.000Z";
    db.connection().unwrap().execute("UPDATE nodes SET updated_at = ?1", [timestamp]).unwrap();

    let same = db.rename_node_tag(" old ", "old").unwrap();
    assert_eq!(chapter_by_id(&same, root.id).tags, root.tags);
    assert!(same.iter().all(|chapter| chapter.updated_at == timestamp));

    let chapters = db.rename_node_tag(" old ", "\tnew ").unwrap();
    let renamed_root = chapter_by_id(&chapters, root.id);
    let renamed_child = chapter_by_id(&chapters, child.id);
    let untouched = chapter_by_id(&chapters, unrelated.id);
    assert_eq!(renamed_root.tags, ["new", "keep"]);
    assert_eq!(renamed_child.tags, ["child", "new"]);
    assert_eq!(untouched.tags, unrelated.tags);
    assert_ne!(renamed_root.updated_at, timestamp);
    assert_ne!(renamed_child.updated_at, timestamp);
    assert_eq!(untouched.updated_at, timestamp);
    assert_eq!(db.list_nodes().unwrap()[0].tags, ["new", "keep"]);

    assert_eq!(db.rename_node_tag(" \t", "new").unwrap_err().code, "INVALID_INPUT");
    assert_eq!(db.rename_node_tag("new", "").unwrap_err().code, "INVALID_INPUT");
}

#[test]
fn delete_tag_updates_root_and_child_and_preserves_other_tags() {
    let dir = TestDir::new();
    let db = Database::open(&dir.path().join("tmanual.db")).unwrap();
    let root = create_tagged(&db, None, "Root", &["first", "remove", "last"]);
    let child = create_tagged(&db, Some(root.id), "Child", &["remove"]);
    let unrelated = create_tagged(&db, None, "Other", &["removed"]);
    let timestamp = "2000-01-01T00:00:00.000Z";
    db.connection().unwrap().execute("UPDATE nodes SET updated_at = ?1", [timestamp]).unwrap();

    let chapters = db.delete_node_tag(" remove\t").unwrap();
    let updated_root = chapter_by_id(&chapters, root.id);
    let updated_child = chapter_by_id(&chapters, child.id);
    let untouched = chapter_by_id(&chapters, unrelated.id);
    assert_eq!(updated_root.tags, ["first", "last"]);
    assert!(updated_child.tags.is_empty());
    assert_eq!(untouched.tags, unrelated.tags);
    assert_ne!(updated_root.updated_at, timestamp);
    assert_ne!(updated_child.updated_at, timestamp);
    assert_eq!(untouched.updated_at, timestamp);
    assert!(chapter_by_id(&db.list_nodes().unwrap(), child.id).tags.is_empty());
    assert_eq!(db.delete_node_tag(" \t").unwrap_err().code, "INVALID_INPUT");
}

#[test]
fn global_tag_edits_handle_legacy_whitespace_without_rewriting_unrelated_tags() {
    let dir = TestDir::new();
    let db = Database::open(&dir.path().join("tmanual.db")).unwrap();
    let root = create(&db, None, "Root");
    let child = create(&db, Some(root.id), "Child");
    let conn = db.connection().unwrap();
    conn.execute("UPDATE nodes SET tags_json = ?1 WHERE id = ?2",
        params![r#"[" old ","keep","new",""]"#, root.id]).unwrap();
    conn.execute("UPDATE nodes SET tags_json = ?1 WHERE id = ?2",
        params![r#"[" remove ","other "," remove"]"#, child.id]).unwrap();

    let chapters = db.rename_node_tag("old", "new").unwrap();
    assert_eq!(chapter_by_id(&chapters, root.id).tags, ["new", "keep"]);
    assert_eq!(chapter_by_id(&chapters, child.id).tags, [" remove ", "other ", " remove"]);

    let chapters = db.delete_node_tag("remove").unwrap();
    assert_eq!(chapter_by_id(&chapters, root.id).tags, ["new", "keep"]);
    assert_eq!(chapter_by_id(&chapters, child.id).tags, ["other "]);
}

#[test]
fn recapture_flags_exact_binding_until_explicit_rebind_and_preset_precedence() {
    let dir = TestDir::new();
    let db = Database::open(&dir.path().join("tmanual.db")).unwrap();
    let node = create(&db, None, "Section");
    let variable = variable(&db);
    let capture = |raw: &[u8]| db.save_fragment(node.id, raw, None, vec![], vec![]).unwrap();
    let first = capture(br"{\rtf1 A100}");
    let binding = db.create_binding(CreateBindingInput {
        expected_content_hash: None, new_variable: None,
        fragment_id: first.fragment.id, variable_id: Some(variable.id), mode: BindingMode::ExactOccurrence,
        source_text: "A100".into(), scope: BindingScope::BodyOnly, segment_id: Some(0),
        char_start: Some(0), char_end: Some(4),
    }).unwrap().binding;
    let same = capture(br"{\rtf1 A100}");
    assert_eq!(same.stale_bindings_count, 0);
    let changed = capture(br"{\rtf1 A100 updated}");
    assert_eq!(changed.fragment.id, first.fragment.id);
    assert_eq!(changed.stale_bindings_count, 1);
    assert_eq!(db.list_nodes().unwrap()[0].stale_binding_count, 1);
    assert!(db.locate_variable_matches(node.id, None, Some(binding.id)).unwrap()[0].stale);
    assert_eq!(db.render_fragment(node.id, None, None, true).unwrap().into_copy(false).unwrap_err().code,
        "UNRESOLVED_BINDINGS");
    let rebound = db.rebind_stale_binding(binding.id, 0, 0, 4, None).unwrap();
    assert!(!rebound.stale);
    assert_eq!(rebound.locator.unwrap().parser_version, PARSER_VERSION);
    let preset = db.create_preset("model A".into(), None, None).unwrap();
    let key = variable.id.to_string();
    let preset = db.set_preset_values(preset.id, VariableValues::from([(key.clone(), "preset".into())])).unwrap();
    let clone = db.create_preset("model B".into(), None, Some(preset.id)).unwrap();
    assert_eq!(clone.values, preset.values);
    assert_eq!(db.render_fragment(node.id, Some(preset.id), None, false).unwrap()
        .preview.segment_previews[0].rendered_text, "preset updated");
    let overrides = VariableValues::from([(key, "override".into())]);
    assert_eq!(db.render_fragment(node.id, Some(preset.id), Some(overrides), false).unwrap()
        .preview.segment_previews[0].rendered_text, "override updated");
    db.delete_variable(variable.id).unwrap();
    assert!(db.get_fragment(node.id).unwrap().unwrap().bindings.is_empty());
    assert!(db.list_presets().unwrap().iter().all(|preset| preset.values.is_empty()));
}

fn assembly_variable(db: &Database, key: &str, label: &str, category: &str) -> VariableDefDto {
    db.upsert_variable(UpsertVariableInput {
        id: None, key: key.into(), label: label.into(), category: category.into(),
        default_value: "default".into(), description: String::new(),
    }).unwrap()
}

fn assembly_global_binding(
    db: &Database, fragment_id: i64, variable_id: i64, source: &str, scope: BindingScope,
) {
    db.create_binding(CreateBindingInput {
        expected_content_hash: None, new_variable: None,
        fragment_id, variable_id: Some(variable_id), mode: BindingMode::GlobalText, source_text: source.into(),
        scope, segment_id: None, char_start: None, char_end: None,
    }).unwrap();
}

#[test]
fn manual_assembly_preview_aggregates_ordered_chapters_and_reports_binding_issues() {
    let dir = TestDir::new();
    let db = Database::open(&dir.path().join("tmanual.db")).unwrap();
    let container = create(&db, None, "Container");
    let normal = create_tagged(&db, Some(container.id), "Standard", &["standard"]);
    let parallel = db.create_node(CreateNodeInput {
        layout_columns: None,
        parent_id: Some(container.id), title: "Alternative".into(),
        condition_note: Some("Uses alternative equipment".into()), tags: None,
        kind: Some(NodeKind::Parallel),
    
        platform_id: None,
    }).unwrap();
    let shared = assembly_variable(&db, "shared", "Model", "B");
    let preset_only = assembly_variable(&db, "preset_only", "Name", "A");
    let stale_only = assembly_variable(&db, "stale_only", "Model", "B");
    let conflict = assembly_variable(&db, "conflict", "Code", "B");
    let normal_fragment = db.save_fragment(normal.id, br"{\rtf1 MODEL MODEL NAME}", Some(HtmlPreview {
        html: "<p>MODEL MODEL NAME</p>".into(), assets: vec![],
    }), vec![], vec![]).unwrap().fragment;
    let parallel_fragment = db.save_fragment(parallel.id, br"{\rtf1 EXACT MODEL}", None, vec![], vec![])
        .unwrap().fragment;
    for fragment_id in [normal_fragment.id, parallel_fragment.id] {
        assembly_global_binding(&db, fragment_id, shared.id, "MODEL", BindingScope::BodyOnly);
    }
    assembly_global_binding(&db, normal_fragment.id, preset_only.id, "NAME", BindingScope::BodyOnly);
    let preset = db.create_preset("assembly".into(), None, None).unwrap();
    db.set_preset_values(preset.id, VariableValues::from([
        (shared.id.to_string(), "preset model".into()),
        (preset_only.id.to_string(), "preset name".into()),
    ])).unwrap();
    let ids = [parallel.id, container.id, normal.id, i64::MAX, parallel.id, normal.id];
    let preview = || db.preview_manual_assembly(&ids, Some(preset.id), Some(VariableValues::from([
        (shared.id.to_string(), "override".into()),
    ]))).unwrap();
    let result = preview();
    assert!(result.ok);
    assert_eq!(result.total_chapters, 2);
    assert_eq!(result.total_replaced_count, 4);
    assert_eq!(result.total_shape_replaced_count, 0);
    let [first, second] = result.chapters.as_slice() else { panic!("expected two chapters") };
    assert_eq!((first.node_id, first.kind), (parallel.id, NodeKind::Parallel));
    assert_eq!(first.title, "Alternative");
    assert_eq!(first.condition_note, "Uses alternative equipment");
    assert!(!first.has_preview_html);
    assert_eq!((second.node_id, second.kind), (normal.id, NodeKind::Normal));
    assert_eq!(second.tags, ["standard"]);
    assert!(second.has_preview_html);
    assert_eq!(second.segment_previews[0].rendered_text, "override override preset name");
    let [name, model] = result.variables.as_slice() else { panic!("expected two variables") };
    assert_eq!((name.variable_id, name.effective_value.as_str()), (preset_only.id, "preset name"));
    assert_eq!((model.variable_id, model.key.as_str(), model.default_value.as_str()), (shared.id, "shared", "default"));
    assert_eq!(model.effective_value, "override");
    assert_eq!(model.node_ids, [parallel.id, normal.id]);
    assert_eq!((model.chapter_count, model.occurrence_count, model.unresolved_count), (2, 3, 0));

    for _ in 0..2 {
        db.create_binding(CreateBindingInput {
            expected_content_hash: None, new_variable: None,
            fragment_id: parallel_fragment.id, variable_id: Some(stale_only.id), mode: BindingMode::ExactOccurrence,
            source_text: "EXACT".into(), scope: BindingScope::BodyOnly, segment_id: Some(0),
            char_start: Some(0), char_end: Some(5),
        }).unwrap();
    }
    db.save_fragment(parallel.id, br"{\rtf1 EXACT MODEL updated}", None, vec![], vec![]).unwrap();
    assembly_global_binding(&db, normal_fragment.id, conflict.id, "MODEL MODEL", BindingScope::BodyOnly);
    let result = preview();
    assert!(!result.ok);
    assert_eq!((result.conflict_chapter_count, result.unresolved_chapter_count), (1, 1));
    assert_eq!(result.total_replaced_count, 1);
    assert!(!result.chapters[0].ok);
    assert!(result.chapters[0].conflicts.is_empty());
    assert_eq!(result.chapters[0].unresolved_bindings.len(), 2);
    assert!(!result.chapters[1].ok);
    assert!(result.chapters[1].unresolved_bindings.is_empty());
    assert_eq!(result.chapters[1].conflicts.len(), 2);
    assert_eq!(result.variables.iter().map(|variable| variable.variable_id).collect::<Vec<_>>(),
        [preset_only.id, conflict.id, shared.id, stale_only.id]);
    let stale = &result.variables[3];
    assert_eq!(stale.node_ids, [parallel.id]);
    assert_eq!((stale.chapter_count, stale.occurrence_count, stale.unresolved_count), (1, 0, 2));
    assert_eq!(stale.effective_value, "default");
}

#[test]
fn manual_assembly_render_checks_binding_errors_and_prepares_ordered_rtf_chunks() {
    let dir = TestDir::new();
    let db = Database::open(&dir.path().join("tmanual.db")).unwrap();
    let container = create(&db, None, "Container");
    let body = create(&db, Some(container.id), "Body");
    let shape = create_parallel(&db, container.id, "Shape");
    let variable = variable(&db);
    let rotated = concat!(
        r"{\rtf1{\shpgrp {\shp {\*\shpinst \shplid1050 ",
        r"{\sp {\sn shapeType}{\sv 202}}{\sp {\sn Rotation}{\sv -5898240}}",
        r"{\sp {\sn anchorText}{\sv 0}}{\sp {\sn txflTextFlow}{\sv 0}}{\sp {\sn fFilled}{\sv 0}}{\sp {\sn fLine}{\sv 0}}",
        r"{\shptxt \pard \plain \ql {\fs28 F}{\par }}}{\shprslt {\pict }}}}}",
    );
    let shape_fragment = db.save_fragment(shape.id, rotated.as_bytes(), None, vec![], vec![]).unwrap().fragment;
    let body_fragment = db.save_fragment(body.id, br"{\rtf1 A100 unchanged}", None, vec![], vec![])
        .unwrap().fragment;
    assembly_global_binding(&db, shape_fragment.id, variable.id, "F", BindingScope::ShapeOnly);
    assembly_global_binding(&db, body_fragment.id, variable.id, "A100", BindingScope::BodyOnly);
    db.create_binding(CreateBindingInput {
        expected_content_hash: None, new_variable: None,
        fragment_id: body_fragment.id, variable_id: Some(variable.id), mode: BindingMode::ExactOccurrence,
        source_text: "unchanged".into(), scope: BindingScope::BodyOnly, segment_id: Some(0),
        char_start: Some(5), char_end: Some(14),
    }).unwrap();
    db.save_fragment(body.id, br"{\rtf1 A100 unchanged text}", None, vec![], vec![]).unwrap();
    let ids = [shape.id, container.id, body.id, shape.id];
    assert_eq!(db.manual_assembly_chapter_count(&ids).unwrap(), 2);
    let render = |allow| db.render_manual_assembly(&ids, None, Some(VariableValues::from([
        (variable.id.to_string(), "replacement".into()),
    ])), allow);
    let error = render(false).unwrap_err();
    assert_eq!(error.code, "UNRESOLVED_BINDINGS");
    assert!(error.message.contains("章节「Body」"));
    let result = render(true).unwrap();
    assert_eq!((result.chapter_count, result.total_replaced_count, result.total_shape_replaced_count), (2, 2, 1));
    assert!(result.warnings.iter().any(|warning| warning.starts_with("「Body」")));
    let [shape, body] = result.chapters.as_slice() else { panic!("expected two RTF chapters") };
    let prepared = std::str::from_utf8(&shape.rtf).unwrap();
    assert!(prepared.contains(r"txflTextFlow}{\sv 2"));
    assert!(prepared.contains("replacement"));
    assert_eq!(crate::rtf::parse(&body.rtf).plain_text(), "replacement unchanged text");

    let conflict = assembly_variable(&db, "conflict", "Conflict", "A");
    assembly_global_binding(&db, body_fragment.id, conflict.id, "100", BindingScope::BodyOnly);
    for allow in [false, true] {
        let error = render(allow).unwrap_err();
        assert_eq!(error.code, "BINDING_CONFLICT");
        assert!(error.message.contains("章节「Body」"));
    }
    let error = db.render_manual_assembly(&[container.id, i64::MAX], None, None, true).unwrap_err();
    assert_eq!(error.code, "INVALID_INPUT");
    assert_eq!(error.message, "请至少选择一个已录入内容的章节进行组装");
}

#[test]
fn opening_and_restoring_refreshes_recoverable_fragment_metadata() {
    let dir = TestDir::new();
    let path = dir.path().join("tmanual.db");
    let backup = dir.path().join("legacy.zip");
    let db = Database::open(&path).unwrap();
    let node = create(&db, None, "Legacy fragment");
    let malformed = create(&db, None, "Malformed fragment");
    let raw = br"{\rtf1 A\'00100}";
    let capture = db.save_fragment(node.id, raw, None, vec![], vec![]).unwrap();
    let fragment = capture.fragment;
    let variable = variable(&db);
    let binding = db.create_binding(global_input(fragment.id, variable.id, "A100")).unwrap();
    assert_eq!(binding.match_count, 1);
    let malformed_raw = br"{\rtf1 missing root close";
    db.save_fragment(malformed.id, malformed_raw, None, vec![], vec![]).unwrap();
    db.connection().unwrap().execute(
        "UPDATE fragments SET rtf_meta_json = ?1, plain_text = 'old text', parser_version = 0",
        [r#"{"editable":false}"#],
    ).unwrap();
    db.connection().unwrap().execute("DELETE FROM fragment_global_matches", []).unwrap();
    db.export_backup_zip(&backup).unwrap();
    drop(db);

    let check_metadata = |db: &Database| {
        let conn = db.connection().unwrap();
        let (meta, plain_text, version, hash, updated_at): (RtfMeta, String, i64, String, String) =
            conn.query_row(
                "SELECT rtf_meta_json, plain_text, parser_version, content_hash, updated_at
                 FROM fragments WHERE id = ?1",
                [fragment.id],
                |row| Ok((json_column(row, 0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?)),
            ).unwrap();
        assert!(meta.editable);
        assert!(meta.parse_warnings.is_empty());
        assert_eq!(plain_text, "A100");
        assert_eq!(version, PARSER_VERSION);
        assert_eq!(db.raw_fragment(node.id).unwrap(), raw);
        assert_eq!(hash, fragment.content_hash);
        assert_eq!(updated_at, fragment.updated_at);
        assert_eq!(chapter_by_id(&db.list_nodes().unwrap(), node.id).global_affected_count, 1);
        let broken_version: i64 = conn.query_row(
            "SELECT parser_version FROM fragments WHERE node_id = ?1",
            [malformed.id],
            |row| row.get(0),
        ).unwrap();
        assert_eq!(broken_version, 0);
    };
    let mut reopened = Database::open(&path).unwrap();
    check_metadata(&reopened);
    reopened.import_backup_zip(&backup).unwrap();
    check_metadata(&reopened);
}

fn binary_rtf(binary: &[u8]) -> Vec<u8> {
    let prefix = format!(r"{{\rtf1{{\pict\bin{} ", binary.len());
    [prefix.as_bytes(), binary, b"}Binary fixture}"].concat()
}

fn blob_count(db: &Database) -> i64 {
    db.connection().unwrap().query_row("SELECT count(*) FROM rtf_blobs", [], |row| row.get(0)).unwrap()
}

fn pragma(db: &Database, name: &str) -> u64 {
    db.connection().unwrap().pragma_query_value(None, name, |row| row.get(0)).unwrap()
}

#[test]
fn compressed_rtf_round_trips_binary_and_reports_corruption() {
    let dir = TestDir::new();
    let db = Database::open(&dir.path().join("tmanual.db")).unwrap();
    let node = create(&db, None, "Binary fragment");
    let raw = binary_rtf(&[0, 0xfe, b'}', b'\\'].repeat(32 * 1024));
    let saved = db.save_fragment(node.id, &raw, None, vec![], vec![]).unwrap();
    let conn = db.connection().unwrap();
    let (inline, encoding, size, stored): (Vec<u8>, String, usize, Vec<u8>) = conn.query_row(
        "SELECT f.raw_rtf, b.encoding, b.raw_size, b.data FROM fragments f
         JOIN rtf_blobs b ON b.content_hash = f.content_hash WHERE f.node_id = ?1",
        [node.id], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
    ).unwrap();
    assert!(inline.is_empty());
    assert_eq!(encoding, "deflate");
    assert_eq!(size, raw.len());
    assert!(stored.len() < raw.len());
    assert_eq!(saved.fragment.rtf_bytes_len, raw.len());
    assert_eq!(db.raw_fragment(node.id).unwrap(), raw);

    conn.execute("UPDATE rtf_blobs SET raw_size = raw_size - 2", []).unwrap();
    assert_eq!(db.raw_fragment(node.id).unwrap_err().code, "DATABASE_ERROR");
    conn.execute("UPDATE rtf_blobs SET raw_size = raw_size + 2, data = substr(data, 1, length(data) - 1)", []).unwrap();
    assert_eq!(db.raw_fragment(node.id).unwrap_err().code, "DATABASE_ERROR");
    conn.execute("DELETE FROM rtf_blobs", []).unwrap();
    assert_eq!(db.raw_fragment(node.id).unwrap_err().code, "DATABASE_ERROR");
}

#[test]
fn identical_rtf_is_shared_by_captures_and_duplicates_until_last_reference_is_deleted() {
    let dir = TestDir::new();
    let db = Database::open(&dir.path().join("tmanual.db")).unwrap();
    let first = create(&db, None, "Original");
    let second = create(&db, None, "Second capture");
    let raw = br"{\rtf1 identical}";
    for id in [first.id, second.id] {
        db.save_fragment(id, raw, None, vec![], vec![]).unwrap();
    }
    assert_eq!(blob_count(&db), 1);
    let nodes = db.duplicate_node(first.id, false).unwrap();
    let duplicate = nodes.iter().find(|node| node.id != first.id && node.title == first.title).unwrap();
    assert_eq!(blob_count(&db), 1);
    assert_eq!(db.raw_fragment(duplicate.id).unwrap(), raw);

    db.delete_node(first.id).unwrap();
    assert_eq!(blob_count(&db), 1);
    db.delete_fragment(second.id).unwrap();
    assert_eq!(blob_count(&db), 1);
    assert_eq!(db.raw_fragment(duplicate.id).unwrap(), raw);
    db.delete_node(duplicate.id).unwrap();
    assert_eq!(blob_count(&db), 0);
}

fn create_freelist(conn: &Connection) {
    conn.execute_batch(
        "CREATE TABLE scratch_space(data BLOB);
         INSERT INTO scratch_space VALUES (zeroblob(1048576));
         DROP TABLE scratch_space;",
    ).unwrap();
}

#[test]
fn overwrites_deletions_and_explicit_compaction_reclaim_disk_space() {
    let dir = TestDir::new();
    let path = dir.path().join("tmanual.db");
    let db = Database::open(&path).unwrap();
    assert_eq!(pragma(&db, "auto_vacuum"), 2);
    let node = create(&db, None, "Large fragment");
    let mut state = 1u32;
    let binary: Vec<u8> = (0..512 * 1024).map(|_| {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state as u8
    }).collect();
    let raw = binary_rtf(&binary);
    let bytes = || fs::metadata(&path).unwrap().len();
    db.save_fragment(node.id, &raw, None, vec![], vec![]).unwrap();
    let conn = db.connection().unwrap();
    let encoding: String = conn.query_row("SELECT encoding FROM rtf_blobs", [], |row| row.get(0)).unwrap();
    assert_eq!(encoding, "raw");
    assert_eq!(db.raw_fragment(node.id).unwrap(), raw);

    let with_large_fragment = bytes();
    db.save_fragment(node.id, br"{\rtf1 small}", None, vec![], vec![]).unwrap();
    assert_eq!(blob_count(&db), 1);
    assert!(bytes() + 400 * 1024 < with_large_fragment);
    assert_eq!(pragma(&db, "freelist_count"), 0);
    db.save_fragment(node.id, &raw, None, vec![], vec![]).unwrap();
    let before_delete = bytes();
    db.delete_fragment(node.id).unwrap();
    assert!(bytes() + 400 * 1024 < before_delete);
    assert_eq!(pragma(&db, "freelist_count"), 0);

    create_freelist(conn);
    conn.execute("INSERT INTO rtf_blobs VALUES ('orphan', 'raw', 1, x'00', 'fixture')", []).unwrap();
    conn.execute("INSERT INTO preview_assets VALUES ('orphan', 'image/bmp', x'00', 'fixture')", []).unwrap();
    let info = || db.app_info("test", dir.path(), &path).unwrap();
    let before = info();
    assert_eq!(before.db_bytes_len, bytes());
    assert_eq!(before.reclaimable_bytes_len, pragma(&db, "freelist_count") * pragma(&db, "page_size"));
    assert!(before.reclaimable_bytes_len > 0);
    let compact = db.compact_database().unwrap();
    assert_eq!(compact.before_bytes_len, before.db_bytes_len);
    assert_eq!(compact.after_bytes_len, bytes());
    assert!(compact.before_bytes_len > compact.after_bytes_len);
    assert_eq!(compact.reclaimed_bytes_len, compact.before_bytes_len - compact.after_bytes_len);
    assert_eq!(compact.migrated_fragments, 0);
    assert_eq!(info().reclaimable_bytes_len, 0);
    assert_eq!(blob_count(&db), 0);
    assert!(!conn.prepare("SELECT 1 FROM preview_assets").unwrap().exists([]).unwrap());
}

fn save_test_fragment(db: &Database, node_id: i64, raw: &[u8]) -> FragmentDetail {
    db.save_fragment(node_id, raw, None, vec![], vec![]).unwrap().fragment
}

fn global_input(fragment_id: i64, variable_id: i64, source: &str) -> CreateBindingInput {
    CreateBindingInput {
        expected_content_hash: None, new_variable: None,
        fragment_id, variable_id: Some(variable_id), mode: BindingMode::GlobalText, source_text: source.into(),
        scope: BindingScope::BodyOnly, segment_id: None, char_start: None, char_end: None,
    }
}

fn binding_update(binding_id: i64) -> UpdateBindingInput {
    UpdateBindingInput {
        expected_content_hash: None, variable_update: None,
        binding_id, variable_id: None, mode: None, source_text: None, scope: None,
        fragment_id: None, segment_id: None, char_start: None, char_end: None,
    }
}

#[test]
fn global_rule_applies_to_current_and_future_fragments_after_deleting_its_origin() {
    let dir = TestDir::new();
    let db = Database::open(&dir.path().join("tmanual.db")).unwrap();
    let origin = create(&db, None, "Origin").id;
    let other = create(&db, None, "Other").id;
    let future = create(&db, None, "Future").id;
    let variable = variable(&db);
    let first = save_test_fragment(&db, origin, br"{\rtf1 MODEL}");
    save_test_fragment(&db, other, br"{\rtf1 MODEL MODEL}");
    let created = db.create_binding(global_input(first.id, variable.id, "MODEL")).unwrap();
    assert_eq!(created.binding.fragment_id, None);
    assert_eq!((created.match_count, created.global_affected_fragments, created.global_affected_occurrences), (1, 2, 3));
    let rows = db.list_nodes().unwrap();
    let row = chapter_by_id(&rows, other);
    assert_eq!((row.binding_count, row.local_binding_count, row.global_binding_count), (1, 0, 1));
    assert_eq!((row.global_affected_count, row.global_potential_count, row.decoupled_global_binding_count), (2, 2, 0));
    assert!(!row.global_decoupled);
    assert_eq!(db.render_fragment(other, None, None, false).unwrap().preview.segment_previews[0].rendered_text,
        "default default");

    db.delete_fragment(origin).unwrap();
    let detail = save_test_fragment(&db, future, br"{\rtf1 future MODEL}");
    assert_eq!(detail.bindings[0].id, created.binding.id);
    assert_eq!(detail.bindings[0].global_affected_occurrences, 3);
    db.delete_variable(variable.id).unwrap();
    assert!(db.get_fragment(other).unwrap().unwrap().bindings.is_empty());
    assert_eq!(chapter_by_id(&db.list_nodes().unwrap(), future).global_potential_count, 0);
}

#[test]
fn fragment_decouple_and_exclusions_control_all_render_paths_and_survive_copy_and_recapture() {
    let dir = TestDir::new();
    let db = Database::open(&dir.path().join("tmanual.db")).unwrap();
    let origin = create(&db, None, "Origin").id;
    let target = create(&db, None, "Target").id;
    let variable = variable(&db);
    let first = save_test_fragment(&db, origin, br"{\rtf1 MODEL NAME}");
    let second = save_test_fragment(&db, target, br"{\rtf1 MODEL MODEL NAME LOCAL}");
    let model = db.create_binding(global_input(first.id, variable.id, "MODEL")).unwrap().binding.id;
    let name = db.create_binding(global_input(first.id, variable.id, "NAME")).unwrap().binding.id;
    let local = db.create_binding(CreateBindingInput {
        mode: BindingMode::ExactOccurrence, segment_id: Some(0), char_start: Some(17),
        char_end: Some(22), ..global_input(second.id, variable.id, "LOCAL")
    }).unwrap().binding.id;
    assert_eq!(db.set_fragment_binding_excluded(second.id, local, true).unwrap_err().code, "INVALID_INPUT");

    db.set_fragment_binding_excluded(second.id, model, true).unwrap();
    let render = || db.render_fragment(target, None, None, true).unwrap();
    assert_eq!(render().preview.segment_previews[0].rendered_text, "MODEL MODEL default default");
    let (rtf, _) = render().into_copy(false).unwrap();
    assert_eq!(crate::rtf::parse(&rtf).plain_text(), "MODEL MODEL default default");
    let detail = db.get_fragment(target).unwrap().unwrap();
    let excluded = detail.bindings.iter().find(|binding| binding.id == model).unwrap();
    assert!(excluded.excluded_in_fragment);
    assert_eq!((excluded.match_count_in_fragment, excluded.global_affected_fragments,
        excluded.global_affected_occurrences), (2, 1, 1));
    assert_eq!((detail.global_affected_count, detail.global_potential_count, detail.decoupled_global_binding_count),
        (1, 3, 1));
    assert!(db.locate_variable_matches(target, None, Some(model)).unwrap().is_empty());
    assert_eq!(db.locate_variable_matches(target, None, Some(name)).unwrap().len(), 1);
    assert_eq!(db.preview_manual_assembly(&[target], None, None).unwrap().total_replaced_count, 2);
    assert_eq!(db.render_manual_assembly(&[target], None, None, false).unwrap().total_replaced_count, 2);

    let set_decoupled = |decoupled| db.set_fragment_global_decoupled(target, decoupled, |_, _| {
        std::sync::Arc::new(Vec::new())
    }).unwrap();
    let detail = set_decoupled(true);
    assert!(detail.global_decoupled);
    assert_eq!((detail.bindings.len(), detail.global_affected_count, detail.global_potential_count), (3, 0, 3));
    assert_eq!(db.locate_variable_matches(target, None, None).unwrap()[0].binding_id, local);
    assert_eq!(render().preview.segment_previews[0].rendered_text, "MODEL MODEL NAME default");
    assert_eq!(db.preview_manual_assembly(&[target], None, None).unwrap().total_replaced_count, 1);
    assert_eq!(db.render_manual_assembly(&[target], None, None, false).unwrap().total_replaced_count, 1);
    let detail = save_test_fragment(&db, target, br"{\rtf1 MODEL MODEL MODEL NAME LOCAL}");
    assert!(detail.global_decoupled);
    assert_eq!((detail.global_potential_count, detail.decoupled_global_binding_count), (4, 1));

    let rows = db.duplicate_node(target, false).unwrap();
    let clone = rows.iter().find(|row| row.id != target && row.title == "Target").unwrap();
    for row in [clone, chapter_by_id(&rows, target)] {
        assert!(row.global_decoupled);
        assert_eq!((row.binding_count, row.local_binding_count, row.global_binding_count), (1, 1, 0));
        assert_eq!((row.global_affected_count, row.global_potential_count, row.decoupled_global_binding_count),
            (0, 4, 1));
    }
    let copy = db.get_fragment(clone.id).unwrap().unwrap();
    assert_eq!(copy.bindings.iter().filter(|binding| binding.excluded_in_fragment).count(), 1);
    assert!(copy.bindings.iter().any(|binding| binding.id == model));
    let reused = db.create_binding(global_input(second.id, variable.id, "MODEL")).unwrap();
    assert_eq!(reused.binding.id, model);
    assert!(!reused.binding.excluded_in_fragment);
    assert_eq!(reused.warnings.len(), 2);
    assert_eq!(reused.global_affected_occurrences, 1);
    let recoupled = set_decoupled(false);
    assert_eq!((recoupled.global_affected_count, recoupled.decoupled_global_binding_count), (4, 0));
    db.set_fragment_binding_excluded(copy.id, model, false).unwrap();
    assert_eq!(chapter_by_id(&db.list_nodes().unwrap(), clone.id).decoupled_global_binding_count, 0);
}

#[test]
fn update_binding_changes_rule_mode_scope_variable_and_anchor_transactionally() {
    let dir = TestDir::new();
    let db = Database::open(&dir.path().join("tmanual.db")).unwrap();
    let first = create(&db, None, "First").id;
    let second = create(&db, None, "Second").id;
    let original = variable(&db);
    let alternate = assembly_variable(&db, "alt", "Alternate", "A");
    let one = save_test_fragment(&db, first, br"{\rtf1 MODEL NAME}");
    let two = save_test_fragment(&db, second, br"{\rtf1 MODEL NAME NAME}");
    let exact = db.create_binding(CreateBindingInput {
        mode: BindingMode::ExactOccurrence, segment_id: Some(0), char_start: Some(0),
        char_end: Some(5), ..global_input(one.id, original.id, "MODEL")
    }).unwrap().binding.id;
    let anchored = db.update_binding(UpdateBindingInput {
        segment_id: Some(0), char_start: Some(6), char_end: Some(10), ..binding_update(exact)
    }).unwrap();
    assert_eq!(anchored.binding.source_text, "NAME");
    assert_eq!((anchored.match_count, anchored.global_affected_occurrences), (1, 1));
    assert_eq!(db.locate_variable_matches(first, None, Some(exact)).unwrap()[0].char_start, 6);
    assert_eq!(db.update_binding(UpdateBindingInput {
        scope: Some(BindingScope::ShapeOnly), ..binding_update(exact)
    }).unwrap_err().code, "INVALID_INPUT");

    let promoted = db.update_binding(UpdateBindingInput {
        mode: Some(BindingMode::GlobalText), variable_id: Some(alternate.id), source_text: Some("MODEL".into()),
        scope: Some(BindingScope::All), ..binding_update(exact)
    }).unwrap();
    assert_eq!(promoted.binding.fragment_id, None);
    assert!(promoted.binding.locator.is_none());
    assert_eq!(promoted.binding.variable_id, alternate.id);
    assert_eq!((promoted.match_count, promoted.global_affected_fragments, promoted.global_affected_occurrences),
        (1, 2, 2));

    let other = db.create_binding(global_input(one.id, original.id, "NAME")).unwrap().binding.id;
    assert_eq!(db.create_binding(global_input(two.id, alternate.id, "NAME")).unwrap_err().code, "INVALID_INPUT");
    assert_eq!(db.update_binding(UpdateBindingInput {
        source_text: Some("NAME".into()), scope: Some(BindingScope::BodyOnly), ..binding_update(exact)
    }).unwrap_err().code, "INVALID_INPUT");
    assert_eq!(db.update_binding(UpdateBindingInput {
        source_text: Some(String::new()), ..binding_update(exact)
    }).unwrap_err().code, "INVALID_INPUT");
    let changed = db.update_binding(UpdateBindingInput {
        source_text: Some("NAME".into()), fragment_id: Some(two.id), ..binding_update(exact)
    }).unwrap();
    assert_eq!((changed.match_count, changed.global_affected_fragments, changed.global_affected_occurrences), (2, 2, 3));
    assert!(db.update_binding(UpdateBindingInput {
        mode: Some(BindingMode::ExactOccurrence), fragment_id: Some(two.id), ..binding_update(exact)
    }).unwrap_err().message.contains("0 处或多处"));
    db.set_fragment_binding_excluded(one.id, exact, true).unwrap();
    let demoted = db.update_binding(UpdateBindingInput {
        mode: Some(BindingMode::ExactOccurrence), fragment_id: Some(one.id), ..binding_update(exact)
    }).unwrap();
    assert_eq!(demoted.binding.fragment_id, Some(one.id));
    assert_eq!(demoted.binding.source_text, "NAME");
    assert_eq!(demoted.match_count, 1);
    let second_detail = db.get_fragment(second).unwrap().unwrap();
    assert_eq!(second_detail.bindings.iter().map(|binding| binding.id).collect::<Vec<_>>(), [other]);
    let rows = db.list_nodes().unwrap();
    assert_eq!(chapter_by_id(&rows, first).decoupled_global_binding_count, 0);
    let moved = db.update_binding(UpdateBindingInput {
        fragment_id: Some(two.id), segment_id: Some(0), char_start: Some(11), char_end: Some(15),
        ..binding_update(exact)
    }).unwrap();
    assert_eq!(moved.binding.fragment_id, Some(two.id));
    assert_eq!(db.locate_variable_matches(second, None, Some(exact)).unwrap()[0].char_start, 11);
}

fn legacy_schema() -> String {
    let schema = SCHEMA[0]
        .replace(",\n    layout_columns INTEGER NOT NULL DEFAULT 1 CHECK (layout_columns IN (1, 2))", "")
        .replace(",\n    platform_id INTEGER NULL REFERENCES platforms(id) ON DELETE CASCADE", "");
    format!("{schema}{}", FRAGMENTS_SCHEMA
        .replace("node_id INTEGER NOT NULL REFERENCES", "node_id INTEGER NOT NULL UNIQUE REFERENCES")
        .replace("    lang TEXT NOT NULL DEFAULT 'zh',\n", "")
        .replace(",\n    UNIQUE(node_id, lang)", ""))
}

#[test]
fn legacy_global_bindings_migrate_through_open_import_and_export() {
    let dir = TestDir::new();
    let legacy_path = dir.path().join("legacy.db");
    let legacy_zip = dir.path().join("legacy.zip");
    let exported_zip = dir.path().join("exported.zip");
    {
        let conn = open_connection(&legacy_path).unwrap();
        let legacy_schema = legacy_schema()
            .replace(",\n    global_decoupled INTEGER NOT NULL DEFAULT 0 CHECK(global_decoupled IN (0, 1))", "")
            .replace("fragment_id INTEGER NULL REFERENCES fragments", "fragment_id INTEGER NOT NULL REFERENCES fragments")
            .replace(",\n    CHECK((mode = 'global_text' AND fragment_id IS NULL) OR\n          (mode = 'exact_occurrence' AND fragment_id IS NOT NULL))", "");
        conn.execute_batch(&legacy_schema).unwrap();
        conn.execute_batch(
            "INSERT INTO nodes(id, title, created_at, updated_at) VALUES
                (1, 'Original', 'created', 'updated'), (2, 'Duplicate', 'created', 'updated'),
                (3, 'Conflict', 'created', 'updated'), (4, 'Unbound', 'created', 'updated');
             INSERT INTO variable_defs(id, key, label, default_value, created_at, updated_at) VALUES
                (1, 'model', 'Model', 'default', 'created', 'updated'),
                (2, 'alternate', 'Alternate', 'different', 'created', 'updated');",
        ).unwrap();
        for (id, raw) in [
            (1, br"{\rtf1 MODEL}".as_slice()),
            (2, br"{\rtf1 MODEL}".as_slice()),
            (3, br"{\rtf1 MODEL MODEL}".as_slice()),
            (4, br"{\rtf1 MODEL}".as_slice()),
        ] {
            conn.execute(
                "INSERT INTO fragments(id, node_id, raw_rtf, content_hash, parser_version, plain_text,
                    rtf_meta_json, created_at, updated_at)
                 VALUES (?1, ?1, ?2, ?3, 0, 'obsolete', '{\"editable\":false}', 'created', 'updated')",
                params![id, raw, hex::encode(Sha256::digest(raw))],
            ).unwrap();
        }
        conn.execute_batch(
            "INSERT INTO variable_bindings(id, fragment_id, variable_id, mode, source_text, scope, created_at) VALUES
                (10, 1, 1, 'global_text', 'MODEL', 'body_only', 'created'),
                (11, 2, 1, 'global_text', 'MODEL', 'body_only', 'created'),
                (12, 3, 2, 'global_text', 'MODEL', 'body_only', 'created');",
        ).unwrap();
    }
    zip_fixture(&legacy_path, &legacy_zip);

    let check = |db: &Database| {
        assert_eq!(pragma(db, "user_version"), 2);
        let rows = db.list_nodes().unwrap();
        for id in [1, 2, 4] {
            let row = chapter_by_id(&rows, id);
            assert_eq!((row.local_binding_count, row.global_binding_count, row.global_affected_count), (0, 1, 1));
            let detail = db.get_fragment(id).unwrap().unwrap();
            assert_eq!(detail.bindings[0].id, 10);
            assert_eq!(detail.bindings[0].fragment_id, None);
            assert_eq!(detail.bindings[0].global_affected_fragments, 3);
        }
        let conflicted = chapter_by_id(&rows, 3);
        assert_eq!((conflicted.local_binding_count, conflicted.global_binding_count,
            conflicted.global_potential_count, conflicted.decoupled_global_binding_count), (2, 0, 2, 1));
        let detail = db.get_fragment(3).unwrap().unwrap();
        assert_eq!(detail.bindings.len(), 3);
        assert!(detail.bindings[0].excluded_in_fragment);
        assert_eq!(detail.bindings[1].id, 12);
        assert!(detail.bindings[1..].iter().all(|binding| !binding.stale && binding.variable_id == 2));
        let rendered = db.render_fragment(3, None, None, false).unwrap().preview;
        assert!(rendered.ok);
        assert_eq!(rendered.segment_previews[0].rendered_text, "different different");
    };
    let opened = Database::open(&legacy_path).unwrap();
    check(&opened);
    let mut restored = Database::open(&dir.path().join("restored.db")).unwrap();
    restored.import_backup_zip(&legacy_zip).unwrap();
    check(&restored);
    restored.export_backup_zip(&exported_zip).unwrap();
    let mut round_trip = Database::open(&dir.path().join("round_trip.db")).unwrap();
    round_trip.import_backup_zip(&exported_zip).unwrap();
    check(&round_trip);
}

fn zip_fixture(database: &Path, target: &Path) {
    use std::io::Write;

    let mut zip = zip::ZipWriter::new(fs::File::create(target).unwrap());
    zip.start_file("tmanual.db", zip::write::SimpleFileOptions::default()).unwrap();
    zip.write_all(&fs::read(database).unwrap()).unwrap();
    zip.finish().unwrap();
}

#[test]
fn legacy_database_open_and_backup_restore_migrate_and_compact_losslessly() {
    let dir = TestDir::new();
    let legacy_path = dir.path().join("legacy.db");
    let backup_path = dir.path().join("legacy.zip");
    let raw = binary_rtf(&[0, 0x91, 0xff, b'}'].repeat(256 * 1024));
    let hash = hex::encode(Sha256::digest(&raw));
    {
        let conn = open_connection(&legacy_path).unwrap();
        conn.execute_batch(&legacy_schema()).unwrap();
        conn.execute_batch(
            "ALTER TABLE nodes DROP COLUMN kind;
             INSERT INTO nodes(id, parent_id, title, created_at, updated_at) VALUES
             (1, NULL, 'Legacy', 'created', 'updated'),
             (2, 1, 'Legacy child', 'created', 'updated');",
        ).unwrap();
        conn.execute(
            "INSERT INTO fragments(id, node_id, raw_rtf, content_hash, parser_version, plain_text,
                                   rtf_meta_json, created_at, updated_at)
             VALUES (1, 1, ?1, ?2, ?3, 'Binary fixture', '{\"editable\":true}', 'created', 'updated')",
            params![raw, hash, PARSER_VERSION],
        ).unwrap();
        create_freelist(&conn);
        assert_eq!(conn.pragma_query_value(None, "auto_vacuum", |row| row.get::<_, i64>(0)).unwrap(), 0);
        assert!(conn.pragma_query_value(None, "freelist_count", |row| row.get::<_, i64>(0)).unwrap() > 0);
    }
    let legacy_size = fs::metadata(&legacy_path).unwrap().len();
    zip_fixture(&legacy_path, &backup_path);
    let check_migration = |db: &Database| {
        let chapters = db.list_nodes().unwrap();
        assert_eq!(chapters.len(), 2);
        assert_eq!(chapter_by_id(&chapters, 1).kind, NodeKind::Normal);
        assert_eq!(chapter_by_id(&chapters, 1).layout_columns, 1);
        let child = chapter_by_id(&chapters, 2);
        assert_eq!(child.parent_id, Some(1));
        assert_eq!(child.kind, NodeKind::Normal);
        assert_eq!(db.raw_fragment(1).unwrap(), raw);
        assert_eq!(pragma(db, "auto_vacuum"), 2);
        assert_eq!(pragma(db, "freelist_count"), 0);
        assert_eq!(blob_count(db), 1);
        let (inline, stored_hash, created_at): (usize, String, String) = db.connection().unwrap().query_row(
            "SELECT length(f.raw_rtf), b.content_hash, b.created_at FROM fragments f
             JOIN rtf_blobs b ON b.content_hash = f.content_hash",
            [], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        ).unwrap();
        assert_eq!(inline, 0);
        assert_eq!(stored_hash, hash);
        assert_eq!(created_at, "created");
        assert!(fs::metadata(&db.path).unwrap().len() < legacy_size / 4);
    };
    let opened = Database::open(&legacy_path).unwrap();
    check_migration(&opened);

    let mut restored = Database::open(&dir.path().join("restored.db")).unwrap();
    let imported = restored.import_backup_zip(&backup_path).unwrap();
    assert_eq!(imported.db_bytes_len, legacy_size);
    check_migration(&restored);
}

#[test]
fn preview_assets_compress_bmp_and_preserve_png_and_resolved_data_urls() {
    let dir = TestDir::new();
    let db = Database::open(&dir.path().join("tmanual.db")).unwrap();
    let node = create(&db, None, "Images");
    let pixels_size = 256u32 * 256 * 3;
    let bmp_size = 54 + pixels_size;
    let mut bmp = vec![0; bmp_size as usize];
    bmp[..2].copy_from_slice(b"BM");
    bmp[2..6].copy_from_slice(&bmp_size.to_le_bytes());
    bmp[10..14].copy_from_slice(&54u32.to_le_bytes());
    bmp[14..18].copy_from_slice(&40u32.to_le_bytes());
    bmp[18..22].copy_from_slice(&256u32.to_le_bytes());
    bmp[22..26].copy_from_slice(&256u32.to_le_bytes());
    bmp[26..28].copy_from_slice(&1u16.to_le_bytes());
    bmp[28..30].copy_from_slice(&24u16.to_le_bytes());
    bmp[34..38].copy_from_slice(&pixels_size.to_le_bytes());
    let png = STANDARD.decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jq2kAAAAASUVORK5CYII=").unwrap();
    let bmp_hash = hex::encode(Sha256::digest(&bmp));
    let png_hash = hex::encode(Sha256::digest(&png));
    let preview = HtmlPreview {
        html: format!(r#"<img src="tmanual-asset://{bmp_hash}"><img src="tmanual-asset://{png_hash}">"#),
        assets: vec![
            PreviewAsset { hash: bmp_hash.clone(), mime: "image/bmp".into(), data: bmp.clone() },
            PreviewAsset { hash: png_hash.clone(), mime: "image/png".into(), data: png.clone() },
        ],
    };
    db.save_fragment(node.id, br"{\rtf1 images}", Some(preview), vec![], vec![]).unwrap();
    let conn = db.connection().unwrap();
    let stored = |hash: &str| -> Vec<u8> {
        conn.query_row("SELECT data FROM preview_assets WHERE content_hash = ?1", [hash], |row| row.get(0)).unwrap()
    };
    let stored_bmp = stored(&bmp_hash);
    assert!(stored_bmp.starts_with(storage::ASSET_DEFLATE_MAGIC));
    assert!(stored_bmp.len() < bmp.len());
    assert_eq!(stored(&png_hash), png);
    let html = db.get_fragment(node.id).unwrap().unwrap().preview_html.unwrap();
    assert!(html.contains(&format!("data:image/bmp;base64,{}", STANDARD.encode(&bmp))));
    assert!(html.contains(&format!("data:image/png;base64,{}", STANDARD.encode(&png))));
}

#[test]
fn fragment_detail_backfills_missing_preview_images_from_rtf() {
    let dir = TestDir::new();
    let db = Database::open(&dir.path().join("tmanual.db")).unwrap();
    let node = create(&db, None, "RTF picture");
    assert!(db.fragment_rtf_for_images_for_lang(node.id, None).unwrap().is_none());
    let png = STANDARD.decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jq2kAAAAASUVORK5CYII=").unwrap();
    let encoded = hex::encode(&png);
    let raw = format!(r"{{\rtf1{{\*\shppict{{\pict\pngblip {encoded}}}}}}}");
    let preview = HtmlPreview {
        html: r#"<img width="456" height="325" align="left">"#.into(),
        assets: vec![],
    };
    db.save_fragment(node.id, raw.as_bytes(), Some(preview), vec![], vec![]).unwrap();

    let detail = db.get_fragment(node.id).unwrap().unwrap();
    let (content_hash, stored_rtf) = db.fragment_rtf_for_images_for_lang(node.id, None).unwrap().unwrap();
    assert_eq!(detail.content_hash, content_hash);
    assert_eq!(stored_rtf, raw.as_bytes());
    let pictures = crate::rtf::extract_pictures(&stored_rtf);
    let [picture] = pictures.as_slice() else { panic!("expected one picture") };
    assert_eq!(picture.data, png);
    let dtos = crate::rtf::to_dto(&pictures);
    let dto = &dtos[0];
    assert_eq!(dto.index, 1);
    assert_eq!(dto.hash, hex::encode(Sha256::digest(&png)));
    assert_eq!(dto.mime, "image/png");
    assert_eq!(dto.original_format, "png");
    assert_eq!(dto.source_kind, "inline");
    assert_eq!((dto.width, dto.height), (Some(1), Some(1)));
    assert_eq!(dto.bytes_len, png.len());
    assert_eq!(dto.data_url, format!("data:image/png;base64,{}", STANDARD.encode(&png)));
    let html = detail.preview_html.unwrap();
    assert!(html.contains(&format!(r#"<img src="{}" width="456" height="325" align="left">"#, dto.data_url)), "{html}");

    let cached = db.get_fragment_with_picture_cache_for_lang(node.id, None, |hash, raw| {
        assert_eq!(hash, content_hash);
        assert_eq!(raw, stored_rtf);
        std::sync::Arc::new(pictures)
    }).unwrap().unwrap();
    assert_eq!(cached.preview_html.as_deref(), Some(html.as_str()));
}

#[test]
fn backup_restores_snapshot_keeps_previous_database_and_rejects_invalid_payload() {
    let dir = TestDir::new();
    let path = dir.path().join("tmanual.db");
    let mut db = Database::open(&path).unwrap();
    create(&db, None, "Snapshot");
    let zip = dir.path().join("backup.zip");
    let exported = db.export_backup_zip(&zip).unwrap();
    assert!(exported.db_bytes_len >= 4096);
    create(&db, None, "Before restore");
    let imported = db.import_backup_zip(&zip).unwrap();
    assert_eq!((imported.bytes_len, imported.db_bytes_len), (exported.bytes_len, exported.db_bytes_len));
    assert_eq!(db.list_nodes().unwrap().len(), 1);
    let previous = Database::open(&dir.path().join("tmanual.db.bak")).unwrap();
    assert_eq!(previous.list_nodes().unwrap().len(), 2);

    let bad_db = dir.path().join("bad.db");
    let conn = open_connection(&bad_db).unwrap();
    conn.execute_batch("CREATE TABLE unrelated (a INTEGER);").unwrap();
    conn.execute("INSERT INTO unrelated VALUES (?1)", params![1]).unwrap();
    drop(conn);
    let bad_zip = dir.path().join("bad.zip");
    zip_fixture(&bad_db, &bad_zip);
    assert_eq!(db.import_backup_zip(&bad_zip).unwrap_err().code, "INVALID_BACKUP");
    assert_eq!(db.list_nodes().unwrap()[0].title, "Snapshot");
    assert_eq!(previous.list_nodes().unwrap().len(), 2);
    let conn = db.connection().unwrap();
    assert_eq!(conn.query_row("PRAGMA journal_mode", [], |r| r.get::<_, String>(0)).unwrap(), "delete");
    for (pragma, value) in [("synchronous", 2), ("foreign_keys", 1), ("busy_timeout", 5000)] {
        assert_eq!(conn.query_row(&format!("PRAGMA {pragma}"), [], |r| r.get::<_, i64>(0)).unwrap(), value);
    }
}

#[test]
fn backup_preserves_parallel_chapters_and_rejects_invalid_kinds() {
    let dir = TestDir::new();
    let mut db = Database::open(&dir.path().join("tmanual.db")).unwrap();
    let root = create(&db, None, "Root");
    let parallel = create_parallel(&db, root.id, "Alternative");
    db.update_node(UpdateNodeInput {
        id: parallel.id, layout_columns: Some(2), title: None, kind: None, condition_note: None, tags: None,
    
        platform_id: None,
    }).unwrap();
    let backup_path = dir.path().join("backup.zip");
    db.export_backup_zip(&backup_path).unwrap();
    db.delete_node(parallel.id).unwrap();
    db.import_backup_zip(&backup_path).unwrap();
    let chapters = db.list_nodes().unwrap();
    let restored = chapter_by_id(&chapters, parallel.id);
    assert_eq!(restored.parent_id, Some(root.id));
    assert_eq!(restored.kind, NodeKind::Parallel);
    assert_eq!(restored.layout_columns, 2);

    // Remove the CHECK so integrity_check passes and restore must validate the stored kinds.
    let schema = legacy_schema().replace(" CHECK(kind IN ('normal','parallel'))", "");
    for kind in ["corrupted", "parallel"] {
        let bad_db = dir.path().join(format!("{kind}.db"));
        let bad_zip = dir.path().join(format!("{kind}.zip"));
        {
            let conn = open_connection(&bad_db).unwrap();
            conn.execute_batch(&schema).unwrap();
            conn.execute(
                "INSERT INTO nodes(title, created_at, updated_at, kind)
                 VALUES ('Invalid root', 'created', 'updated', ?1)",
                [kind],
            ).unwrap();
        }
        zip_fixture(&bad_db, &bad_zip);
        let error = db.import_backup_zip(&bad_zip).unwrap_err();
        assert_eq!(error.code, "INVALID_BACKUP");
        assert_eq!(error.message, "Invalid chapter kind");
        assert_eq!(chapter_by_id(&db.list_nodes().unwrap(), parallel.id).kind, NodeKind::Parallel);
    }
}

#[test]
fn parallel_images_crud_duplicate_cascade_and_export_isolation() {
    let dir = TestDir::new();
    let db = Database::open(&dir.path().join("tmanual.db")).unwrap();
    let chapter = create(&db, None, "3.1 规格表");
    let other_chapter = create(&db, None, "3.2 其他章节");
    let raw_rtf = br"{\rtf1\ansi\pard Original TE654N spec\par}";
    db.save_fragment(chapter.id, raw_rtf, None, vec!["Rich Text Format".into()], vec![]).unwrap();
    let baseline_assembled = db.render_manual_assembly(&[chapter.id], None, None, false).unwrap();

    let png = STANDARD
        .decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jq2kAAAAASUVORK5CYII=")
        .unwrap();
    let added = db
        .add_parallel_image(chapter.id, "image/png", Some(1), Some(1), png.clone(), "出口版底图备用")
        .unwrap();
    assert_eq!(added.node_id, chapter.id);
    assert_eq!(added.note, "出口版底图备用");
    assert_eq!(added.width, Some(1));
    assert_eq!(added.height, Some(1));
    assert!(added.data_url.starts_with("data:image/png;base64,"));

    let nodes = db.list_nodes().unwrap();
    assert_eq!(chapter_by_id(&nodes, chapter.id).parallel_image_count, 1);

    // Cross-chapter node ownership guard blocks mismatched node_id updates/deletes.
    assert!(db.update_parallel_image_note(added.id, "越权修改", Some(other_chapter.id)).is_err());
    assert!(db.delete_parallel_image(added.id, Some(other_chapter.id)).is_err());

    let updated = db
        .update_parallel_image_note(added.id, "更新后的技术储备备注", Some(chapter.id))
        .unwrap();
    assert_eq!(updated.note, "更新后的技术储备备注");
    let (raw_mime, raw_bytes) = db.get_parallel_image_raw(added.id).unwrap();
    assert_eq!(raw_mime, "image/png");
    assert_eq!(raw_bytes, png);

    // Chapter render and manual assembly must remain byte-for-byte identical after adding parallel images.
    let rendered = db.render_fragment(chapter.id, None, None, true).unwrap();
    let (rendered_bytes, _) = rendered.into_copy(false).unwrap();
    assert_eq!(rendered_bytes, raw_rtf);
    let assembled = db.render_manual_assembly(&[chapter.id], None, None, false).unwrap();
    assert_eq!(assembled.chapter_count, 1);
    assert_eq!(assembled.chapters, baseline_assembled.chapters);

    // Deleting fragment keeps chapter's parallel reserve images intact.
    db.delete_fragment(chapter.id).unwrap();
    assert_eq!(db.list_parallel_images(chapter.id).unwrap().len(), 1);

    // Duplicating chapter clones parallel images and their notes.
    let all_after_dup = db.duplicate_node(chapter.id, false).unwrap();
    let clone = all_after_dup
        .iter()
        .find(|n| n.id != chapter.id && n.id != other_chapter.id)
        .unwrap();
    assert_eq!(clone.parallel_image_count, 1);
    let clone_imgs = db.list_parallel_images(clone.id).unwrap();
    assert_eq!(clone_imgs.len(), 1);
    assert_eq!(clone_imgs[0].note, "更新后的技术储备备注");

    // Deleting a single parallel image works, and deleting node cascades cleanly.
    db.delete_parallel_image(added.id, Some(chapter.id)).unwrap();
    assert!(db.list_parallel_images(chapter.id).unwrap().is_empty());
    db.delete_node(clone.id).unwrap();
    let remaining: i64 = db
        .connection()
        .unwrap()
        .query_row("SELECT count(*) FROM node_parallel_images", [], |r| r.get(0))
        .unwrap();
    assert_eq!(remaining, 0);
}

#[test]
fn legacy_database_and_backup_without_parallel_images_remain_compatible() {
    let dir = TestDir::new();
    let legacy_path = dir.path().join("legacy.db");
    {
        let conn = open_connection(&legacy_path).unwrap();
        // Legacy schema without node_parallel_images table
        conn.execute_batch(&legacy_schema()).unwrap();
        conn.execute_batch(storage::RTF_BLOBS_SCHEMA).unwrap();
        conn.execute(
            "INSERT INTO nodes(title, created_at, updated_at, kind) VALUES ('旧版章节', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z', 'normal')",
            [],
        ).unwrap();
    }

    // 1. Opening a legacy database directly upgrades cleanly and preserves data.
    let mut db = Database::open(&legacy_path).unwrap();
    let nodes = db.list_nodes().unwrap();
    assert_eq!(nodes.len(), 1);
    assert_eq!(nodes[0].title, "旧版章节");
    assert_eq!(nodes[0].parallel_image_count, 0);

    // 2. Importing a legacy backup ZIP (without node_parallel_images) succeeds and creates the table.
    let legacy_backup_db = dir.path().join("legacy-backup.db");
    {
        let conn = open_connection(&legacy_backup_db).unwrap();
        conn.execute_batch(&legacy_schema()).unwrap();
        conn.execute_batch(storage::RTF_BLOBS_SCHEMA).unwrap();
        conn.execute(
            "INSERT INTO nodes(title, created_at, updated_at, kind) VALUES ('备份旧章节', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z', 'normal')",
            [],
        ).unwrap();
    }
    let legacy_zip = dir.path().join("legacy.zip");
    zip_fixture(&legacy_backup_db, &legacy_zip);
    db.import_backup_zip(&legacy_zip).unwrap();
    let restored_nodes = db.list_nodes().unwrap();
    assert_eq!(restored_nodes.len(), 1);
    assert_eq!(restored_nodes[0].title, "备份旧章节");

    // Adding a parallel image after importing a legacy backup works and round-trips through backup.
    let png = STANDARD
        .decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jq2kAAAAASUVORK5CYII=")
        .unwrap();
    let img = db
        .add_parallel_image(restored_nodes[0].id, "image/png", Some(1), Some(1), png, "新版本备用图")
        .unwrap();
    let v2_zip = dir.path().join("v2.zip");
    db.export_backup_zip(&v2_zip).unwrap();
    db.delete_parallel_image(img.id, Some(restored_nodes[0].id)).unwrap();
    assert!(db.list_parallel_images(restored_nodes[0].id).unwrap().is_empty());

    db.import_backup_zip(&v2_zip).unwrap();
    let roundtrip = db.list_parallel_images(restored_nodes[0].id).unwrap();
    assert_eq!(roundtrip.len(), 1);
    assert_eq!(roundtrip[0].note, "新版本备用图");

    // Oversized uncompressed asset must be rejected by decode_asset_with_limit and backup validation.
    assert!(storage::decode_asset_with_limit(vec![1u8; 32], 16).is_err());
    let bad_img_db = dir.path().join("bad-img.db");
    {
        let conn = open_connection(&bad_img_db).unwrap();
        conn.execute_batch(&SCHEMA.concat()).unwrap();
        conn.execute(
            "INSERT INTO nodes(id, title, created_at, updated_at, kind) VALUES (1, 'N', 't', 't', 'normal')",
            [],
        ).unwrap();
        conn.execute(
            "INSERT INTO node_parallel_images(node_id, content_hash, mime_type, bytes_len, data, note, sort_order, created_at, updated_at)
             VALUES (1, 'h', 'image/png', 999999999, x'01', '', 0, 't', 't')",
            [],
        ).unwrap();
    }
    let bad_img_zip = dir.path().join("bad-img.zip");
    zip_fixture(&bad_img_db, &bad_img_zip);
    assert_eq!(db.import_backup_zip(&bad_img_zip).unwrap_err().code, "INVALID_BACKUP");
}

#[test]
fn update_variable_description_surfaces_in_bindings_and_assembly() {
    let dir = TestDir::new();
    let db = Database::open(&dir.path().join("tmanual.db")).unwrap();
    let node = create(&db, None, "3.1 规格表");
    let frag = db
        .save_fragment(
            node.id,
            br"{\rtf1\ansi\pard Model TE654N power 43.35\par}",
            None,
            vec!["Rich Text Format".into()],
            vec![],
        )
        .unwrap()
        .fragment;
    let var = db
        .upsert_variable(UpsertVariableInput {
            id: None,
            key: "pto_power".into(),
            label: "43.35".into(),
            default_value: "43.35".into(),
            category: "机型参数".into(),
            description: String::new(),
        })
        .unwrap();
    db.create_binding(CreateBindingInput {
        expected_content_hash: None, new_variable: None,
        fragment_id: frag.id,
        variable_id: Some(var.id),
        mode: BindingMode::GlobalText,
        source_text: "43.35".into(),
        scope: BindingScope::All,
        segment_id: None,
        char_start: None,
        char_end: None,
    })
    .unwrap();

    let updated = db
        .update_variable_description(var.id, "  动力输出轴最大功率 (kW)  ".into())
        .unwrap();
    assert_eq!(updated.description, "动力输出轴最大功率 (kW)");
    assert_eq!(updated.key, "pto_power");
    assert_eq!(updated.label, "43.35");

    let detail = db.get_fragment(node.id).unwrap().unwrap();
    assert_eq!(detail.bindings.len(), 1);
    assert_eq!(detail.bindings[0].variable_description, "动力输出轴最大功率 (kW)");

    let assembly = db.preview_manual_assembly(&[node.id], None, None).unwrap();
    assert_eq!(assembly.variables.len(), 1);
    assert_eq!(assembly.variables[0].description, "动力输出轴最大功率 (kW)");
}

#[test]
fn language_presets_and_custom_edits_enforce_deletion_rules() {
    let dir = TestDir::new();
    let path = dir.path().join("languages.db");
    let db = Database::open(&path).unwrap();
    let presets = db.list_languages().unwrap();
    assert_eq!(presets.iter().map(|l| l.code.as_str()).collect::<Vec<_>>(), ["zh", "en", "fr", "ru", "es", "pt"]);
    assert_eq!(presets[0].name, "中文");
    assert!(presets[0].is_default && presets.iter().all(|l| l.is_builtin));
    let upsert = |code: &str, name: &str, label: Option<&str>, order| db.upsert_language(UpsertLanguageInput {
        code: code.into(), name: name.into(), short_label: label.map(str::to_owned), sort_order: order,
    });
    for code in ["", "_de", "de de", "de/ch", "é", "abcdefghijklmnopq"] {
        assert!(upsert(code, "German", None, None).is_err());
    }
    assert!(upsert("de", " ", None, None).is_err());
    let german = upsert(" DE ", " Deutsch ", Some(" "), None).unwrap().pop().unwrap();
    assert_eq!((german.code.as_str(), german.name.as_str(), german.short_label.as_str(), german.sort_order),
        ("de", "Deutsch", "De", 6));
    assert!(!german.is_default && !german.is_builtin);
    let languages = upsert("de", "German", Some(" DE "), Some(-2)).unwrap();
    assert_eq!((languages[0].name.as_str(), languages[0].short_label.as_str()), ("German", "DE"));
    assert_eq!(upsert("de", "Deutsch", None, None).unwrap()[0].sort_order, -2);
    assert_eq!(db.delete_language(" ZH ").unwrap_err().message, "默认语种不可删除");
    let node = create(&db, None, "Chapter");
    assert!(db.save_fragment_for_lang(node.id, Some("it"), br"{\rtf1 Text}", None, vec![], vec![]).is_err());
    db.save_fragment_for_lang(node.id, Some("de"), br"{\rtf1 Text}", None, vec![], vec![]).unwrap();
    assert_eq!(db.list_languages().unwrap()[0].fragment_count, 1);
    assert_eq!(db.delete_language("de").unwrap_err().message, "该语种下仍有 1 个章节内容，请先删除对应内容后再移除语种");
    db.delete_fragment_for_lang(node.id, Some("de")).unwrap();
    assert_eq!(db.delete_language(" DE ").unwrap().len(), 6);
    db.delete_language("fr").unwrap();
    drop(db);
    let db = Database::open(&path).unwrap();
    assert!(!db.list_languages().unwrap().iter().any(|l| l.code == "fr"));
}

#[test]
fn multilingual_fragments_isolate_bindings_and_share_chapter_images() {
    let dir = TestDir::new();
    let db = Database::open(&dir.path().join("library.db")).unwrap();
    let node = create(&db, None, "Chapter");
    let image = b"\x89PNG\r\n\x1a\nfixture";
    db.add_parallel_image(node.id, "image/png", None, None, image.to_vec(), "shared").unwrap();
    let hash = hex::encode(Sha256::digest(image));
    let zh_rtf = br"{\rtf1 MODEL zh}";
    let zh = db.save_fragment(node.id, zh_rtf, Some(HtmlPreview {
        html: format!(r#"<img src="tmanual-asset://{hash}">"#),
        assets: vec![PreviewAsset { hash, mime: "image/png".into(), data: image.to_vec() }],
    }), vec![], vec![]).unwrap().fragment;
    let en = db.save_fragment_for_lang(node.id, Some(" EN "), br"{\rtf1 OTHER en}", None, vec![], vec![]).unwrap().fragment;
    let ru = db.save_fragment_for_lang(node.id, Some("ru"), br"{\rtf1 MODEL ru}", None, vec![], vec![]).unwrap().fragment;
    assert_eq!((zh.lang.as_str(), en.lang.as_str(), ru.lang.as_str()), ("zh", "en", "ru"));

    let variable = variable(&db);
    for (id, text) in [(zh.id, "MODEL"), (en.id, "OTHER")] {
        db.create_binding(CreateBindingInput {
            expected_content_hash: None, new_variable: None,
            fragment_id: id, variable_id: Some(variable.id), mode: BindingMode::ExactOccurrence,
            source_text: text.into(), scope: BindingScope::BodyOnly, segment_id: Some(0),
            char_start: Some(0), char_end: Some(5),
        }).unwrap();
    }
    let rule = db.create_binding(CreateBindingInput {
        expected_content_hash: None, new_variable: None,
        fragment_id: zh.id, variable_id: Some(variable.id), mode: BindingMode::GlobalText,
        source_text: "MODEL".into(), scope: BindingScope::BodyOnly, segment_id: None,
        char_start: None, char_end: None,
    }).unwrap().binding.id;
    db.set_fragment_binding_excluded(zh.id, rule, true).unwrap();
    let english = db.list_nodes_for_lang(Some("en")).unwrap().remove(0);
    assert_eq!(english.available_langs, ["zh", "en", "ru"]);
    assert_eq!(english.plain_preview, "OTHER en");
    assert_eq!(english.local_binding_count, 1);
    assert_eq!(english.parallel_image_count, 1);
    assert_eq!(db.list_nodes().unwrap()[0].plain_preview, "MODEL zh");
    let french = db.list_nodes_for_lang(Some("fr")).unwrap().remove(0);
    assert!(!french.has_fragment);
    assert_eq!(french.available_langs, english.available_langs);
    assert_eq!(french.parallel_image_count, 1);
    assert!(db.locate_variable_matches_for_lang(node.id, Some("en"), None, Some(rule)).unwrap().is_empty());

    let duplicated = db.duplicate_node(node.id, false).unwrap();
    let clone = duplicated.iter().find(|entry| entry.id != node.id).unwrap();
    assert_eq!(clone.available_langs, english.available_langs);
    assert_eq!(clone.parallel_image_count, 1);
    let cloned_zh = db.get_fragment(clone.id).unwrap().unwrap();
    assert_eq!(cloned_zh.preview_html, zh.preview_html);
    assert!(cloned_zh.bindings.iter().any(|b| b.id == rule && b.excluded_in_fragment));
    let cloned_en = db.get_fragment_for_lang(clone.id, Some("en")).unwrap().unwrap();
    assert!(cloned_en.bindings.iter().any(|b| b.fragment_id == Some(cloned_en.id) && b.source_text == "OTHER"));
    let cloned_ru = db.get_fragment_for_lang(clone.id, Some("ru")).unwrap().unwrap();
    assert!(cloned_ru.bindings.iter().any(|b| b.id == rule && !b.excluded_in_fragment));

    let copy = |from, to| db.copy_fragment_to_lang(node.id, from, to, |_, raw| {
        std::sync::Arc::new(crate::rtf::extract_pictures(raw))
    });
    assert!(copy("zh", " ZH ").is_err());
    assert!(copy("es", "fr").is_err());
    let fr = copy("zh", "fr").unwrap();
    assert_eq!(db.raw_fragment_for_lang(node.id, Some("fr")).unwrap(), zh_rtf);
    assert_eq!(fr.preview_html, zh.preview_html);
    assert_eq!(fr.bindings.len(), 1);
    assert_eq!(fr.bindings[0].id, rule);
    assert!(!fr.bindings[0].excluded_in_fragment);
    let matches = db.find_nodes_by_fragment_hashes(std::slice::from_ref(&zh.content_hash)).unwrap();
    assert_eq!(matches[&zh.content_hash].iter().map(|m| m.node_id).collect::<Vec<_>>(), [node.id, clone.id]);

    let overwritten = copy("zh", "en").unwrap();
    assert_eq!(overwritten.id, en.id);
    assert!(overwritten.bindings.iter().any(|b| b.fragment_id == Some(en.id) && b.stale));
    assert!(db.set_fragment_global_decoupled_for_lang(node.id, Some("en"), true, |_, raw| {
        std::sync::Arc::new(crate::rtf::extract_pictures(raw))
    }).unwrap().global_decoupled);
    db.delete_fragment_for_lang(node.id, Some("en")).unwrap();
    assert!(db.get_fragment_for_lang(node.id, Some("en")).unwrap().is_none());
    assert!(!db.get_fragment(node.id).unwrap().unwrap().global_decoupled);
    assert!(db.get_fragment_for_lang(clone.id, Some("en")).unwrap().is_some());
    assert_eq!(db.list_nodes().unwrap()[0].available_langs, ["zh", "fr", "ru"]);
}

#[test]
fn legacy_fragment_ids_and_relationships_survive_open_and_backup_import() {
    let dir = TestDir::new();
    let path = dir.path().join("legacy.db");
    let legacy_zip = dir.path().join("legacy.zip");
    let multilingual_zip = dir.path().join("multilingual.zip");
    let raw = br"{\rtf1 MODEL}";
    {
        let conn = open_connection(&path).unwrap();
        conn.execute_batch(&legacy_schema()).unwrap();
        conn.execute_batch(fragments::GLOBAL_BINDINGS_SCHEMA).unwrap();
        conn.execute_batch(
            "PRAGMA user_version = 2;
             INSERT INTO nodes(id, title, created_at, updated_at) VALUES (3, 'Chapter', 'created', 'updated');
             INSERT INTO variable_defs(id, key, label, created_at, updated_at) VALUES (7, 'model', 'Model', 'a', 'b');",
        ).unwrap();
        conn.execute(
            "INSERT INTO fragments(id, node_id, raw_rtf, content_hash, parser_version, plain_text, preview_html,
                                  rtf_meta_json, created_at, updated_at, global_decoupled)
             VALUES (42, 3, ?1, ?2, ?3, 'MODEL', '<p>Model</p>', '{\"editable\":true}', 'a', 'b', 1)",
            params![raw, hex::encode(Sha256::digest(raw)), PARSER_VERSION],
        ).unwrap();
        conn.execute_batch(
            "INSERT INTO preview_assets VALUES ('asset', 'image/png', x'00', 'a');
             INSERT INTO fragment_assets VALUES (42, 'asset');
             INSERT INTO variable_bindings VALUES (9, 42, 7, 'exact_occurrence', 'MODEL', 'body_only', NULL, 'a');
             INSERT INTO variable_bindings VALUES (10, NULL, 7, 'global_text', 'MODEL', 'body_only', NULL, 'a');
             INSERT INTO fragment_global_exclusions VALUES (42, 10, 'a');
             INSERT INTO fragment_global_matches VALUES (42, 10, 1);
             UPDATE sqlite_sequence SET seq = 100 WHERE name = 'fragments';",
        ).unwrap();
    }
    zip_fixture(&path, &legacy_zip);
    let verify = |db: &Database| {
        let fragment = db.get_fragment(3).unwrap().unwrap();
        assert_eq!((fragment.id, fragment.lang.as_str(), fragment.global_decoupled), (42, "zh", true));
        assert_eq!(db.raw_fragment(3).unwrap(), raw);
        let conn = db.connection().unwrap();
        for sql in [
            "SELECT 1 FROM variable_bindings WHERE id = 9 AND fragment_id = 42",
            "SELECT 1 FROM fragment_global_exclusions WHERE fragment_id = 42 AND binding_id = 10",
            "SELECT 1 FROM fragment_global_matches WHERE fragment_id = 42 AND binding_id = 10 AND match_count = 1",
            "SELECT 1 FROM fragment_assets WHERE fragment_id = 42 AND asset_hash = 'asset'",
        ] {
            assert!(conn.prepare(sql).unwrap().exists([]).unwrap(), "{sql}");
        }
        assert_eq!(pragma(db, "foreign_keys"), 1);
        assert!(!conn.prepare("PRAGMA foreign_key_check").unwrap().exists([]).unwrap());
    };
    let opened = Database::open(&path).unwrap();
    verify(&opened);
    let mut restored = Database::open(&dir.path().join("restored.db")).unwrap();
    restored.import_backup_zip(&legacy_zip).unwrap();
    verify(&restored);
    let en = restored.save_fragment_for_lang(3, Some("en"), br"{\rtf1 English}", None, vec![], vec![]).unwrap().fragment;
    assert!(en.id > 100);
    // Imported multilingual databases can have fragments whose language metadata is absent.
    restored.connection().unwrap().execute("UPDATE fragments SET lang = 'de' WHERE id = ?1", [en.id]).unwrap();
    restored.export_backup_zip(&multilingual_zip).unwrap();
    let mut round_trip = Database::open(&dir.path().join("round_trip.db")).unwrap();
    round_trip.import_backup_zip(&multilingual_zip).unwrap();
    verify(&round_trip);
    assert_eq!(round_trip.get_fragment_for_lang(3, Some("de")).unwrap().unwrap().id, en.id);
    let german = round_trip.list_languages().unwrap().pop().unwrap();
    assert_eq!((german.code.as_str(), german.fragment_count), ("de", 1));
}

#[test]
fn assembly_language_selection_reports_missing_and_used_fallbacks_in_requested_order() {
    let dir = TestDir::new();
    let db = Database::open(&dir.path().join("assembly.db")).unwrap();
    let fallback = create(&db, None, "Default");
    let english = create(&db, None, "English");
    db.update_node(UpdateNodeInput {
        id: english.id, layout_columns: Some(2), title: None, kind: None, condition_note: None, tags: None,
    
        platform_id: None,
    }).unwrap();
    let missing = create(&db, None, "Empty");
    db.save_fragment(fallback.id, br"{\rtf1 Default content}", None, vec![], vec![]).unwrap();
    db.save_fragment(english.id, br"{\rtf1 Other content}", None, vec![], vec![]).unwrap();
    db.save_fragment_for_lang(english.id, Some("en"), br"{\rtf1 English content}", None, vec![], vec![]).unwrap();
    let ids = [fallback.id, missing.id, english.id, fallback.id];
    let preview = db.preview_manual_assembly_for_lang(&ids, Some(" EN "), false, None, None).unwrap();
    assert_eq!(preview.lang, "en");
    assert_eq!(preview.missing_lang_node_ids, [fallback.id, missing.id]);
    assert!(preview.fallback_node_ids.is_empty());
    assert_eq!(preview.chapters.iter().map(|c| c.node_id).collect::<Vec<_>>(), [english.id]);
    let preview = db.preview_manual_assembly_for_lang(&ids, Some("en"), true, None, None).unwrap();
    assert_eq!(preview.missing_lang_node_ids, [fallback.id, missing.id]);
    assert_eq!(preview.fallback_node_ids, [fallback.id]);
    assert_eq!(preview.chapters.iter().map(|c| c.node_id).collect::<Vec<_>>(), [fallback.id, english.id]);
    assert_eq!(preview.chapters.iter().map(|c| c.layout_columns).collect::<Vec<_>>(), [1, 2]);
    for (enabled, expected) in [(false, vec!["English content"]), (true, vec!["Default content", "English content"])] {
        let rendered = db.render_manual_assembly_for_lang(&ids, Some("en"), enabled, None, None, false).unwrap();
        assert_eq!(rendered.ensure_complete().unwrap_err().code, "ASSEMBLY_CHANGED");
        assert_eq!(rendered.lang, "en");
        assert_eq!(rendered.missing_lang_node_ids, [fallback.id, missing.id]);
        assert_eq!(rendered.fallback_node_ids, if enabled { vec![fallback.id] } else { vec![] });
        assert_eq!(rendered.chapters.iter().map(|chapter| crate::rtf::parse(&chapter.rtf).plain_text()).collect::<Vec<_>>(), expected);
        assert_eq!(rendered.chapters.iter().map(|c| c.layout_columns).collect::<Vec<_>>(),
            if enabled { vec![1, 2] } else { vec![2] });
    }
}

#[test]
fn platform_crud_reorder_cross_platform_moves_and_safe_delete() {
    let dir = TestDir::new();
    let db = Database::open(&dir.path().join("platforms.db")).unwrap();
    let initial = db.list_platforms().unwrap();
    assert_eq!(initial.len(), 1);
    assert_eq!(initial[0].name, "默认平台");
    assert!(initial[0].is_default);
    let default_id = initial[0].id;

    // Cannot delete last remaining platform
    assert!(db.delete_platform(DeletePlatformInput {
        id: default_id,
        migrate_to_platform_id: None,
        delete_nodes: true,
    }).is_err());

    // Create two custom parallel platforms
    let te = db.create_platform(CreatePlatformInput {
        name: "TE系列平台".into(),
        code: Some("TE".into()),
        description: Some("出口主力平台".into()),
        color: Some("violet".into()),
        is_default: Some(false),
    }).unwrap();
    let tb = db.create_platform(CreatePlatformInput {
        name: "TB系列平台".into(),
        code: Some("TB".into()),
        description: None,
        color: Some("emerald".into()),
        is_default: Some(false),
    }).unwrap();

    // Duplicate name and invalid color rejected
    assert!(db.create_platform(CreatePlatformInput {
        name: "TE系列平台".into(),
        code: None,
        description: None,
        color: None,
        is_default: None,
    }).is_err());
    assert!(db.create_platform(CreatePlatformInput {
        name: "BadColor".into(),
        code: None,
        description: None,
        color: Some("neon-pink".into()),
        is_default: None,
    }).is_err());

    // Reorder platforms
    let reordered = db.reorder_platforms(ReorderPlatformsInput {
        platform_ids: vec![tb.id, default_id, te.id],
    }).unwrap();
    assert_eq!(reordered.iter().map(|p| p.id).collect::<Vec<_>>(), vec![tb.id, default_id, te.id]);

    // Create chapters in separate parallel platforms and verify child inherits parent platform
    let def_root = db.create_node(CreateNodeInput {
        parent_id: None,
        platform_id: Some(default_id),
        kind: None,
        layout_columns: None,
        title: "前言".into(),
        condition_note: None,
        tags: None,
    }).unwrap();
    let te_root = db.create_node(CreateNodeInput {
        parent_id: None,
        platform_id: Some(te.id),
        kind: None,
        layout_columns: None,
        title: "一、安全操作".into(),
        condition_note: None,
        tags: None,
    }).unwrap();
    let te_child = db.create_node(CreateNodeInput {
        parent_id: Some(te_root.id),
        platform_id: None,
        kind: None,
        layout_columns: None,
        title: "1.1 启动前检查".into(),
        condition_note: None,
        tags: None,
    }).unwrap();
    assert_eq!(te_root.platform_id, te.id);
    assert_eq!(te_child.platform_id, te.id);
    // Reject explicit platform mismatch on child create
    assert!(db.create_node(CreateNodeInput {
        parent_id: Some(te_root.id),
        platform_id: Some(tb.id),
        kind: None,
        layout_columns: None,
        title: "Mismatch".into(),
        condition_note: None,
        tags: None,
    }).is_err());

    // Batch create into TB platform
    let batch = db.batch_create_nodes(BatchCreateNodesInput {
        parent_id: None,
        platform_id: Some(tb.id),
        items: vec![
            BatchCreateNodeItemInput { title: "TB章1".into(), depth: 0, kind: None, tags: None, condition_note: None },
            BatchCreateNodeItemInput { title: "TB节1.1".into(), depth: 1, kind: None, tags: None, condition_note: None },
        ],
    }).unwrap();
    assert_eq!(batch.created_count, 2);
    let nodes = db.list_nodes().unwrap();
    assert!(batch.created_node_ids.iter().all(|id| nodes.iter().find(|n| n.id == *id).unwrap().platform_id == tb.id));

    // Move TE subtree into TB platform via move_node
    let after_move = db.move_node(MoveNodeInput {
        id: te_root.id,
        new_parent_id: None,
        new_platform_id: Some(tb.id),
        new_sort_order: 0,
    }).unwrap();
    assert_eq!(after_move.iter().find(|n| n.id == te_root.id).unwrap().platform_id, tb.id);
    assert_eq!(after_move.iter().find(|n| n.id == te_child.id).unwrap().platform_id, tb.id);
    assert_eq!(after_move.iter().find(|n| n.id == te_root.id).unwrap().sort_order, 0);

    // Switch root platform via update_node back to TE (updates child too)
    let updated = db.update_node(UpdateNodeInput {
        id: te_root.id,
        platform_id: Some(te.id),
        kind: None,
        layout_columns: None,
        title: None,
        condition_note: None,
        tags: None,
    }).unwrap();
    assert_eq!(updated.platform_id, te.id);
    assert_eq!(db.list_nodes().unwrap().iter().find(|n| n.id == te_child.id).unwrap().platform_id, te.id);

    // Non-empty platform delete without strategy must fail
    assert!(db.delete_platform(DeletePlatformInput {
        id: te.id,
        migrate_to_platform_id: None,
        delete_nodes: false,
    }).is_err());

    // Delete TE with migration to default platform
    let after_migrate = db.delete_platform(DeletePlatformInput {
        id: te.id,
        migrate_to_platform_id: Some(default_id),
        delete_nodes: false,
    }).unwrap();
    assert!(!after_migrate.iter().any(|p| p.id == te.id));
    let migrated_nodes = db.list_nodes().unwrap();
    assert_eq!(migrated_nodes.iter().find(|n| n.id == te_root.id).unwrap().platform_id, default_id);
    assert_eq!(migrated_nodes.iter().find(|n| n.id == te_child.id).unwrap().platform_id, default_id);
    assert_eq!(migrated_nodes.iter().find(|n| n.id == def_root.id).unwrap().sort_order, 0);
    assert_eq!(migrated_nodes.iter().find(|n| n.id == te_root.id).unwrap().sort_order, 1);

    // Backup round-trip preserves multiple platforms
    let backup_path = dir.path().join("platforms-backup.zip");
    db.export_backup_zip(&backup_path).unwrap();
    let mut restored = Database::open(&dir.path().join("restored.db")).unwrap();
    restored.import_backup_zip(&backup_path).unwrap();
    assert_eq!(restored.list_platforms().unwrap().len(), 2);

    // Delete TB with cascade delete_nodes cleans up TB chapters
    let remaining = db.delete_platform(DeletePlatformInput {
        id: tb.id,
        migrate_to_platform_id: None,
        delete_nodes: true,
    }).unwrap();
    assert_eq!(remaining.len(), 1);
    assert!(db.list_nodes().unwrap().iter().all(|n| n.platform_id == default_id));
}

#[test]
fn legacy_database_without_platforms_migrates_idempotently() {
    let dir = TestDir::new();
    let db_path = dir.path().join("legacy-no-platform.db");
    {
        let db = Database::open(&db_path).unwrap();
        create(&db, None, "Legacy Root");
    }
    {
        let conn = rusqlite::Connection::open(&db_path).unwrap();
        conn.execute_batch(
            "PRAGMA foreign_keys = OFF;
             DROP INDEX IF EXISTS idx_nodes_platform_parent_sort;
             ALTER TABLE nodes DROP COLUMN platform_id;
             DROP TABLE platforms;",
        ).unwrap();
    }
    let reopened = Database::open(&db_path).unwrap();
    let platforms = reopened.list_platforms().unwrap();
    assert_eq!(platforms.len(), 1);
    assert_eq!(platforms[0].name, "默认平台");
    assert_eq!(platforms[0].node_count, 1);
    let nodes = reopened.list_nodes().unwrap();
    assert_eq!(nodes[0].platform_id, platforms[0].id);
}
