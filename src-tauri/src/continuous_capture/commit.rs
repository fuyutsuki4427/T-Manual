use super::store::{CaptureStore, DraftContent};
use super::{ContinuousCaptureManager, UPDATED};
use crate::clipboard::{HTML_FORMAT, RTF_FORMAT};
use crate::commands::AppState;
use crate::db::{nodes::ensure_node, parallel_images::NewParallelImage, Database};
use crate::error::{AppError, Result};
use crate::html_preview;
use crate::models::*;
use std::collections::{HashMap, HashSet};
use tauri::{AppHandle, Emitter};

#[derive(Default)]
struct Written {
    created_node_ids: Vec<i64>,
    attached_image_count: usize,
    skipped_count: usize,
    warnings: Vec<String>,
    cleared_ids: Vec<String>,
}

impl ContinuousCaptureManager {
    pub fn commit(
        &self,
        app: Option<&AppHandle>,
        state: &AppState,
        input: CommitCaptureSessionInput,
    ) -> Result<CommitCaptureResult> {
        let mut session = self.lock()?;
        let store = session.store(&self.path)?;
        let selected = input.item_ids.as_ref().map(|ids| ids.iter().collect::<HashSet<_>>());
        let items: Vec<_> = store.list()?.into_iter()
            .filter(|item| selected.as_ref().is_none_or(|ids| ids.contains(&item.id)))
            .collect();
        let preassembly = matches!(input.target, WorkspaceTarget::Preassembly { .. });
        let lang = input.lang.as_deref();
        let clear = input.clear_committed.unwrap_or(true);
        let (written, nodes) = if items.is_empty() {
            (Written::default(), state.with_db_read(&input.target, |db| db.list_nodes_for_lang(lang))?)
        } else {
            state.with_db_write(&input.target, |db| {
                // The workspace and staging use file-backed rollback journals, so clearing
                // completed drafts can participate in the same SQLite commit.
                if clear {
                    db.attach_capture_staging(&self.path)?;
                }
                let conn = db.connection()?;
                let tx = if preassembly { None } else { Some(conn.unchecked_transaction()?) };
                let written = write_items(db, store, items, input.target_parent_id, lang)?;
                if preassembly && !written.created_node_ids.is_empty() {
                    db.ensure_preassembly_node_tasks()?;
                }
                if clear {
                    let mut delete = conn.prepare("DELETE FROM capture_staging.capture_draft_items WHERE id = ?1")?;
                    for id in &written.cleared_ids {
                        delete.execute([id])?;
                    }
                }
                let nodes = db.list_nodes_for_lang(lang)?;
                if let Some(tx) = tx {
                    tx.commit()?;
                }
                Ok((written, nodes))
            })?
        };

        if let Ok(mut pictures) = state.pictures.lock() {
            let prefix = format!("{}:", input.target.cache_key());
            pictures.retain(|(key, _)| !key.starts_with(&prefix));
        }
        session.view.target = input.target;
        let mut warnings = written.warnings;
        let view = self.snapshot(state, &mut session)?;
        if let Some(app) = app {
            if let Err(error) = app.emit(UPDATED, &view) {
                warnings.push(format!("采集已提交，状态通知发送失败：{error}"));
            }
        }
        Ok(CommitCaptureResult {
            created_node_ids: written.created_node_ids,
            attached_image_count: written.attached_image_count,
            skipped_count: written.skipped_count,
            warnings,
            nodes,
            state: view,
        })
    }
}

