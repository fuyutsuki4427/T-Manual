use super::*;

#[test]
fn equal_length_damage_blocks_read_and_restore_before_swap() {
    let dir = TestDir::new();
    let live = dir.path().join("library.db");
    let incoming = dir.path().join("incoming.db");
    let previous = dir.path().join("library.db.bak");
    let zip = dir.path().join("incoming.zip");
    let mut db = Database::open(&live).unwrap();
    let original = create(&db, None, "keep");
    fs::write(&previous, b"earlier backup").unwrap();
    let damaged = Database::open(&incoming).unwrap();
    let chapter = create(&damaged, None, "incoming");
    save_test_fragment(&damaged, chapter.id, br"{\rtf1 540}");
    damaged
        .connection()
        .unwrap()
        .execute(
            "UPDATE rtf_blobs SET encoding='raw', data=?1",
            [br"{\rtf1 840}".as_slice()],
        )
        .unwrap();
    let read = damaged.raw_fragment(chapter.id);
    let last_good = dir.path().join("last-good.zip");
    fs::write(&last_good, b"previous export").unwrap();
    assert!(damaged.export_backup_zip(&last_good).is_err());
    assert_eq!(fs::read(last_good).unwrap(), b"previous export");
    drop(damaged);
    zip_fixture(&incoming, &zip);

    assert_eq!(
        db.import_backup_zip(&zip).unwrap_err().code,
        "INVALID_BACKUP"
    );
    assert_eq!(db.node_title(original.id).unwrap(), "keep");
    assert_eq!(fs::read(previous).unwrap(), b"earlier backup");
    assert!(read.is_err());
}

#[test]
fn failed_upgrade_rolls_back_schema_and_preserves_inline_bytes() {
    let dir = TestDir::new();
    let path = dir.path().join("legacy.db");
    let raw = br"{\rtf1 Legacy}";
    let conn = open_connection(&path).unwrap();
    conn.execute_batch(&legacy_schema()).unwrap();
    conn.execute_batch(
        "INSERT INTO nodes(id,title,created_at,updated_at) VALUES (1,'Legacy','c','u');",
    )
    .unwrap();
    conn.execute(
        "INSERT INTO fragments(node_id,raw_rtf,content_hash,parser_version,plain_text,
                               rtf_meta_json,created_at,updated_at)
         VALUES(1,?1,?2,1,'Legacy','invalid json','c','u')",
        params![raw, hex::encode(Sha256::digest(raw))],
    )
    .unwrap();
    drop(conn);
    assert!(Database::open(&path).is_err());
    let conn = open_connection(&path).unwrap();
    let bytes: Vec<u8> = conn
        .query_row("SELECT raw_rtf FROM fragments", [], |r| r.get(0))
        .unwrap();
    assert_eq!(bytes, raw);
    assert!(!conn
        .prepare("SELECT 1 FROM pragma_table_info('nodes') WHERE name='platform_id'")
        .unwrap()
        .exists([])
        .unwrap());
    conn.execute(
        "UPDATE fragments SET rtf_meta_json='{\"editable\":true}'",
        [],
    )
    .unwrap();
    drop(conn);
    let db = Database::open(&path).unwrap();
    assert_eq!(db.raw_fragment(1).unwrap(), raw);
    assert_eq!(pragma(&db, "foreign_keys"), 1);
}

#[test]
fn future_or_workspace_schema_cannot_become_master() {
    let dir = TestDir::new();
    let mut db = Database::open(&dir.path().join("live.db")).unwrap();
    create(&db, None, "keep");
    for workspace in [true, false] {
        let path = dir.path().join(format!("incoming-{workspace}.db"));
        let zip = dir.path().join(format!("incoming-{workspace}.zip"));
        let candidate = Database::open(&path).unwrap();
        if workspace {
            candidate.ensure_preassembly_schema().unwrap();
        } else {
            candidate
                .connection()
                .unwrap()
                .pragma_update(None, "user_version", 999)
                .unwrap();
        }
        drop(candidate);
        zip_fixture(&path, &zip);
        assert_eq!(
            db.import_backup_zip(&zip).unwrap_err().code,
            "INVALID_BACKUP"
        );
        assert_eq!(db.list_nodes().unwrap()[0].title, "keep");
        assert!(!dir.path().join("live.db.bak").exists());
    }
}

#[test]
fn restore_keeps_each_snapshot_and_resets_the_scope_of_local_ids() {
    let dir = TestDir::new();
    let path = dir.path().join("live.db");
    let mut db = Database::open(&path).unwrap();
    let zip = dir.path().join("source.zip");
    db.export_backup_zip(&zip).unwrap();
    let mut key = db.master_key().unwrap();
    for title in ["first", "second"] {
        create(&db, None, title);
        let backup = db
            .import_backup_zip(&zip)
            .unwrap()
            .previous_db_path
            .unwrap();
        assert_eq!(
            Database::open(Path::new(&backup))
                .unwrap()
                .node_title(1)
                .unwrap(),
            title
        );
        let next = db.master_key().unwrap();
        assert_ne!(key, next);
        drop(db);
        db = Database::open(&path).unwrap();
        assert_eq!(db.master_key().unwrap(), next);
        key = next;
    }
    let first = Database::open(&dir.path().join("live.db.bak")).unwrap();
    assert_eq!(first.node_title(1).unwrap(), "first");
}

