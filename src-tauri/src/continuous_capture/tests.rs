use super::heuristics::{classify_rtf_content, infer_heading_depth, recompute_sequence_depths, suggest_title};
use super::store::{CaptureStore, NewDraft};
use crate::clipboard::{image::CapturedImage, ClipboardCapture};
use crate::commands::AppState;
use crate::db::{Database, TestDir};
use crate::models::*;
use crate::rtf;
use std::collections::HashMap;

fn draft(text: &str) -> NewDraft {
    NewDraft::rtf(ClipboardCapture {
        rtf: format!(r"{{\rtf1\ansi {text}}}").into_bytes(),
        html: None,
        warnings: Vec::new(),
    })
}

fn image() -> NewDraft {
    let data = rtf::pictures::encode_bgra_png(1, 1, &[0, 0, 0, 255], true).unwrap();
    NewDraft::image(CapturedImage {
        mime: "image/png".into(),
        width: Some(1),
        height: Some(1),
        data,
    })
}

fn new_node(db: &Database, title: &str) -> i64 {
    db.create_node(CreateNodeInput {
        layout_columns: None,
        parent_id: None,
        kind: None,
        title: title.into(),
        condition_note: None,
        tags: None,
    
        platform_id: None,
    }).unwrap().id
}

#[test]
fn titles_and_heading_depths() {
    use CaptureContentKind::*;
    assert_eq!(suggest_title("\n   First\t line \r\nSecond", RtfText), "First line");
    assert_eq!(suggest_title(&"章".repeat(52), RtfText), "章".repeat(48));
    for (kind, title) in [
        (RtfText, "[未命名片段]"), (RtfTable, "[表格片段]"), (PureImage, "[纯图片]"),
        (RtfMixed, "[图文片段]"), (RtfImageOnly, "[图文片段]"),
    ] {
        assert_eq!(suggest_title(" \n", kind), title);
    }
    for (title, expected) in [
        ("第1章", 0), ("第一百二十三节", 1), ("一、范围", 0), ("1.", 0), ("1、", 0),
        ("1.1", 1), ("1.1.1", 2), ("1.1.1.1", 3), ("（一）", 1), ("(二)", 1),
        ("(1) ", 2), ("（12）范围", 2),
    ] {
        assert_eq!(infer_heading_depth(title), Some(expected), "{title}");
    }
    assert_eq!(infer_heading_depth("说明"), None);
    assert_eq!(recompute_sequence_depths(["说明", "2.1", "2.1.1", "未编号", "2.2", "2.2.1.1.1.1.1"]), [0, 0, 1, 1, 0, 4]);
}

#[test]
fn classifies_rtf_content() {
    use CaptureContentKind::*;
    let mut meta = rtf::parse(br"{\rtf1\ansi Text}").meta;
    assert_eq!(classify_rtf_content("Text", &meta), RtfText);
    meta.has_tables = true;
    assert_eq!(classify_rtf_content("", &meta), RtfTable);
    meta.has_group_shapes = true;
    assert_eq!(classify_rtf_content("", &meta), RtfMixed);
    meta.has_tables = false;
    assert_eq!(classify_rtf_content("Text", &meta), RtfMixed);
    assert_eq!(classify_rtf_content(" \r\n", &meta), RtfImageOnly);
    meta.has_group_shapes = false;
    meta.has_shape_text = true;
    assert_eq!(classify_rtf_content("", &meta), RtfImageOnly);
    meta.has_shape_text = false;
    meta.has_pictures = true;
    assert_eq!(classify_rtf_content("", &meta), RtfImageOnly);
}

