use super::*;
use crate::models::*;
use crate::rtf::PARSER_VERSION;
use rusqlite::params;

pub struct TestDir(backup::Scratch, PathBuf);

impl TestDir {
    pub fn new() -> Self {
        let scratch = backup::Scratch::new(&std::env::temp_dir()).unwrap();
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
        parent_id, title: title.into(), condition_note: None, tags: None,
    }).unwrap()
}

fn variable(db: &Database) -> VariableDefDto {
    db.upsert_variable(UpsertVariableInput {
        id: None, key: "model".into(), label: "机型".into(), default_value: "default".into(),
        category: "通用".into(), description: String::new(),
    }).unwrap()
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
    }).unwrap_err();
    assert_eq!(error.code, "NODE_CYCLE");
    let updated = db.update_node(UpdateNodeInput {
        id: child.id, title: Some("Updated".into()), condition_note: Some("condition".into()),
        tags: Some(vec!["tag".into()]),
    }).unwrap();
    assert_eq!(updated.tags, ["tag"]);
    let reordered = db.move_node(MoveNodeInput { id: other.id, new_parent_id: None, new_sort_order: 0 }).unwrap();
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
fn recapture_flags_exact_binding_until_explicit_rebind_and_preset_precedence() {
    let dir = TestDir::new();
    let db = Database::open(&dir.path().join("tmanual.db")).unwrap();
    let node = create(&db, None, "Section");
    let variable = variable(&db);
    let capture = |raw: &[u8]| db.save_fragment(node.id, raw, None, vec![], vec![]).unwrap();
    let first = capture(br"{\rtf1 A100}");
    let binding = db.create_binding(CreateBindingInput {
        fragment_id: first.fragment.id, variable_id: variable.id, mode: BindingMode::ExactOccurrence,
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
    let rebound = db.rebind_stale_binding(binding.id, 0, 0, 4).unwrap();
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
    let malformed_raw = br"{\rtf1 missing root close";
    db.save_fragment(malformed.id, malformed_raw, None, vec![], vec![]).unwrap();
    db.connection().unwrap().execute(
        "UPDATE fragments SET rtf_meta_json = ?1, plain_text = 'old text', parser_version = 0",
        [r#"{"editable":false}"#],
    ).unwrap();
    db.export_backup_zip(&backup).unwrap();
    drop(db);

    let check_metadata = |db: &Database| {
        let conn = db.connection().unwrap();
        let (meta, plain_text, version, stored_raw, hash, updated_at): (RtfMeta, String, i64, Vec<u8>, String, String) =
            conn.query_row(
                "SELECT rtf_meta_json, plain_text, parser_version, raw_rtf, content_hash, updated_at
                 FROM fragments WHERE id = ?1",
                [fragment.id],
                |row| Ok((json_column(row, 0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?, row.get(5)?)),
            ).unwrap();
        assert!(meta.editable);
        assert!(meta.parse_warnings.is_empty());
        assert_eq!(plain_text, "A100");
        assert_eq!(version, PARSER_VERSION);
        assert_eq!(stored_raw, raw);
        assert_eq!(hash, fragment.content_hash);
        assert_eq!(updated_at, fragment.updated_at);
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
    {
        use std::io::Write;
        let mut zip = zip::ZipWriter::new(fs::File::create(&bad_zip).unwrap());
        zip.start_file("tmanual.db", zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(&fs::read(bad_db).unwrap()).unwrap();
        zip.finish().unwrap();
    }
    assert_eq!(db.import_backup_zip(&bad_zip).unwrap_err().code, "INVALID_BACKUP");
    assert_eq!(db.list_nodes().unwrap()[0].title, "Snapshot");
    assert_eq!(previous.list_nodes().unwrap().len(), 2);
    let conn = db.connection().unwrap();
    assert_eq!(conn.query_row("PRAGMA journal_mode", [], |r| r.get::<_, String>(0)).unwrap(), "delete");
    for (pragma, value) in [("synchronous", 2), ("foreign_keys", 1), ("busy_timeout", 5000)] {
        assert_eq!(conn.query_row(&format!("PRAGMA {pragma}"), [], |r| r.get::<_, i64>(0)).unwrap(), value);
    }
}
