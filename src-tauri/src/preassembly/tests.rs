use super::{package, sha256};
use crate::commands::AppState;
use crate::db::{Database, TestDir};
use crate::html_preview::{HtmlPreview, PreviewAsset};
use crate::models::*;
use serde_json::{json, Value};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use zip::{write::SimpleFileOptions, ZipArchive, ZipWriter};

const RTF: &[u8] = br"{\rtf1 exact GLOBAL SKIP}";
const IMAGE: &[u8] = b"\x89PNG\r\n\x1a\nfixture image data";

fn chapter(db: &Database, parent_id: Option<i64>, title: &str, kind: NodeKind) -> i64 {
    db.create_node(CreateNodeInput {
        layout_columns: None,
        parent_id, kind: Some(kind), title: title.into(),
        condition_note: Some("condition".into()), tags: Some(vec!["original".into(), "技术".into()]),
    
        platform_id: None,
    }).unwrap().id
}

fn variable(db: &Database, key: &str) -> VariableDefDto {
    db.upsert_variable(UpsertVariableInput {
        id: None, key: key.into(), label: key.into(), default_value: "default".into(),
        category: "group".into(), description: "description".into(),
    }).unwrap()
}

fn binding(db: &Database, fragment: i64, variable: i64, source: &str, exact: bool) -> i64 {
    db.create_binding(CreateBindingInput {
        expected_content_hash: None, new_variable: None,
        fragment_id: fragment, variable_id: Some(variable),
        mode: if exact { BindingMode::ExactOccurrence } else { BindingMode::GlobalText },
        source_text: source.into(), scope: BindingScope::All,
        segment_id: exact.then_some(0), char_start: exact.then_some(0), char_end: exact.then_some(5),
    }).unwrap().binding.id
}

fn draft_note(id: &str, kind: &str, node_id: Option<i64>) -> DraftPreassemblyNoteInput {
    DraftPreassemblyNoteInput {
        id: Some(id.into()), kind: kind.into(), node_id, parent_id: None, after_node_id: None,
        before_node_id: None, anchor_preference: None, sort_order: Some(2), body: format!("Note {id}"),
    }
}

fn path_string(path: &Path) -> String {
    path.to_str().unwrap().into()
}

fn export_input(path: &Path, ids: Vec<i64>) -> ExportPreassemblyFromMasterInput {
    ExportPreassemblyFromMasterInput {
        title: "说明书预组".into(), selected_node_ids: ids, active_preset_id: None,
        overrides: VariableValues::new(), notes: Vec::new(), target_path: path_string(path),
    }
}

struct Fixture {
    state: AppState,
    _dir: TestDir,
    path: PathBuf,
    root: i64,
    first: i64,
    last: i64,
    parallel: i64,
    excluded_parallel: i64,
    exact: i64,
    global: i64,
    excluded: i64,
    zero_match: i64,
    fragment: i64,
    var_id: i64,
    preset_id: i64,
}