#[test]
fn staging_survives_reload_and_supports_edits() {
    let dir = TestDir::new();
    let path = dir.path().join("capture_staging.db");
    let rtf = draft("1.1 Intro");
    let png = image();
    let copy = draft("1.1 Intro");
    let (first, second, third) = (rtf.item.id.clone(), png.item.id.clone(), copy.item.id.clone());
    CaptureStore::open(&path).unwrap().insert(vec![rtf, png, copy]).unwrap();

    let store = CaptureStore::open(&path).unwrap();
    let items = store.list().unwrap();
    assert_eq!(items.len(), 3);
    assert_eq!(items[2].duplicate_in_session_of_id.as_deref(), Some(first.as_str()));
    assert_eq!(store.preview(&first).unwrap().plain_text, "1.1 Intro");
    assert!(store.preview(&second).unwrap().image_data_url.unwrap().starts_with("data:image/png;base64,"));
    store.batch_update(BatchUpdateCaptureItemsInput {
        ids: vec![first.clone(), second.clone(), first.clone()],
        depth_delta: Some(i64::MAX),
        set_depth: None,
        node_kind: Some(NodeKind::Parallel),
        target_mode: None,
        update_bind_target: None,
        bind_to_node_id: None,
        bind_target_key: None,
        bind_assignments: None,
        add_tags: Some(vec![" A ".into(), "A".into(), "B".into()]),
        remove_tags: Some(vec![" B ".into()]),
    }).unwrap();
    store.reorder(vec![third.clone(), second.clone(), first.clone()]).unwrap();
    let items = store.list().unwrap();
    assert_eq!(items[0].id, third);
    assert_eq!(items[2].duplicate_in_session_of_id.as_deref(), Some(third.as_str()));
    assert_eq!(items[2].tags, ["A"]);
    assert_eq!(items[2].depth, 4);
    assert_eq!(items[2].node_kind, NodeKind::Parallel);
    store.undo().unwrap();
    let items = store.list().unwrap();
    assert_eq!(items.iter().map(|item| &item.id).collect::<Vec<_>>(), [&second, &first]);
    assert!(items[1].duplicate_in_session_of_id.is_none());
    store.auto_infer().unwrap();
    assert_eq!(store.list().unwrap()[1].depth, 0);
    store.delete(&[first]).unwrap();
    assert_eq!(store.list().unwrap().len(), 1);
    store.clear().unwrap();
    assert!(store.list().unwrap().is_empty());
}

#[test]
fn library_duplicate_lookup_lists_all_matching_nodes_by_id() {
    let dir = TestDir::new();
    let db = Database::open(&dir.path().join("master.db")).unwrap();
    let first = new_node(&db, "first");
    let second = new_node(&db, "second");
    let sample = draft("Same text");
    for id in [second, first] {
        db.save_fragment(id, sample.content.raw_rtf.as_ref().unwrap(), None, Vec::new(), Vec::new()).unwrap();
    }
    let hash = sample.item.content_hash;
    let mut hashes: Vec<_> = (0..520).map(|index| format!("unknown-{index}")).collect();
    hashes.extend([hash.clone(), hash.clone()]);
    let matches = db.find_nodes_by_fragment_hashes(&hashes).unwrap();
    assert_eq!(matches.len(), 1);
    let nodes = &matches[&hash];
    assert_eq!(nodes.iter().map(|node| (node.node_id, node.title.as_str())).collect::<Vec<_>>(), [(first, "first"), (second, "second")]);
    assert!(db.find_nodes_by_fragment_hashes(&[]).unwrap().is_empty());
}