#[test]
fn occupied_destination_rolls_back_and_allows_retry() {
    let dir = TestDir::new();
    let path = dir.path().join("live.db");
    let mut db = Database::open(&path).unwrap();
    let zip = dir.path().join("source.zip");
    db.export_backup_zip(&zip).unwrap();
    create(&db, None, "survivor");
    db.connection()
        .unwrap()
        .busy_timeout(std::time::Duration::ZERO)
        .unwrap();
    let second = open_connection(&path).unwrap();
    second.execute_batch("BEGIN IMMEDIATE").unwrap();
    assert!(db.import_backup_zip(&zip).is_err());
    second.execute_batch("ROLLBACK").unwrap();
    assert_eq!(db.node_title(1).unwrap(), "survivor");
    db.import_backup_zip(&zip).unwrap();
    assert!(db.list_nodes().unwrap().is_empty());
}

#[test]
fn combined_binding_edits_are_atomic_and_guard_the_selected_source() {
    let dir = TestDir::new();
    let db = Database::open(&dir.path().join("live.db")).unwrap();
    let id = create(&db, None, "PTO").id;
    let original = save_test_fragment(&db, id, br"{\rtf1 540 rpm}");
    let create_input = |hash: &str, text: &str| {
        serde_json::from_value(serde_json::json!({
        "fragmentId": original.id, "expectedContentHash":hash, "variableId":null,
        "newVariable":{"key":"speed","label":"Speed","defaultValue":"1000","category":"PTO","description":""},
        "mode":"exact_occurrence", "scope":"all", "segmentId":0,
        "charStart":0, "charEnd":3, "sourceText":text
    })).unwrap()
    };
    assert!(db
        .create_binding(create_input(&original.content_hash, "bad"))
        .is_err());
    assert!(db.list_variables().unwrap().is_empty());
    let new = save_test_fragment(&db, id, br"{\rtf1 540 eco}");
    assert_eq!(
        db.create_binding(create_input(&original.content_hash, "540"))
            .unwrap_err()
            .code,
        "FRAGMENT_CHANGED"
    );
    assert!(db.list_variables().unwrap().is_empty());
    let binding = db
        .create_binding(create_input(&new.content_hash, "540"))
        .unwrap()
        .binding;
    let edit = |end: usize| {
        serde_json::from_value(serde_json::json!({
        "bindingId":binding.id, "fragmentId":new.id, "expectedContentHash":new.content_hash,
        "variableUpdate":{"id":binding.variable_id,"key":"speed","label":"Updated","defaultValue":"700","category":"PTO","description":""},
        "segmentId":0,"charStart":0,"charEnd":end
    })).unwrap()
    };
    assert!(db.update_binding(edit(300)).is_err());
    assert_eq!(db.list_variables().unwrap()[0].label, "Speed");
    db.update_binding(edit(3)).unwrap();
    assert_eq!(db.list_variables().unwrap()[0].label, "Updated");
    assert_eq!(
        db.render_fragment(id, None, None, false)
            .unwrap()
            .preview
            .segment_previews[0]
            .rendered_text,
        "700 eco"
    );
}

#[test]
fn uneditable_chapter_makes_the_whole_preview_fail_even_without_bindings() {
    let dir = TestDir::new();
    let db = Database::open(&dir.path().join("live.db")).unwrap();
    let id = create(&db, None, "damaged").id;
    save_test_fragment(&db, id, br"{\rtf1 unfinished");
    let preview = db.preview_manual_assembly(&[id], None, None).unwrap();
    assert!(!preview.ok);
    assert!(!preview.chapters[0].ok);
    assert!(db.render_manual_assembly(&[id], None, None, true).is_err());
}

#[test]
fn corrupt_preview_is_discardable_but_the_original_remains_usable() {
    let dir = TestDir::new();
    let db = Database::open(&dir.path().join("live.db")).unwrap();
    let id = create(&db, None, "preview").id;
    let raw = br"{\rtf1 PTO}";
    let data = vec![1u8; 64];
    let hash = hex::encode(Sha256::digest(&data));
    db.save_fragment(
        id,
        raw,
        Some(HtmlPreview {
            html: format!("<img src=\"tmanual-asset://{hash}\">"),
            assets: vec![PreviewAsset {
                hash,
                mime: "image/png".into(),
                data,
            }],
        }),
        vec![],
        vec![],
    )
    .unwrap();
    db.connection()
        .unwrap()
        .execute("UPDATE preview_assets SET data=x'00544D4431FF'", [])
        .unwrap();
    let detail = db.get_fragment(id).unwrap().unwrap();
    assert!(detail.preview_html.is_none());
    assert!(detail.rtf_meta.editable);
    assert!(detail
        .rtf_meta
        .parse_warnings
        .iter()
        .any(|w| w.contains("预览")));
    assert_eq!(
        db.render_fragment(id, None, None, true)
            .unwrap()
            .into_copy(false)
            .unwrap()
            .0,
        raw
    );
}