impl Fixture {
    fn new() -> Self {
        let dir = TestDir::new();
        let path = dir.path().join("handoff.tmpre");
        let db = Database::open(&dir.path().join("tmanual.db")).unwrap();
        let root = chapter(&db, None, "Unchecked folder", NodeKind::Normal);
        let first = chapter(&db, Some(root), "Normal A", NodeKind::Normal);
        let last = chapter(&db, Some(root), "Normal B", NodeKind::Normal);
        let parallel = chapter(&db, Some(root), "Included parallel", NodeKind::Parallel);
        let excluded_parallel = chapter(&db, Some(root), "Excluded parallel", NodeKind::Parallel);
        let root_fragment = db.save_fragment(root, br"{\rtf1 ancestor secret}", None, vec![], vec![]).unwrap().fragment.id;
        let hash = sha256(IMAGE);
        let fragment = db.save_fragment(first, RTF, Some(HtmlPreview {
            html: format!(r#"<p>Content<img src="tmanual-asset://{hash}"></p>"#),
            assets: vec![PreviewAsset { hash, mime: "image/png".into(), data: IMAGE.to_vec() }],
        }), vec![], vec![]).unwrap().fragment.id;
        db.save_fragment(last, br"{\rtf1 GLOBAL SKIP GLOBAL}", None, vec![], vec![]).unwrap();
        db.add_parallel_image(parallel, "image/png", Some(12), Some(8), IMAGE.to_vec(), "annotation").unwrap();
        db.add_parallel_image(excluded_parallel, "image/png", None, None, b"hidden image".to_vec(), "secret").unwrap();

        let var_id = variable(&db, "part").id;
        let other = variable(&db, "unused").id;
        let preset_id = db.create_preset("Shipped".into(), Some("first".into()), None).unwrap().id;
        let second = db.create_preset("Spare".into(), Some("second".into()), None).unwrap().id;
        db.set_preset_values(preset_id, VariableValues::from([(var_id.to_string(), "shipped value".into())])).unwrap();
        db.set_preset_values(second, VariableValues::from([(other.to_string(), "spare value".into())])).unwrap();
        let exact = binding(&db, fragment, var_id, "exact", true);
        // The unchecked ancestor's exact binding must be filtered with its RTF.
        db.create_binding(CreateBindingInput {
            expected_content_hash: None, new_variable: None,
            fragment_id: root_fragment, variable_id: Some(var_id), mode: BindingMode::ExactOccurrence,
            source_text: "ancestor".into(), scope: BindingScope::All,
            segment_id: Some(0), char_start: Some(0), char_end: Some(8),
        }).unwrap();
        let global = binding(&db, fragment, var_id, "GLOBAL", false);
        let excluded = binding(&db, fragment, var_id, "SKIP", false);
        let zero_match = binding(&db, fragment, other, "NOT PRESENT", false);
        db.set_fragment_global_decoupled(first, true, |_, raw| std::sync::Arc::new(crate::rtf::extract_pictures(raw))).unwrap();
        db.set_fragment_binding_excluded(fragment, excluded, true).unwrap();
        let state = AppState::from_master(db);

        let mut gap = draft_note("between", "gap", None);
        gap.parent_id = Some(root);
        gap.after_node_id = Some(first);
        gap.before_node_id = Some(last);
        let mut invalid_gap = draft_note("hidden-gap", "gap", None);
        invalid_gap.after_node_id = Some(excluded_parallel);
        let mut input = export_input(&path, vec![first, last, parallel]);
        input.active_preset_id = Some(preset_id);
        input.overrides.insert(var_id.to_string(), "one-off".into());
        input.notes = vec![
            draft_note("overview", "global", None), draft_note("chapter-a", "chapter", Some(first)),
            gap, draft_note("hidden-note", "chapter", Some(excluded_parallel)), invalid_gap,
        ];
        let result = state.export_preassembly_from_master(input).unwrap();
        assert_eq!(result.path, path_string(&path));
        assert!(result.summary.is_none());
        Self { state, _dir: dir, path, root, first, last, parallel, excluded_parallel, exact, global, excluded,
            zero_match, fragment, var_id, preset_id }
    }

    fn import(&self) -> PreassemblyWorkspaceSummary {
        self.state.import_preassembly_package(&self.path, false).unwrap()
    }
}

#[test]
fn semantic_round_trip_filters_content_and_preserves_the_library() {
    let f = Fixture::new();
    let inspection = f.state.inspect_preassembly_package(&f.path).unwrap();
    assert_eq!((inspection.node_count, inspection.fragment_count, inspection.parallel_node_count), (4, 2, 1));
    assert_eq!((inspection.variable_count, inspection.preset_count, inspection.note_count), (2, 2, 3));
    assert!(inspection.existing_by_project.is_empty());
    assert!(inspection.existing_by_package.is_none());

    let mut zip = ZipArchive::new(File::open(&f.path).unwrap()).unwrap();
    assert_eq!(zip.file_names().filter(|name| name.starts_with("assets/")).count(), 1);
    assert_eq!(zip.file_names().filter(|name| name.starts_with("blobs/")).count(), 2);
    let document: Value = serde_json::from_reader(zip.by_name("preassembly.json").unwrap()).unwrap();
    assert_eq!(document["projectId"], inspection.project_id);
    assert_eq!(document["overrides"][f.var_id.to_string()], "one-off");
    assert_eq!(document["bindings"].as_array().unwrap().len(), 4);
    assert_eq!(document["globalExclusions"][0]["bindingId"], f.excluded);

    let workspace = f.import();
    assert_eq!(workspace.project_id, inspection.project_id);
    assert_eq!(workspace.package_id, inspection.package_id);
    assert_eq!(workspace.active_preset_id, Some(f.preset_id));
    assert_eq!(workspace.revision, 1);
    assert!(!workspace.has_unpackaged_changes);
    f.state.with_workspace(&workspace.workspace_id, |db| {
        let nodes = db.list_nodes()?;
        let root = nodes.iter().find(|node| node.id == f.root).unwrap();
        assert!(!root.has_fragment);
        assert_eq!(root.tags, ["original", "技术"]);
        assert!(nodes.iter().all(|node| node.id != f.excluded_parallel));
        assert_eq!(nodes.iter().find(|node| node.id == f.parallel).unwrap().kind, NodeKind::Parallel);
        let image = db.list_parallel_images(f.parallel)?.pop().unwrap();
        assert_eq!(image.note, "annotation");
        assert_eq!((image.width, image.height, image.bytes_len), (Some(12), Some(8), IMAGE.len()));
        assert_eq!(db.get_parallel_image_raw(image.id)?.1, IMAGE);

        let master = f.state.with_db_read(&WorkspaceTarget::Master, |db| db.get_fragment(f.first))?.unwrap();
        let fragment = db.get_fragment(f.first)?.unwrap();
        assert_eq!(fragment.id, f.fragment);
        assert_eq!(fragment.content_hash, sha256(RTF));
        assert_eq!(db.raw_fragment(f.first)?, RTF);
        assert_eq!(fragment.preview_html, master.preview_html);
        assert!(fragment.preview_html.unwrap().contains("data:image/png;base64,"));
        assert!(fragment.global_decoupled);
        assert!(fragment.bindings.iter().any(|b| b.id == f.exact && !b.stale));
        assert!(fragment.bindings.iter().any(|b| b.id == f.excluded && b.excluded_in_fragment));

        let matches: Vec<(i64, i64)> = crate::db::collect(db.connection()?,
            "SELECT binding_id, sum(match_count) FROM fragment_global_matches GROUP BY binding_id ORDER BY binding_id",
            [], |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        assert_eq!(matches, [(f.global, 3), (f.excluded, 2)]);
        assert!(db.connection()?.prepare("SELECT 1 FROM variable_bindings WHERE id = ?1 AND mode = 'global_text'")?
            .exists([f.zero_match])?);
        assert_eq!(db.list_variables()?.len(), 2);
        let presets = db.list_presets()?;
        assert_eq!(presets.len(), 2);
        assert_eq!(presets[0].values[&f.var_id.to_string()], "shipped value");
        assert_eq!(presets[1].values.values().next().unwrap(), "spare value");
        let state = db.preassembly_state(false)?;
        assert_eq!(state.overrides[&f.var_id.to_string()], "one-off");
        assert_eq!(state.notes.iter().map(|note| note.kind.as_str()).collect::<Vec<_>>(), ["gap", "chapter", "global"]);
        assert_eq!(state.node_tasks.len(), 4);
        assert!(state.node_tasks.iter().all(|task| task.included == (task.node_id != f.root) && task.status == "pending"));
        Ok(())
    }).unwrap();
}

#[test]
fn routed_mutations_are_atomic_and_do_not_touch_master() {
    let f = Fixture::new();
    let master_path = f._dir.path().join("tmanual.db");
    let master_before = fs::read(&master_path).unwrap();
    let imported = f.import();
    let id = imported.workspace_id.clone();
    let target = WorkspaceTarget::Preassembly { id: id.clone() };
    let missing_targets = ["../tmanual.db", "workspace/evil", "short", "中文工作区", "ws_does_not_exist"];
    for id in missing_targets {
        let target = WorkspaceTarget::Preassembly { id: id.into() };
        assert_eq!(f.state.with_db_read(&target, Database::list_nodes).unwrap_err().code, "WORKSPACE_NOT_FOUND");
        assert_eq!(f.state.with_db_write::<()>(&target, |_| panic!("must never run")).unwrap_err().code, "WORKSPACE_NOT_FOUND");
    }
    let impostor = f._dir.path().join("preassemblies/ws_impostor");
    fs::create_dir(&impostor).unwrap();
    let impostor_db = impostor.join("workspace.db");
    fs::copy(&master_path, &impostor_db).unwrap();
    let impostor_target = WorkspaceTarget::Preassembly { id: "ws_impostor".into() };
    assert_eq!(f.state.with_db_read(&impostor_target, Database::list_nodes).unwrap_err().code, "WORKSPACE_NOT_FOUND");
    assert_eq!(fs::read(impostor_db).unwrap(), master_before);
    let serialized = serde_json::to_value(&target).unwrap();
    assert_eq!(serialized, json!({ "kind": "preassembly", "id": id }));
    assert_eq!(serde_json::from_value::<WorkspaceTarget>(serialized).unwrap(), target);

    f.state.with_db_write(&target, |db| {
        db.rename_node_tag("original", "isolated")?;
        db.update_node(UpdateNodeInput {
            layout_columns: None,
            id: f.first, kind: None, title: Some("Edited title".into()), condition_note: None, tags: None,
        
        platform_id: None,
    })?;
        db.save_fragment(f.first, br"{\rtf1 changed fragment}", None, vec![], vec![])?;
        db.delete_binding(f.exact)?;
        db.update_variable_description(f.var_id, "edited description".into())?;
        db.delete_node(f.last)?;
        db.delete_parallel_image(db.list_parallel_images(f.parallel)?[0].id, Some(f.parallel))?;
        db.duplicate_node(f.root, true)?;
        db.ensure_preassembly_node_tasks()?;
        Ok(())
    }).unwrap();
    let edited = f.state.with_workspace(&id, Database::preassembly_summary).unwrap();
    assert_eq!(edited.local_revision, imported.local_revision + 1);
    assert!(edited.has_unpackaged_changes);
    assert_eq!(edited.fragment_node_count, 2);
    f.state.with_workspace(&id, |db| {
        assert_eq!(db.preassembly_state(false)?.node_tasks.len() as i64, edited.total_node_count);
        assert_eq!(db.node_title(f.first)?, "Edited title");
        assert_eq!(db.raw_fragment(f.first)?, br"{\rtf1 changed fragment}");
        assert!(db.list_nodes()?.iter().all(|node| node.id != f.last && !node.tags.contains(&"original".into())));
        Ok(())
    }).unwrap();

    let error = f.state.with_db_write(&target, |db| -> crate::error::Result<()> {
        db.delete_node(f.root)?;
        Err(crate::error::AppError::invalid("force rollback"))
    }).unwrap_err();
    assert_eq!(error.code, "INVALID_INPUT");
    let after = f.state.with_workspace(&id, Database::preassembly_summary).unwrap();
    assert_eq!((after.total_node_count, after.local_revision), (edited.total_node_count, edited.local_revision));
    assert_eq!(fs::read(master_path).unwrap(), master_before);
    f.state.with_db_read(&WorkspaceTarget::Master, |db| {
        assert!(!db.connection()?.prepare("SELECT 1 FROM sqlite_schema WHERE name LIKE 'preassembly_%'")?.exists([])?);
        Ok(())
    }).unwrap();

    f.state.delete_preassembly_workspace(&id).unwrap();
    assert!(f.state.list_preassembly_workspaces().unwrap().is_empty());
    assert_eq!(f.state.with_db_read(&target, Database::list_nodes).unwrap_err().code, "WORKSPACE_NOT_FOUND");
}

#[test]
fn autosave_reexport_and_dirty_snapshot_tracking() {
    let f = Fixture::new();
    let imported = f.import();
    let id = &imported.workspace_id;
    let edited = f.state.with_workspace(id, |db| {
        db.update_preassembly_meta(UpdatePreassemblyMetaInput {
            overrides: None, title: Some("Revised handbook".into()), active_preset_id: None, update_active_preset: true,
        })?;
        db.set_preassembly_overrides(VariableValues::from([(f.var_id.to_string(), "revision override".into())]))?;
        let done = db.set_preassembly_node_task(f.first, Some(false), Some("done".into()))?;
        assert!(done.task.completed_at.is_some());
        let same = db.set_preassembly_node_task(f.first, Some(false), None)?;
        assert_eq!(same.task.completed_at, done.task.completed_at);
        let removed = db.delete_preassembly_note("overview")?;
        assert_eq!((removed.done_node_count, removed.pending_note_count), (1, 2));
        assert_eq!(removed.local_revision, imported.local_revision + 5);
        assert!(removed.has_unpackaged_changes);
        Ok(removed)
    }).unwrap();
    let output = f.path.with_file_name("updated");
    let exported = f.state.export_preassembly_workspace(id, Some(path_string(&output))).unwrap();
    assert!(exported.path.ends_with("updated.tmpre"));
    assert_eq!(exported.project_id, imported.project_id);
    assert_ne!(exported.package_id, imported.package_id);
    assert_eq!(exported.revision, imported.revision + 1);
    let summary = exported.summary.unwrap();
    assert!(!summary.has_unpackaged_changes);
    assert_eq!(summary.last_packaged_revision, edited.local_revision);
    let inspection = f.state.inspect_preassembly_package(Path::new(&exported.path)).unwrap();
    assert_eq!(inspection.existing_by_package.unwrap().workspace_id, *id);
    let copy = f.state.import_preassembly_package(Path::new(&exported.path), true).unwrap();
    f.state.with_workspace(&copy.workspace_id, |db| {
        let state = db.preassembly_state(false)?;
        assert_eq!(state.summary.title, "Revised handbook");
        assert_eq!(state.summary.active_preset_id, None);
        assert!(!state.notes.iter().any(|note| note.id == "overview"));
        assert_eq!(state.overrides[&f.var_id.to_string()], "revision override");
        let task = state.node_tasks.iter().find(|task| task.node_id == f.first).unwrap();
        assert_eq!(task.status, "done");
        assert!(!task.included);
        Ok(())
    }).unwrap();

    // Interleave a real edit between taking the snapshot and recording its package.
    let (snap, previous) = f.state.with_workspace(id, package::snapshot_workspace).unwrap();
    f.state.with_workspace(id, |db| db.set_preassembly_node_task(f.first, None, Some("pending".into()))).unwrap();
    let write = package::write(snap, Path::new(&exported.path)).unwrap();
    let summary = f.state.with_workspace(id, |db| {
        db.mark_preassembly_packaged(write.revision, &write.package_id, &write.path, previous.local_revision)
    }).unwrap();
    assert!(summary.has_unpackaged_changes);
    assert_eq!(summary.local_revision, previous.local_revision + 1);
    assert_eq!(summary.last_packaged_revision, previous.local_revision);
    let resaved = f.state.export_preassembly_workspace(id, None).unwrap();
    assert_eq!(resaved.path, exported.path);
    assert!(!resaved.summary.unwrap().has_unpackaged_changes);
}

#[test]
fn gap_note_inserts_at_the_anchor_and_survives_anchor_deletion() {
    let f = Fixture::new();
    let imported = f.import();
    let id = imported.workspace_id;
    f.state.with_workspace(&id, |db| {
        let updated = db.upsert_preassembly_note(UpsertPreassemblyNoteInput {
            id: Some("between".into()), kind: "gap".into(), node_id: None, parent_id: None,
            after_node_id: Some(f.first), before_node_id: Some(f.last), anchor_preference: Some("after".into()),
            sort_order: Some(6), body: "Pending chapter instructions".into(),
            status: Some("done".into()), reply: Some("acknowledged".into()),
        })?.note;
        let result = db.create_node_from_gap_note(&updated.id, "New chapter".into())?;
        assert_eq!(result.node.parent_id, Some(f.root));
        assert_eq!(result.node.kind, NodeKind::Normal);
        assert_eq!(result.node.sort_order, 1);
        let siblings: Vec<_> = result.nodes.iter().filter(|node| node.parent_id == Some(f.root))
            .map(|node| (node.id, node.sort_order)).collect();
        assert_eq!(siblings, [(f.first, 0), (result.node.id, 1), (f.last, 2), (f.parallel, 3)]);
        let converted = result.notes.iter().find(|note| note.id == updated.id).unwrap();
        assert_eq!(converted.kind, "chapter");
        assert_eq!(converted.node_id, Some(result.node.id));
        assert_eq!((&converted.body, &converted.reply, &converted.status, &converted.created_at),
                   (&updated.body, &updated.reply, &updated.status, &updated.created_at));
        assert!(result.node_tasks.iter().any(|task| task.node_id == result.node.id && task.included && task.status == "pending"));
        assert!(db.create_node_from_gap_note(&updated.id, "Invalid".into()).is_err());
        let new_gap = db.upsert_preassembly_note(UpsertPreassemblyNoteInput {
            id: None, kind: "gap".into(), node_id: None, parent_id: Some(f.root),
            after_node_id: Some(f.first), before_node_id: Some(f.last), anchor_preference: None,
            sort_order: None, body: "Durable gap".into(), status: None, reply: None,
        })?.note;
        assert_eq!(new_gap.id.len(), 32);
        db.delete_node(f.last)?;
        db.delete_node(result.node.id)?;
        let state = db.preassembly_state(false)?;
        assert_eq!(state.notes.iter().find(|note| note.id == updated.id).unwrap().node_id, None);
        let orphaned = state.notes.iter().find(|note| note.id == new_gap.id).unwrap();
        assert_eq!(orphaned.before_node_id, None);
        assert_eq!(orphaned.after_node_id, Some(f.first));
        let inserted = db.create_node_from_gap_note(&new_gap.id, "After surviving anchor".into())?;
        assert_eq!(inserted.node.sort_order, 1);
        Ok(())
    }).unwrap();
}

fn zip_entries(path: &Path) -> Vec<(String, Vec<u8>)> {
    let mut zip = ZipArchive::new(File::open(path).unwrap()).unwrap();
    (0..zip.len()).map(|index| {
        let mut entry = zip.by_index(index).unwrap();
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).unwrap();
        (entry.name().into(), bytes)
    }).collect()
}

fn write_zip(path: &Path, entries: &[(String, Vec<u8>)]) {
    let mut zip = ZipWriter::new(File::create(path).unwrap());
    for (name, bytes) in entries {
        zip.start_file(name, SimpleFileOptions::default()).unwrap();
        zip.write_all(bytes).unwrap();
    }
    zip.finish().unwrap();
}

#[test]
fn rejects_tampering_unsafe_paths_duplicate_names_and_future_readers() {
    let f = Fixture::new();
    let entries = zip_entries(&f.path);
    let bad = f.path.with_file_name("bad.tmpre");

    let mut tampered = entries.clone();
    let blob = tampered.iter_mut().find(|(name, _)| name.starts_with("blobs/")).unwrap();
    blob.1[0] ^= 1;
    write_zip(&bad, &tampered);
    assert!(f.state.inspect_preassembly_package(&bad).is_ok());
    assert!(f.state.import_preassembly_package(&bad, false).unwrap_err().message.contains("checksum"));

    let mut future = entries.clone();
    let bytes = &mut future.iter_mut().find(|(name, _)| name == "manifest.json").unwrap().1;
    let mut manifest: Value = serde_json::from_slice(bytes).unwrap();
    manifest["minReaderVersion"] = json!(2);
    *bytes = serde_json::to_vec(&manifest).unwrap();
    write_zip(&bad, &future);
    assert!(f.state.inspect_preassembly_package(&bad).is_err());
    assert!(f.state.import_preassembly_package(&bad, true).is_err());

    for name in ["../workspace.db", "/preassembly.json", r"assets\unsafe.bin", "extra.json"] {
        let mut traversal = entries.clone();
        traversal.push((name.into(), vec![1]));
        write_zip(&bad, &traversal);
        assert!(f.state.import_preassembly_package(&bad, true).is_err(), "accepted {name}");
    }
    let mut duplicate = entries.clone();
    duplicate.push(("duplicate.jsn".into(), vec![1]));
    write_zip(&bad, &duplicate);
    let mut bytes = fs::read(&bad).unwrap();
    let width = b"duplicate.jsn".len();
    assert_eq!(width, b"manifest.json".len());
    let positions: Vec<_> = bytes.windows(width).enumerate()
        .filter_map(|(index, value)| (value == b"duplicate.jsn").then_some(index)).collect();
    assert_eq!(positions.len(), 2);
    for index in positions {
        bytes[index..index + width].copy_from_slice(b"manifest.json");
    }
    fs::write(&bad, bytes).unwrap();
    assert!(f.state.import_preassembly_package(&bad, true).unwrap_err().message.contains("duplicate"));

    // A foreign-key failure occurs after staging is created, and must roll back and remove it.
    let mut invalid = entries;
    let bytes = &mut invalid.iter_mut().find(|(name, _)| name == "preassembly.json").unwrap().1;
    let mut document: Value = serde_json::from_slice(bytes).unwrap();
    document["notes"][0]["nodeId"] = json!(i64::MAX);
    *bytes = serde_json::to_vec(&document).unwrap();
    let size = bytes.len();
    let hash = sha256(bytes);
    let bytes = &mut invalid.iter_mut().find(|(name, _)| name == "manifest.json").unwrap().1;
    let mut manifest: Value = serde_json::from_slice(bytes).unwrap();
    let entry = manifest["entries"].as_array_mut().unwrap().iter_mut()
        .find(|entry| entry["path"] == "preassembly.json").unwrap();
    entry["size"] = json!(size);
    entry["sha256"] = json!(hash);
    *bytes = serde_json::to_vec(&manifest).unwrap();
    write_zip(&bad, &invalid);
    assert!(f.state.import_preassembly_package(&bad, true).is_err());
    assert!(f.state.list_preassembly_workspaces().unwrap().is_empty());
    assert_eq!(fs::read_dir(f._dir.path().join("preassemblies/staging")).unwrap().count(), 0);
}

#[test]
fn duplicate_import_reuses_local_edits_and_forced_copy_stays_independent() {
    let f = Fixture::new();
    let first = f.import();
    f.state.with_workspace(&first.workspace_id, |db| db.update_preassembly_meta(UpdatePreassemblyMetaInput {
        overrides: None, title: Some("Local edits".into()), active_preset_id: None, update_active_preset: false,
    })).unwrap();
    let again = f.import();
    assert_eq!(again.workspace_id, first.workspace_id);
    assert_eq!(again.title, "Local edits");
    assert_eq!(again.active_preset_id, first.active_preset_id);
    assert_eq!(again.local_revision, first.local_revision + 1);
    assert!(again.last_opened_at >= first.last_opened_at);
    assert_eq!(f.state.list_preassembly_workspaces().unwrap().len(), 1);
    let copy = f.state.import_preassembly_package(&f.path, true).unwrap();
    assert_ne!(copy.workspace_id, first.workspace_id);
    assert_eq!(copy.title, first.title);
    assert_eq!(copy.package_id, first.package_id);
    assert_eq!(copy.local_revision, first.local_revision);
    let inspection = f.state.inspect_preassembly_package(&f.path).unwrap();
    assert!(inspection.existing_by_package.is_some());
    assert_eq!(inspection.existing_by_project.len(), 2);

    let master = Database::open(&f._dir.path().join("tmanual.db")).unwrap();
    let restarted = AppState::from_master(master);
    let state = restarted.with_workspace(&first.workspace_id, |db| db.preassembly_state(false)).unwrap();
    assert_eq!(state.summary.title, "Local edits");
}

#[test]
fn draft_and_invalid_mutations_leave_persistent_data_consistent() {
    let f = Fixture::new();
    let master = f._dir.path().join("tmanual.db");
    let bytes = fs::read(&master).unwrap();
    assert!(f.state.load_pm_preassembly_draft().unwrap().is_none());
    for ids in [vec![], vec![f.first, i64::MAX]] {
        assert!(f.state.export_preassembly_from_master(export_input(&f.path, ids)).is_err());
    }
    let draft = f.state.save_pm_preassembly_draft(PmPreassemblyDraft {
        title: "草稿".into(), selected_node_ids: vec![f.first], active_preset_id: Some(f.preset_id),
        overrides: VariableValues::from([(f.var_id.to_string(), "value".into())]),
        notes: vec![draft_note("draft", "global", None)], updated_at: String::new(),
    }).unwrap();
    let loaded = f.state.load_pm_preassembly_draft().unwrap().unwrap();
    assert_eq!(serde_json::to_value(&draft).unwrap(), serde_json::to_value(&loaded).unwrap());
    assert!(!loaded.updated_at.is_empty());
    f.state.clear_pm_preassembly_draft().unwrap();
    f.state.clear_pm_preassembly_draft().unwrap();
    assert!(f.state.load_pm_preassembly_draft().unwrap().is_none());
    assert_eq!(fs::read(master).unwrap(), bytes);

    let workspace = f.import();
    f.state.with_workspace(&workspace.workspace_id, |db| {
        for (kind, status, preference) in [
            ("other", "pending", "before"), ("global", "invalid", "before"), ("gap", "pending", "middle"),
        ] {
            assert!(db.upsert_preassembly_note(UpsertPreassemblyNoteInput {
                id: None, kind: kind.into(), node_id: None, parent_id: None, after_node_id: None, before_node_id: None,
                anchor_preference: Some(preference.into()), sort_order: None, body: "invalid".into(),
                status: Some(status.into()), reply: None,
            }).is_err());
        }
        assert!(db.set_preassembly_overrides(VariableValues::from([
            (f.var_id.to_string(), "would replace existing override".into()), (i64::MAX.to_string(), "missing".into()),
        ])).is_err());
        assert!(db.update_preassembly_meta(UpdatePreassemblyMetaInput {
            title: Some("partial change".into()), active_preset_id: None, update_active_preset: true,
            overrides: Some(VariableValues::from([(i64::MAX.to_string(), "missing".into())])),
        }).is_err());
        let unchanged = db.preassembly_summary()?;
        assert_eq!(unchanged.active_preset_id, workspace.active_preset_id);
        assert_eq!(unchanged.title, workspace.title);
        assert_eq!(unchanged.local_revision, workspace.local_revision);
        assert!(db.set_preassembly_node_task(f.first, None, Some("invalid".into())).is_err());
        assert!(db.delete_preassembly_note("unknown").is_err());
        let state = db.preassembly_state(false)?;
        assert_eq!(state.summary.local_revision, workspace.local_revision);
        assert_eq!(state.overrides[&f.var_id.to_string()], "one-off");
        assert_eq!(state.notes.len(), 3);
        Ok(())
    }).unwrap();
}

#[test]
fn deleting_the_active_project_preset_clears_only_its_temporary_values() {
    let f = Fixture::new();
    let workspace = f.import();
    let target = WorkspaceTarget::Preassembly { id: workspace.workspace_id };
    f.state.with_db_write(&target, |db| {
        let spare = db.create_preset("Unused preset".into(), None, None)?;
        db.delete_preassembly_preset(spare.id)?;
        let view = db.preassembly_details(false)?;
        assert_eq!(view.summary.active_preset_id, Some(f.preset_id));
        assert_eq!(view.overrides[&f.var_id.to_string()], "one-off");
        db.delete_preassembly_preset(f.preset_id)
    }).unwrap();
    f.state.with_db_read(&target, |db| {
        let view = db.preassembly_details(false)?;
        assert_eq!(view.summary.active_preset_id, None);
        assert!(view.overrides.is_empty());
        assert_eq!(view.summary.local_revision, workspace.local_revision + 1);
        Ok(())
    }).unwrap();
}

#[test]
fn multilingual_package_round_trip_preserves_custom_languages_and_fragments() {
    let dir = TestDir::new();
    let db = Database::open(&dir.path().join("master.db")).unwrap();
    let node = chapter(&db, None, "Translated", NodeKind::Normal);
    db.upsert_language(UpsertLanguageInput {
        code: "de".into(), name: "Deutsch".into(), short_label: Some("DE".into()), sort_order: Some(2),
    }).unwrap();
    let contents: [(&str, &[u8]); 3] = [
        ("zh", br"{\rtf1 Default}"),
        ("en", br"{\rtf1 English}"),
        ("de", br"{\rtf1 Deutsch}"),
    ];
    let ids: Vec<_> = contents.iter().map(|(lang, raw)| {
        db.save_fragment_for_lang(node, Some(lang), raw, None, vec![], vec![]).unwrap().fragment.id
    }).collect();
    let state = AppState::from_master(db);
    let path = dir.path().join("multilingual.tmpre");
    state.export_preassembly_from_master(export_input(&path, vec![node])).unwrap();
    let inspection = state.inspect_preassembly_package(&path).unwrap();
    assert_eq!((inspection.node_count, inspection.fragment_count), (1, 3));
    let workspace = state.import_preassembly_package(&path, false).unwrap();
    state.with_workspace(&workspace.workspace_id, |db| {
        let view = db.preassembly_state_for_lang(false, Some("de"))?;
        assert_eq!(view.nodes[0].available_langs, ["zh", "en", "de"]);
        assert_eq!(view.nodes[0].plain_preview, "Deutsch");
        let details = db.preassembly_details(false)?;
        assert!(details.nodes.is_empty());
        assert_eq!(details.summary.total_node_count, 1);
        assert_eq!(details.node_tasks[0].node_id, node);
        assert_eq!(details.summary.last_opened_at, view.summary.last_opened_at);
        let german = db.list_languages()?.into_iter().find(|l| l.code == "de").unwrap();
        assert_eq!((german.name.as_str(), german.short_label.as_str(), german.sort_order, german.fragment_count),
            ("Deutsch", "DE", 2, 1));
        for ((lang, raw), id) in contents.into_iter().zip(ids) {
            assert_eq!(db.get_fragment_for_lang(node, Some(lang))?.unwrap().id, id);
            assert_eq!(db.raw_fragment_for_lang(node, Some(lang))?, raw);
        }
        Ok(())
    }).unwrap();
}

#[test]
fn legacy_package_without_language_fields_imports_default_fragments() {
    let f = Fixture::new();
    let mut entries = zip_entries(&f.path);
    edit_package_document(&mut entries, |document| {
        document.as_object_mut().unwrap().remove("languages").unwrap();
        for fragment in document["fragments"].as_array_mut().unwrap() {
            fragment.as_object_mut().unwrap().remove("lang").unwrap();
        }
    });
    write_zip(&f.path.with_file_name("legacy.tmpre"), &entries);
    let workspace = f.state.import_preassembly_package(&f.path.with_file_name("legacy.tmpre"), false).unwrap();
    f.state.with_workspace(&workspace.workspace_id, |db| {
        assert_eq!(db.get_fragment(f.first)?.unwrap().lang, "zh");
        assert_eq!(db.raw_fragment(f.first)?, RTF);
        assert_eq!(db.list_languages()?.len(), 6);
        Ok(())
    }).unwrap();
}

fn edit_package_document(entries: &mut [(String, Vec<u8>)], edit: impl FnOnce(&mut Value)) {
    let bytes = &mut entries.iter_mut().find(|(name, _)| name == "preassembly.json").unwrap().1;
    let mut document: Value = serde_json::from_slice(bytes).unwrap();
    edit(&mut document);
    *bytes = serde_json::to_vec(&document).unwrap();
    let size = bytes.len();
    let hash = sha256(bytes);
    let bytes = &mut entries.iter_mut().find(|(name, _)| name == "manifest.json").unwrap().1;
    let mut manifest: Value = serde_json::from_slice(bytes).unwrap();
    let entry = manifest["entries"].as_array_mut().unwrap().iter_mut()
        .find(|entry| entry["path"] == "preassembly.json").unwrap();
    entry["size"] = json!(size);
    entry["sha256"] = json!(hash);
    *bytes = serde_json::to_vec(&manifest).unwrap();
}

#[test]
fn package_round_trips_layout_columns_and_defaults_legacy_nodes() {
    let f = Fixture::new();
    f.state.with_db_write(&WorkspaceTarget::Master, |db| {
        db.update_node(UpdateNodeInput {
            id: f.first, layout_columns: Some(2), title: None, kind: None, condition_note: None, tags: None,
        
        platform_id: None,
    })
    }).unwrap();
    let path = f.path.with_file_name("columns.tmpre");
    f.state.export_preassembly_from_master(export_input(&path, vec![f.first])).unwrap();
    let workspace = f.state.import_preassembly_package(&path, false).unwrap();
    f.state.with_workspace(&workspace.workspace_id, |db| {
        assert_eq!(db.node_layout_columns(f.root)?, 1);
        assert_eq!(db.node_layout_columns(f.first)?, 2);
        Ok(())
    }).unwrap();

    let mut entries = zip_entries(&path);
    edit_package_document(&mut entries, |document| {
        for node in document["nodes"].as_array_mut().unwrap() {
            let columns = node.as_object_mut().unwrap().remove("layoutColumns").unwrap();
            assert_eq!(columns, if node["id"] == f.first { 2 } else { 1 });
        }
    });
    let legacy_path = f.path.with_file_name("legacy-columns.tmpre");
    write_zip(&legacy_path, &entries);
    let legacy = f.state.import_preassembly_package(&legacy_path, true).unwrap();
    f.state.with_workspace(&legacy.workspace_id, |db| {
        assert_eq!(db.node_layout_columns(f.first)?, 1);
        Ok(())
    }).unwrap();

    edit_package_document(&mut entries, |document| document["nodes"][0]["layoutColumns"] = json!(3));
    let invalid_path = f.path.with_file_name("invalid-columns.tmpre");
    write_zip(&invalid_path, &entries);
    let error = f.state.import_preassembly_package(&invalid_path, true).unwrap_err();
    assert_eq!(error.message, "章节分栏仅支持单栏(1)或两栏(2)");
}

#[test]
fn opening_existing_preassembly_workspace_migrates_missing_layout_columns() {
    let f = Fixture::new();
    let workspace = f.import();
    let db_path = f._dir.path().join("preassemblies").join(&workspace.workspace_id).join("workspace.db");

    // Simulate a pre-upgrade local preassembly workspace database lacking nodes.layout_columns.
    let restarted_before = {
        let conn = rusqlite::Connection::open(&db_path).unwrap();
        conn.execute_batch("PRAGMA foreign_keys = OFF; ALTER TABLE nodes DROP COLUMN layout_columns;").unwrap();
        let master = Database::open(&f._dir.path().join("tmanual.db")).unwrap();
        AppState::from_master(master)
    };

    let nodes = restarted_before
        .with_workspace(&workspace.workspace_id, |db| db.list_nodes())
        .unwrap();
    assert!(!nodes.is_empty());
    assert!(nodes.iter().all(|node| node.layout_columns == 1));
}

#[test]
fn preassembly_export_and_import_only_non_default_platform_preserves_platform_and_default() {
    let f = Fixture::new();
    let custom = f.state.with_db_write(&WorkspaceTarget::Master, |db| {
        db.create_platform(CreatePlatformInput {
            name: "出口TE平台".into(),
            code: Some("TE".into()),
            description: Some("测试自定义平台".into()),
            color: Some("indigo".into()),
            is_default: Some(false),
        })
    }).unwrap();
    let te_chapter = f.state.with_db_write(&WorkspaceTarget::Master, |db| {
        db.create_node(CreateNodeInput {
            parent_id: None,
            platform_id: Some(custom.id),
            kind: None,
            layout_columns: None,
            title: "TE专属章节".into(),
            condition_note: None,
            tags: None,
        })
    }).unwrap();

    let pkg_path = f.path.with_file_name("te-only.tmpre");
    f.state.export_preassembly_from_master(ExportPreassemblyFromMasterInput {
        title: "TE单平台预组".into(),
        selected_node_ids: vec![te_chapter.id],
        active_preset_id: None,
        overrides: Default::default(),
        notes: vec![],
        target_path: pkg_path.to_string_lossy().into_owned(),
    }).unwrap();

    let imported = f.state.import_preassembly_package(&pkg_path, true).unwrap();
    f.state.with_workspace(&imported.workspace_id, |db| {
        let platforms = db.list_platforms()?;
        assert_eq!(platforms.len(), 1);
        assert_eq!(platforms[0].id, custom.id);
        assert_eq!(platforms[0].name, "出口TE平台");
        assert!(platforms[0].is_default);
        let nodes = db.list_nodes()?;
        assert_eq!(nodes.len(), 1);
        assert_eq!(nodes[0].platform_id, custom.id);
        Ok(())
    }).unwrap();
}

#[test]
fn package_rejects_wrong_image_identity_and_language_aliases_before_installation() {
    let f = Fixture::new();
    for case in ["parallelImages", "previewAssets", "language"] {
        let mut entries = zip_entries(&f.path);
        edit_package_document(&mut entries, |document| {
            if case == "language" {
                document["fragments"][0]["lang"] = json!(" ZH ");
            } else {
                assert!(document[case][0]["contentHash"].is_string());
                document[case][0]["contentHash"] = json!("a".repeat(64));
            }
        });
        let path = f.path.with_file_name(format!("{case}.tmpre"));
        write_zip(&path, &entries);
        assert!(f.state.import_preassembly_package(&path, true).is_err(), "{case}");
        assert!(f.state.list_preassembly_workspaces().unwrap().is_empty());
    }
}