fn commit_fixture(preassembly: bool) {
    let dir = TestDir::new();
    let db = Database::open(&dir.path().join("master.db")).unwrap();
    let master_parent = new_node(&db, "Existing");
    let state = AppState::from_master(db);
    let target = if preassembly {
        let path = dir.path().join("capture-test.tmpre");
        state.export_preassembly_from_master(ExportPreassemblyFromMasterInput {
            title: "Capture test".into(),
            selected_node_ids: vec![master_parent],
            active_preset_id: None,
            overrides: HashMap::new(),
            notes: Vec::new(),
            target_path: path.to_string_lossy().into_owned(),
        }).unwrap();
        let summary = state.import_preassembly_package(&path, false).unwrap();
        WorkspaceTarget::Preassembly { id: summary.workspace_id }
    } else {
        WorkspaceTarget::Master
    };
    let existing = state.with_db_read(&target, |db| Ok(db.list_nodes()?[0].id)).unwrap();
    let store = CaptureStore::open(&state.capture.path).unwrap();
    let orphan = image();
    let mut root = draft("1. Root");
    root.item.node_kind = NodeKind::Parallel;
    let mut explicit = image();
    explicit.item.attach_to_node_id = Some(existing);
    let mut nested = draft("1.1 Nested");
    nested.item.node_kind = NodeKind::Parallel;
    let leaf = draft("1.1.1 Leaf");
    let implicit = image();
    let mut linked = image();
    linked.item.attach_to_item_id = Some(root.item.id.clone());
    linked.item.attach_to_node_id = Some(existing);
    let mut image_chapter = image();
    image_chapter.item.target_mode = CaptureItemTargetMode::Chapter;
    let mut discard = draft("Discard");
    discard.item.target_mode = CaptureItemTargetMode::Discard;
    let orphan_id = orphan.item.id.clone();
    store.insert(vec![orphan, root, explicit, nested, leaf, implicit, linked, image_chapter, discard]).unwrap();
    // Keep the manager's separate connection as the only staging reader during commit.
    drop(store);

    let result = state.capture.commit(None, &state, CommitCaptureSessionInput {
        review: None,
        lang: None,
        mode: CommitCaptureMode::CreateChildren,
        target: target.clone(),
        target_parent_id: None,
        target_node_id: None,
        item_ids: None,
        clear_committed: Some(true),
    
        target_platform_id: None,
    }).unwrap();
    let [root, nested, leaf, image_chapter] = result.created_node_ids.as_slice() else { panic!("expected four nodes") };
    let node = |id| result.nodes.iter().find(|node| node.id == id).unwrap();
    assert_eq!((node(*root).parent_id, node(*root).kind), (None, NodeKind::Normal));
    assert_eq!((node(*nested).parent_id, node(*nested).kind), (Some(*root), NodeKind::Parallel));
    assert_eq!(node(*leaf).parent_id, Some(*nested));
    assert!(node(*leaf).has_fragment);
    assert_eq!(node(existing).parallel_image_count, 1);
    assert_eq!(node(*root).parallel_image_count, 1);
    assert_eq!(node(*leaf).parallel_image_count, 1);
    assert_eq!(node(*image_chapter).parallel_image_count, 1);
    assert_eq!((result.attached_image_count, result.skipped_count), (4, 2));
    assert!(result.warnings.iter().any(|warning| warning.contains("普通章节")));
    assert!(result.warnings.iter().any(|warning| warning.contains("图片已保留")));
    assert_eq!(result.state.items.len(), 1);
    assert_eq!(result.state.items[0].id, orphan_id);

    let store = CaptureStore::open(&state.capture.path).unwrap();
    let mut chapter = draft("1. Other");
    chapter.item.node_kind = NodeKind::Parallel;
    let child = draft("1.1 Other child");
    let retained = vec![chapter.item.id.clone(), child.item.id.clone()];
    store.insert(vec![chapter, child]).unwrap();
    drop(store);
    let result = state.capture.commit(None, &state, CommitCaptureSessionInput {
        review: None,
        lang: Some("en".into()),
        mode: CommitCaptureMode::CreateChildren,
        target: target.clone(),
        target_parent_id: Some(existing),
        target_node_id: None,
        item_ids: Some(retained),
        clear_committed: Some(false),
    
        target_platform_id: None,
    }).unwrap();
    let [chapter, child] = result.created_node_ids.as_slice() else { panic!("expected two nodes") };
    let node = |id| result.nodes.iter().find(|node| node.id == id).unwrap();
    assert_eq!((node(*chapter).parent_id, node(*chapter).kind), (Some(existing), NodeKind::Parallel));
    assert_eq!(node(*child).parent_id, Some(*chapter));
    assert!(node(*child).has_fragment);
    assert_eq!(node(*child).available_langs, ["en"]);
    state.with_db_read(&target, |db| {
        assert!(db.get_fragment(*child)?.is_none());
        assert_eq!(db.get_fragment_for_lang(*child, Some("en"))?.unwrap().lang, "en");
        Ok(())
    }).unwrap();
    assert_eq!(result.state.items.len(), 3);
    assert_eq!(result.state.items[1].duplicate_in_library[0].node_id, *chapter);

    if preassembly {
        let pre = state.with_db_read(&target, |db| db.preassembly_state(false)).unwrap();
        assert!(result.nodes.iter().all(|node| pre.node_tasks.iter().any(|task| task.node_id == node.id)));
        assert!(pre.summary.has_unpackaged_changes);
        assert_eq!(state.with_db_read(&WorkspaceTarget::Master, Database::list_nodes).unwrap().len(), 1);
    }
}