fn write_items(
    db: &Database,
    store: &CaptureStore,
    items: Vec<CaptureDraftItemDto>,
    target_parent_id: Option<i64>,
    lang: Option<&str>,
) -> Result<Written> {
    let conn = db.connection()?;
    if let Some(id) = target_parent_id {
        ensure_node(conn, id)?;
    }

    let mut result = Written::default();
    let mut parents: Vec<(i64, i64)> = Vec::new();
    let mut created = HashMap::new();
    let mut attachments = Vec::new();
    for item in items {
        match (item.target_mode, item.content_kind) {
            (CaptureItemTargetMode::Discard, _) => {
                result.skipped_count += 1;
                result.cleared_ids.push(item.id);
                continue;
            }
            (CaptureItemTargetMode::AttachParallelImage, CaptureContentKind::PureImage) => {
                attachments.push((item, result.created_node_ids.last().copied()));
                continue;
            }
            (CaptureItemTargetMode::AttachParallelImage, _) => {
                result.skipped_count += 1;
                result.warnings.push(format!("「{}」需要作为章节提交，已保留在采集列表中", item.title));
                continue;
            }
            (CaptureItemTargetMode::Chapter, _) => {}
        }

        let depth = item.depth.clamp(0, 4);
        while parents.last().is_some_and(|&(d, _)| d >= depth) {
            parents.pop();
        }
        let parent_id = parents.last().map(|&(_, id)| id).or(target_parent_id);
        let mut kind = item.node_kind;
        if parent_id.is_none() && kind == NodeKind::Parallel {
            kind = NodeKind::Normal;
            result.warnings.push(format!("「{}」没有父章节，已改为普通章节", item.title));
        }
        let content = store.content(&item.id)?;
        let node = db.create_node(CreateNodeInput {
            parent_id,
            kind: Some(kind),
            title: if item.title.trim().is_empty() { item.suggested_title.clone() } else { item.title.clone() },
            condition_note: Some(item.condition_note.clone()),
            tags: Some(item.tags.clone()),
        })?;
        if item.content_kind == CaptureContentKind::PureImage {
            attach(db, &item, content, node.id)?;
            result.attached_image_count += 1;
        } else {
            let raw = content.raw_rtf.ok_or_else(|| AppError::new("DATABASE_ERROR", "采集条目缺少 RTF 数据"))?;
            let mut formats = vec![RTF_FORMAT.into()];
            // save_fragment reparses the RTF and returns its parser warnings.
            let mut warnings = Vec::new();
            let preview = content.raw_html.as_deref().and_then(|html| {
                formats.push(HTML_FORMAT.into());
                let preview = html_preview::capture(html);
                if preview.is_none() {
                    warnings.push("Clipboard HTML has invalid CF_HTML offsets or text".into());
                }
                preview
            });
            result.warnings.extend(db.save_fragment_for_lang(node.id, lang, &raw, preview, formats, warnings)?.warnings);
        }
        parents.push((depth, node.id));
        created.insert(item.id.clone(), node.id);
        result.created_node_ids.push(node.id);
        result.cleared_ids.push(item.id);
    }

    for (item, previous_node) in attachments {
        let explicit_item = item.attach_to_item_id.as_ref().and_then(|id| created.get(id)).copied();
        let mut destination = explicit_item;
        if destination.is_none() {
            if let Some(id) = item.attach_to_node_id {
                let exists: bool = conn.query_row("SELECT EXISTS(SELECT 1 FROM nodes WHERE id = ?1)", [id], |row| row.get(0))?;
                destination = exists.then_some(id);
            }
        }
        let destination = destination.or(previous_node).or(target_parent_id);
        if let Some(node_id) = destination {
            let content = store.content(&item.id)?;
            attach(db, &item, content, node_id)?;
            result.attached_image_count += 1;
            result.cleared_ids.push(item.id);
        } else {
            result.skipped_count += 1;
            result.warnings.push(format!("「{}」没有可附加的章节，图片已保留在采集列表中", item.title));
        }
    }
    Ok(result)
}

fn attach(db: &Database, item: &CaptureDraftItemDto, content: DraftContent, node_id: i64) -> Result<()> {
    let mime = item.image_mime.clone().ok_or_else(|| AppError::new("DATABASE_ERROR", "采集图片缺少 MIME 类型"))?;
    let data = content.image_bytes.ok_or_else(|| AppError::new("DATABASE_ERROR", "采集条目缺少图片数据"))?;
    db.add_parallel_images_batch(node_id, vec![NewParallelImage {
        mime,
        width: item.image_width,
        height: item.image_height,
        data,
        note: item.image_note.clone(),
    }])?;
    Ok(())
}