#[test]
fn separate_preset_edits_do_not_replace_unrelated_parameters() {
    let dir = TestDir::new();
    let db = Database::open(&dir.path().join("live.db")).unwrap();
    let a = variable(&db).id.to_string();
    let b = assembly_variable(&db, "speed", "Speed", "PTO")
        .id
        .to_string();
    let id = db.create_preset("Model".into(), None, None).unwrap().id;
    db.patch_preset_values(id, VariableValues::from([(a.clone(), "X".into())]))
        .unwrap();
    db.patch_preset_values(id, VariableValues::from([(b.clone(), "540".into())]))
        .unwrap();
    let values = &db.list_presets().unwrap()[0].values;
    assert_eq!(values[&a], "X");
    assert_eq!(values[&b], "540");
    assert!(db
        .patch_preset_values(
            id,
            VariableValues::from([(a.clone(), "Y".into()), ("-99".into(), "bad".into())])
        )
        .is_err());
    assert_eq!(db.list_presets().unwrap()[0].values, *values);
}

#[test]
fn old_match_cache_is_rebuilt_without_invalidating_compatible_exact_anchors() {
    let dir = TestDir::new();
    let path = dir.path().join("old.db");
    let db = Database::open(&path).unwrap();
    let id = create(&db, None, "chapter").id;
    let fragment = save_test_fragment(&db, id, br"{\rtf1 A{\pict\bin3 abc}100 A100}");
    let var = variable(&db);
    db.create_binding(global_input(fragment.id, var.id, "A100"))
        .unwrap();
    let conn = db.connection().unwrap();
    conn.execute("UPDATE fragment_global_matches SET match_count=2", [])
        .unwrap();
    conn.execute_batch("DROP TABLE IF EXISTS library_state")
        .unwrap();
    drop(db);
    let db = Database::open(&path).unwrap();
    assert_eq!(db.list_nodes().unwrap()[0].global_affected_count, 1);
    assert_eq!(
        db.render_fragment(id, None, None, false)
            .unwrap()
            .preview
            .replaced_count,
        1
    );
}

#[test]
fn reopening_a_disconnected_chapter_cycle_fails_before_any_recursive_mutation() {
    let dir = TestDir::new();
    let path = dir.path().join("cycle.db");
    let db = Database::open(&path).unwrap();
    let root = create(&db, None, "parent");
    let child = create(&db, Some(root.id), "child");
    db.connection()
        .unwrap()
        .execute(
            "UPDATE nodes SET parent_id=?1 WHERE id=?2",
            [child.id, root.id],
        )
        .unwrap();
    drop(db);
    assert!(matches!(Database::open(&path), Err(err) if err.code == "NODE_CYCLE"));
    let conn = open_connection(&path).unwrap();
    assert_eq!(
        conn.query_row("SELECT count(*) FROM nodes", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        2
    );
}

#[test]
fn restoring_a_library_does_not_reuse_the_sender_draft_from_the_previous_library() {
    use crate::commands::AppState;
    let dir = TestDir::new();
    let path = dir.path().join("master.db");
    let archive = dir.path().join("master.zip");
    let db = Database::open(&path).unwrap();
    let chapter = create(&db, None, "original");
    db.export_backup_zip(&archive).unwrap();
    let state = AppState::from_master(db);
    state
        .save_pm_preassembly_draft(PmPreassemblyDraft {
            title: "first".into(),
            selected_node_ids: vec![chapter.id],
            active_preset_id: None,
            overrides: VariableValues::new(),
            notes: vec![],
            updated_at: String::new(),
        })
        .unwrap();
    drop(state);
    let old = dir.path().join("preassemblies").join("pm_draft.json");
    let bytes = fs::read(&old).unwrap();
    let mut db = Database::open(&path).unwrap();
    db.import_backup_zip(&archive).unwrap();
    let restored = AppState::from_master(db);
    assert!(restored.load_pm_preassembly_draft().unwrap().is_none());
    restored
        .save_pm_preassembly_draft(PmPreassemblyDraft {
            title: "second".into(),
            selected_node_ids: vec![chapter.id],
            active_preset_id: None,
            overrides: VariableValues::new(),
            notes: vec![],
            updated_at: String::new(),
        })
        .unwrap();
    assert_eq!(
        restored.load_pm_preassembly_draft().unwrap().unwrap().title,
        "second"
    );
    assert_eq!(fs::read(old).unwrap(), bytes);
}