#[test]
fn commits_to_master() {
    commit_fixture(false);
}

#[test]
fn commits_to_preassembly_with_node_tasks() {
    commit_fixture(true);
}

#[test]
fn a_failed_staging_clear_rolls_back_the_workspace_write() {
    let dir = TestDir::new();
    let db = Database::open(&dir.path().join("master.db")).unwrap();
    let state = AppState::from_master(db);
    let store = CaptureStore::open(&state.capture.path).unwrap();
    store.insert(vec![draft("First chapter"), draft("Second chapter")]).unwrap();
    drop(store);
    let conn = crate::db::open_connection(&state.capture.path).unwrap();
    conn.execute_batch(
        "CREATE TRIGGER reject_clear BEFORE DELETE ON capture_draft_items
         BEGIN SELECT RAISE(ABORT, 'test staging failure'); END;",
    ).unwrap();
    let commit = || state.capture.commit(None, &state, CommitCaptureSessionInput {
        review: None,
        lang: None,
        mode: CommitCaptureMode::CreateChildren,
        target: WorkspaceTarget::Master,
        target_parent_id: None,
        target_node_id: None,
        item_ids: None,
        clear_committed: Some(true),
    
        target_platform_id: None,
    });
    assert!(commit().unwrap_err().message.contains("test staging failure"));
    assert!(state.with_db_read(&WorkspaceTarget::Master, Database::list_nodes).unwrap().is_empty());
    assert_eq!(state.capture.get_state(&state, None).unwrap().items.len(), 2);
    conn.execute_batch("DROP TRIGGER reject_clear").unwrap();
    let result = commit().unwrap();
    assert_eq!(result.created_node_ids.len(), 2);
    assert!(result.state.items.is_empty());
}

#[test]
fn commit_preserves_siblings_across_skipped_depth_levels() {
    let dir = TestDir::new();
    let db = Database::open(&dir.path().join("master.db")).unwrap();
    let state = AppState::from_master(db);
    let store = CaptureStore::open(&state.capture.path).unwrap();
    let top = draft("Top");
    let skip_a = draft("Skip A");
    let skip_b = draft("Skip B");
    let skip_a_id = skip_a.item.id.clone();
    let skip_b_id = skip_b.item.id.clone();
    store.insert(vec![top, skip_a, skip_b]).unwrap();
    for id in [skip_a_id, skip_b_id] {
        store.update(UpdateCaptureItemInput {
            id,
            title: None,
            depth: Some(2),
            node_kind: None,
            target_mode: None,
            update_attach_target: None,
            attach_to_item_id: None,
            attach_to_node_id: None,
            attach_target_key: None,
            update_bind_target: None,
            bind_to_node_id: None,
            bind_target_key: None,
            tags: None,
            condition_note: None,
            image_note: None,
        }).unwrap();
    }
    drop(store);

    let result = state.capture.commit(None, &state, CommitCaptureSessionInput {
        review: None,
        lang: None,
        mode: CommitCaptureMode::CreateChildren,
        target: WorkspaceTarget::Master,
        target_parent_id: None,
        target_node_id: None,
        item_ids: None,
        clear_committed: Some(true),
    
        target_platform_id: None,
    }).unwrap();
    let [top_id, a_id, b_id] = result.created_node_ids.as_slice() else { panic!("expected 3 nodes") };
    let node = |id| result.nodes.iter().find(|n| n.id == id).unwrap();
    assert_eq!(node(*top_id).parent_id, None);
    assert_eq!(node(*a_id).parent_id, Some(*top_id));
    assert_eq!(node(*b_id).parent_id, Some(*top_id));
}

#[test]
fn bind_existing_single_item_writes_multilingual_slot_without_creating_child() {
    let dir = TestDir::new();
    let db = Database::open(&dir.path().join("master.db")).unwrap();
    let symbols_id = new_node(&db, "常用标准符号");
    db.save_fragment(symbols_id, br"{\rtf1\ansi Chinese symbols}", None, Vec::new(), Vec::new()).unwrap();
    let state = AppState::from_master(db);

    let store = CaptureStore::open(&state.capture.path).unwrap();
    let en_item = draft("Common Standard Symbols");
    let en_id = en_item.item.id.clone();
    store.insert(vec![en_item]).unwrap();
    drop(store);

    let result = state.capture.commit(None, &state, CommitCaptureSessionInput {
        review: None,
        lang: Some("en".into()),
        mode: CommitCaptureMode::BindExisting,
        target: WorkspaceTarget::Master,
        target_parent_id: None,
        target_node_id: Some(symbols_id),
        item_ids: Some(vec![en_id]),
        clear_committed: Some(true),
    
        target_platform_id: None,
    }).unwrap();

    assert!(result.created_node_ids.is_empty());
    assert_eq!(result.updated_node_ids, vec![symbols_id]);
    assert_eq!(result.lang, "en");
    assert_eq!(result.nodes.len(), 1);
    assert_eq!(result.nodes[0].title, "常用标准符号");
    assert!(result.nodes[0].has_fragment);
    assert_eq!(result.nodes[0].available_langs, vec!["zh", "en"]);
    assert!(result.state.items.is_empty());

    state.with_db_read(&WorkspaceTarget::Master, |db| {
        assert_eq!(db.get_fragment_for_lang(symbols_id, Some("zh"))?.unwrap().plain_text, "Chinese symbols");
        assert_eq!(db.get_fragment_for_lang(symbols_id, Some("en"))?.unwrap().plain_text, "Common Standard Symbols");
        Ok(())
    }).unwrap();
}

#[test]
fn bind_existing_multi_item_batch_assignments_overwrite_and_attach_image() {
    let dir = TestDir::new();
    let db = Database::open(&dir.path().join("master.db")).unwrap();
    let foreword_id = new_node(&db, "前言");
    let symbols_id = new_node(&db, "常用标准符号");
    db.save_fragment(foreword_id, br"{\rtf1\ansi Chinese foreword}", None, Vec::new(), Vec::new()).unwrap();
    db.save_fragment(symbols_id, br"{\rtf1\ansi Chinese symbols}", None, Vec::new(), Vec::new()).unwrap();
    db.save_fragment_for_lang(foreword_id, Some("en"), br"{\rtf1\ansi Old English foreword}", None, Vec::new(), Vec::new()).unwrap();
    let state = AppState::from_master(db);

    let store = CaptureStore::open(&state.capture.path).unwrap();
    let en_foreword = draft("Foreword v2");
    let en_symbols = draft("Common Standard Symbols");
    let mut img = image();
    img.item.attach_to_item_id = Some(en_symbols.item.id.clone());
    let (id_f, id_s) = (en_foreword.item.id.clone(), en_symbols.item.id.clone());
    store.insert(vec![en_foreword, en_symbols, img]).unwrap();
    store.batch_update(BatchUpdateCaptureItemsInput {
        ids: Vec::new(),
        depth_delta: None,
        set_depth: None,
        node_kind: None,
        target_mode: None,
        update_bind_target: None,
        bind_to_node_id: None,
        bind_target_key: Some("master".into()),
        bind_assignments: Some(vec![
            CaptureBindAssignmentInput { item_id: id_f, node_id: Some(foreword_id) },
            CaptureBindAssignmentInput { item_id: id_s, node_id: Some(symbols_id) },
        ]),
        add_tags: None,
        remove_tags: None,
    }).unwrap();
    drop(store);

    let result = state.capture.commit(None, &state, CommitCaptureSessionInput {
        review: None,
        lang: Some("en".into()),
        mode: CommitCaptureMode::BindExisting,
        target: WorkspaceTarget::Master,
        target_parent_id: None,
        target_node_id: None,
        item_ids: None,
        clear_committed: Some(true),
    
        target_platform_id: None,
    }).unwrap();

    assert!(result.created_node_ids.is_empty());
    assert_eq!(result.updated_node_ids, vec![foreword_id, symbols_id]);
    assert_eq!(result.attached_image_count, 1);
    assert_eq!(result.nodes.len(), 2);
    assert!(result.state.items.is_empty());
    let symbols_node = result.nodes.iter().find(|n| n.id == symbols_id).unwrap();
    assert_eq!(symbols_node.parallel_image_count, 1);
    state.with_db_read(&WorkspaceTarget::Master, |db| {
        assert_eq!(db.get_fragment_for_lang(foreword_id, Some("zh"))?.unwrap().plain_text, "Chinese foreword");
        assert_eq!(db.get_fragment_for_lang(foreword_id, Some("en"))?.unwrap().plain_text, "Foreword v2");
        assert_eq!(db.get_fragment_for_lang(symbols_id, Some("en"))?.unwrap().plain_text, "Common Standard Symbols");
        Ok(())
    }).unwrap();
}

#[test]
fn bind_existing_rejects_unbound_duplicate_and_missing_targets_without_clearing() {
    let dir = TestDir::new();
    let db = Database::open(&dir.path().join("master.db")).unwrap();
    let node_a = new_node(&db, "第一章");
    let state = AppState::from_master(db);

    let store = CaptureStore::open(&state.capture.path).unwrap();
    let d1 = draft("Chapter 1 A");
    let d2 = draft("Chapter 1 B");
    let (id1, id2) = (d1.item.id.clone(), d2.item.id.clone());
    store.insert(vec![d1, d2]).unwrap();
    drop(store);

    // 1. Multiple items without per-item binding
    let err = state.capture.commit(None, &state, CommitCaptureSessionInput {
        review: None,
        lang: Some("en".into()),
        mode: CommitCaptureMode::BindExisting,
        target: WorkspaceTarget::Master,
        target_parent_id: None,
        target_node_id: Some(node_a),
        item_ids: None,
        clear_committed: Some(true),
    
        target_platform_id: None,
    }).unwrap_err();
    assert!(err.message.contains("指定目标章节"));
    assert_eq!(state.capture.get_state(&state, None).unwrap().items.len(), 2);

    // 2. Duplicate target node across two RTF items
    let store = CaptureStore::open(&state.capture.path).unwrap();
    store.batch_update(BatchUpdateCaptureItemsInput {
        ids: vec![id1.clone(), id2.clone()],
        depth_delta: None,
        set_depth: None,
        node_kind: None,
        target_mode: None,
        update_bind_target: Some(true),
        bind_to_node_id: Some(node_a),
        bind_target_key: Some("master".into()),
        bind_assignments: None,
        add_tags: None,
        remove_tags: None,
    }).unwrap();
    drop(store);

    let err = state.capture.commit(None, &state, CommitCaptureSessionInput {
        review: None,
        lang: Some("en".into()),
        mode: CommitCaptureMode::BindExisting,
        target: WorkspaceTarget::Master,
        target_parent_id: None,
        target_node_id: None,
        item_ids: None,
        clear_committed: Some(true),
    
        target_platform_id: None,
    }).unwrap_err();
    assert!(err.message.contains("同一个目标章节"));
    assert_eq!(state.capture.get_state(&state, None).unwrap().items.len(), 2);

    // 3. Missing/deleted target node
    let store = CaptureStore::open(&state.capture.path).unwrap();
    store.update(UpdateCaptureItemInput {
        id: id1.clone(),
        title: None,
        depth: None,
        node_kind: None,
        target_mode: None,
        update_attach_target: None,
        attach_to_item_id: None,
        attach_to_node_id: None,
        attach_target_key: None,
        update_bind_target: Some(true),
        bind_to_node_id: Some(999_999),
        bind_target_key: Some("master".into()),
        tags: None,
        condition_note: None,
        image_note: None,
    }).unwrap();
    drop(store);

    let err = state.capture.commit(None, &state, CommitCaptureSessionInput {
        review: None,
        lang: Some("en".into()),
        mode: CommitCaptureMode::BindExisting,
        target: WorkspaceTarget::Master,
        target_parent_id: None,
        target_node_id: None,
        item_ids: Some(vec![id1]),
        clear_committed: Some(true),
    
        target_platform_id: None,
    }).unwrap_err();
    assert!(err.message.contains("不存在或已被删除"));
    assert_eq!(state.capture.get_state(&state, None).unwrap().items.len(), 2);
}

#[test]
fn legacy_staging_metadata_without_bind_to_node_id_deserializes() {
    let sample = draft("Legacy item").item;
    let mut value = serde_json::to_value(&sample).unwrap();
    value.as_object_mut().unwrap().remove("bindToNodeId");
    value.as_object_mut().unwrap().remove("bindTargetKey");
    let decoded: CaptureDraftItemDto = serde_json::from_value(value).unwrap();
    assert_eq!(decoded.bind_to_node_id, None);
    assert_eq!(decoded.bind_target_key, None);
}

#[test]
fn bind_existing_ignores_cross_workspace_binding_and_preserves_unselected_explicit_image() {
    let dir = TestDir::new();
    let db = Database::open(&dir.path().join("master.db")).unwrap();
    let master_node = new_node(&db, "主库章节");
    db.save_fragment(master_node, br"{\rtf1\ansi Master zh}", None, Vec::new(), Vec::new()).unwrap();
    let state = AppState::from_master(db);

    let pre_path = dir.path().join("cross-ws.tmpre");
    state.export_preassembly_from_master(ExportPreassemblyFromMasterInput {
        title: "Cross WS".into(),
        selected_node_ids: vec![master_node],
        active_preset_id: None,
        overrides: HashMap::new(),
        notes: Vec::new(),
        target_path: pre_path.to_string_lossy().into_owned(),
    }).unwrap();
    let summary = state.import_preassembly_package(&pre_path, false).unwrap();
    let pre_target = WorkspaceTarget::Preassembly { id: summary.workspace_id };
    let pre_node = state.with_db_read(&pre_target, |db| Ok(db.list_nodes()?[0].id)).unwrap();
    assert_eq!(pre_node, master_node); // Same numeric ID in two different workspaces

    let store = CaptureStore::open(&state.capture.path).unwrap();
    let d1 = draft("English 1");
    let d2 = draft("English 2");
    let mut img = image();
    img.item.attach_to_item_id = Some(d1.item.id.clone());
    let (id1, id2, img_id) = (d1.item.id.clone(), d2.item.id.clone(), img.item.id.clone());
    store.insert(vec![d1, d2, img]).unwrap();
    // Bind both drafts inside Master workspace
    store.batch_update(BatchUpdateCaptureItemsInput {
        ids: Vec::new(),
        depth_delta: None,
        set_depth: None,
        node_kind: None,
        target_mode: None,
        update_bind_target: None,
        bind_to_node_id: None,
        bind_target_key: Some("master".into()),
        bind_assignments: Some(vec![
            CaptureBindAssignmentInput { item_id: id1.clone(), node_id: Some(master_node) },
            CaptureBindAssignmentInput { item_id: id2.clone(), node_id: Some(master_node) },
        ]),
        add_tags: None,
        remove_tags: None,
    }).unwrap();
    drop(store);

    // Committing into Preassembly must NOT treat Master's bind_to_node_id as bound
    let err = state.capture.commit(None, &state, CommitCaptureSessionInput {
        review: None,
        lang: Some("en".into()),
        mode: CommitCaptureMode::BindExisting,
        target: pre_target.clone(),
        target_parent_id: None,
        target_node_id: None,
        item_ids: Some(vec![id1.clone()]),
        clear_committed: Some(true),
    
        target_platform_id: None,
    }).unwrap_err();
    assert!(err.message.contains("请选择要写入的目标章节"));

    // Committing ONLY the image whose explicit attach_to_item_id (d1) was not selected must NOT fall back to pre_node
    let img_res = state.capture.commit(None, &state, CommitCaptureSessionInput {
        review: None,
        lang: Some("en".into()),
        mode: CommitCaptureMode::BindExisting,
        target: pre_target.clone(),
        target_parent_id: None,
        target_node_id: Some(pre_node),
        item_ids: Some(vec![img_id.clone()]),
        clear_committed: Some(true),
    
        target_platform_id: None,
    }).unwrap();
    assert_eq!(img_res.attached_image_count, 0);
    assert_eq!(img_res.skipped_count, 1);
    assert!(img_res.warnings.iter().any(|w| w.contains("本次未入库")));
    assert!(img_res.state.items.iter().any(|item| item.id == img_id));
}

#[test]
fn workbench_keys_and_explicit_images_are_scoped_even_when_ids_overlap() {
    let dir = TestDir::new();
    let db = Database::open(&dir.path().join("master.db")).unwrap();
    let first = new_node(&db, "one");
    let second = new_node(&db, "two");
    let state = AppState::from_master(db);
    let path = dir.path().join("keys.tmpre");
    state.export_preassembly_from_master(ExportPreassemblyFromMasterInput {
        title: "Keys".into(), selected_node_ids: vec![first, second], active_preset_id: None,
        overrides: HashMap::new(), notes: vec![], target_path: path.to_string_lossy().into_owned(),
    }).unwrap();
    let id = state.import_preassembly_package(&path, false).unwrap().workspace_id;
    let target = WorkspaceTarget::Preassembly { id: id.clone() };
    let store = CaptureStore::open(&state.capture.path).unwrap();
    let mut a = draft("First");
    let mut b = draft("Second");
    let mut photo = image();
    a.item.bind_target_key = Some(format!("preassembly:{id}"));
    b.item.bind_target_key = Some(format!("pre_{id}"));
    a.item.bind_to_node_id = Some(first);
    b.item.bind_to_node_id = Some(second);
    photo.item.attach_to_node_id = Some(first);
    let photo_id = photo.item.id.clone();
    let chapters = vec![a.item.id.clone(), b.item.id.clone()];
    store.insert(vec![a, b, photo]).unwrap();
    let input = |ids: &[String]| serde_json::from_value::<CommitCaptureSessionInput>(serde_json::json!({
        "target": target, "mode": "bind_existing", "lang": "en", "itemIds": ids,
        "review": {"targetKey": format!("pre_{id}"), "overwriteNodeIds": []}
    })).unwrap();
    let input_chapters = input(&chapters);
    let result = state.capture.commit(None, &state, input_chapters).unwrap();
    assert_eq!(result.updated_node_ids, [first, second]);
    assert_eq!(store.list().unwrap().len(), 1);
    let input_image = input(std::slice::from_ref(&photo_id));
    assert!(state.capture.commit(None, &state, input_image).is_err());
    store.update(serde_json::from_value(serde_json::json!({
        "id": photo_id, "updateAttachTarget": true, "attachToNodeId": first, "attachTargetKey": "master"
    })).unwrap()).unwrap();
    assert!(state.capture.commit(None, &state, input(&[photo_id])).is_err());
    assert_eq!(store.list().unwrap().len(), 1);
    state.with_db_read(&target, |db| {
        assert!(db.list_parallel_images(first)?.is_empty());
        assert_eq!(db.get_fragment_for_lang(second, Some("en"))?.unwrap().plain_text, "Second");
        Ok(())
    }).unwrap();
    state.with_db_read(&WorkspaceTarget::Master, |db| {
        assert!(db.get_fragment_for_lang(first, Some("en"))?.is_none());
        Ok(())
    }).unwrap();
}

#[test]
fn changed_selection_or_unconfirmed_overwrite_leaves_staging_and_library_intact() {
    let dir = TestDir::new();
    let db = Database::open(&dir.path().join("master.db")).unwrap();
    let id = new_node(&db, "old");
    db.save_fragment(id, br"{\rtf1 Keep}", None, vec![], vec![]).unwrap();
    let state = AppState::from_master(db);
    let store = CaptureStore::open(&state.capture.path).unwrap();
    let item = draft("Replacement");
    let draft_id = item.item.id.clone();
    store.insert(vec![item]).unwrap();
    let commit = |ids: Vec<&str>, confirmed: Vec<i64>| {
        let input = serde_json::from_value(serde_json::json!({
            "target": {"kind":"master"}, "mode":"bind_existing", "itemIds": ids, "targetNodeId": id,
            "review": {"targetKey":"master","overwriteNodeIds":confirmed}
        })).unwrap();
        state.capture.commit(None, &state, input)
    };
    assert!(commit(vec![&draft_id, "removed"], vec![id]).is_err());
    assert!(commit(vec![&draft_id], vec![]).is_err());
    assert_eq!(store.list().unwrap().len(), 1);
    assert_eq!(state.with_db_read(&WorkspaceTarget::Master, |db| db.raw_fragment(id)).unwrap(), br"{\rtf1 Keep}");
    assert_eq!(commit(vec![&draft_id], vec![id]).unwrap().updated_node_ids, [id]);
    assert!(store.list().unwrap().is_empty());
}
