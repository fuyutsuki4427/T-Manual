use super::store::{CaptureStore, DraftContent};
use super::{ContinuousCaptureManager, UPDATED};
use crate::clipboard::{HTML_FORMAT, RTF_FORMAT};
use crate::commands::AppState;
use crate::db::{
    languages::normalize_lang, nodes::ensure_node, parallel_images::NewParallelImage, Database,
};
use crate::error::{AppError, Result};
use crate::html_preview;
use crate::models::*;
use std::collections::{HashMap, HashSet};
use tauri::{AppHandle, Emitter};

#[derive(Default)]
struct Written {
    created_node_ids: Vec<i64>,
    updated_node_ids: Vec<i64>,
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
        if selected.as_ref().is_some_and(|ids| ids.len() != items.len()) {
            return Err(AppError::invalid("所选采集项已变化，请刷新整理台后重试。"));
        }
        let preassembly = matches!(input.target, WorkspaceTarget::Preassembly { .. });
        let committed_lang = normalize_lang(input.lang.as_deref());
        let lang = Some(committed_lang.as_str());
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
                let target_key = db.target_key(&input.target)?;
                check_targets(&input, &items, &target_key)?;
                let written = match input.mode {
                    CommitCaptureMode::CreateChildren => {
                        write_items_create_children(db, store, items, input.target_parent_id, input.target_platform_id, lang)?
                    }
                    CommitCaptureMode::BindExisting => {
                        let fallback_target = input.target_node_id.or(input.target_parent_id);
                        write_items_bind_existing(db, store, items, fallback_target, input.review.as_ref(), &committed_lang)?
                    }
                };
                if preassembly
                    && (!written.created_node_ids.is_empty() || !written.updated_node_ids.is_empty())
                {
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

        state.clear_pictures(&input.target);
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
            updated_node_ids: written.updated_node_ids,
            lang: committed_lang,
            attached_image_count: written.attached_image_count,
            skipped_count: written.skipped_count,
            warnings,
            nodes,
            state: view,
        })
    }
}

fn check_targets(
    input: &CommitCaptureSessionInput,
    items: &[CaptureDraftItemDto],
    key: &str,
) -> Result<()> {
    if input.review.as_ref().is_some_and(|review| review.target_key != key) {
        return Err(AppError::invalid("工作区已切换，请重新确认采集目标。"));
    }
    for item in items {
        let scope = match item.target_mode {
            CaptureItemTargetMode::Chapter if input.mode == CommitCaptureMode::BindExisting
                && item.bind_to_node_id.is_some() => item.bind_target_key.as_deref(),
            CaptureItemTargetMode::AttachParallelImage if item.attach_to_item_id.is_none()
                && item.attach_to_node_id.is_some() => item.attach_target_key.as_deref(),
            _ => continue,
        };
        if scope.is_some_and(|value| value != key) || (scope.is_none() && input.review.is_some()) {
            return Err(AppError::invalid(format!(
                "「{}」的目标来自其他工作区或旧版暂存。请选择要写入的目标章节，或先清除绑定。",
                item.title
            )));
        }
    }
    Ok(())
}

fn save_rtf_content(
    db: &Database,
    node_id: i64,
    lang: Option<&str>,
    content: DraftContent,
) -> Result<Vec<String>> {
    let raw = content.raw_rtf.ok_or_else(|| AppError::new("DATABASE_ERROR", "采集条目缺少 RTF 数据"))?;
    let mut formats = vec![RTF_FORMAT.into()];
    // save_fragment_for_lang reparses the RTF and returns its parser warnings.
    let mut warnings = Vec::new();
    let preview = content.raw_html.as_deref().and_then(|html| {
        formats.push(HTML_FORMAT.into());
        let preview = html_preview::capture(html);
        if preview.is_none() {
            warnings.push("Clipboard HTML has invalid CF_HTML offsets or text".into());
        }
        preview
    });
    Ok(db.save_fragment_for_lang(node_id, lang, &raw, preview, formats, warnings)?.warnings)
}

fn write_attachments(
    db: &Database,
    store: &CaptureStore,
    attachments: Vec<(CaptureDraftItemDto, Option<i64>)>,
    written_by_item: &HashMap<String, i64>,
    fallback_node_id: Option<i64>,
    result: &mut Written,
) -> Result<()> {
    let conn = db.connection()?;
    for (item, previous_node) in attachments {
        let has_explicit_item = item.attach_to_item_id.is_some();
        let has_explicit_node = item.attach_to_node_id.is_some();
        let explicit_item = item.attach_to_item_id.as_ref().and_then(|id| written_by_item.get(id)).copied();
        let mut destination = explicit_item;
        if destination.is_none() && !has_explicit_item {
            if let Some(id) = item.attach_to_node_id {
                let exists: bool = conn.query_row("SELECT EXISTS(SELECT 1 FROM nodes WHERE id = ?1)", [id], |row| row.get(0))?;
                destination = exists.then_some(id);
            }
        }
        if destination.is_none() && has_explicit_item {
            result.skipped_count += 1;
            result.warnings.push(format!("「{}」关联的章节条目本次未入库，图片已保留在采集列表中", item.title));
            continue;
        }
        if destination.is_none() && has_explicit_node {
            result.skipped_count += 1;
            result.warnings.push(format!("「{}」指定的挂载章节不存在，图片已保留在采集列表中", item.title));
            continue;
        }
        let destination = destination.or(previous_node).or(fallback_node_id);
        if let Some(node_id) = destination {
            let content = store.content(&item)?;
            attach(db, &item, content, node_id)?;
            result.attached_image_count += 1;
            result.cleared_ids.push(item.id);
        } else {
            result.skipped_count += 1;
            result.warnings.push(format!("「{}」没有可附加的章节，图片已保留在采集列表中", item.title));
        }
    }
    Ok(())
}

fn write_items_create_children(
    db: &Database,
    store: &CaptureStore,
    items: Vec<CaptureDraftItemDto>,
    target_parent_id: Option<i64>,
    target_platform_id: Option<i64>,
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
        let content = store.content(&item)?;
        let node = db.create_node(CreateNodeInput {
            layout_columns: None,
            parent_id,
            kind: Some(kind),
            title: if item.title.trim().is_empty() { item.suggested_title.clone() } else { item.title.clone() },
            condition_note: Some(item.condition_note.clone()),
            tags: Some(item.tags.clone()),
        
            platform_id: if parent_id.is_none() { target_platform_id } else { None },
    })?;
        if item.content_kind == CaptureContentKind::PureImage {
            attach(db, &item, content, node.id)?;
            result.attached_image_count += 1;
        } else {
            result.warnings.extend(save_rtf_content(db, node.id, lang, content)?);
        }
        parents.push((depth, node.id));
        created.insert(item.id.clone(), node.id);
        result.created_node_ids.push(node.id);
        result.cleared_ids.push(item.id);
    }

    write_attachments(db, store, attachments, &created, target_parent_id, &mut result)?;
    Ok(result)
}

fn write_items_bind_existing(
    db: &Database,
    store: &CaptureStore,
    items: Vec<CaptureDraftItemDto>,
    fallback_target_id: Option<i64>,
    review: Option<&CaptureCommitReview>,
    lang: &str,
) -> Result<Written> {
    let conn = db.connection()?;
    if let Some(id) = fallback_target_id {
        ensure_node(conn, id)?;
    }

    let chapter_items_count = items
        .iter()
        .filter(|item| item.target_mode == CaptureItemTargetMode::Chapter)
        .count();

    let mut resolved_targets: HashMap<String, i64> = HashMap::new();
    let mut seen_rtf_targets: HashMap<i64, String> = HashMap::new();
    let mut occupied = HashSet::new();
    let mut slot = conn.prepare_cached(
        "SELECT 1 FROM fragments WHERE node_id = ?1 AND lang = ?2",
    )?;
    for item in &items {
        if item.target_mode != CaptureItemTargetMode::Chapter {
            continue;
        }
        let dest_node_id = match item.bind_to_node_id {
            Some(id) => Some(id),
            None if chapter_items_count == 1 => fallback_target_id,
            None => {
                return Err(AppError::invalid(
                    "批量写入已有章节时，请先为每条采集项指定目标章节（或仅勾选单条再导入）",
                ));
            }
        };
        let Some(dest_node_id) = dest_node_id else {
            return Err(AppError::invalid("请选择要写入的目标章节"));
        };
        ensure_node(conn, dest_node_id).map_err(|_| {
            AppError::new(
                "NOT_FOUND",
                format!("「{}」绑定的目标章节（ID: {}）不存在或已被删除", item.title, dest_node_id),
            )
        })?;
        if item.content_kind != CaptureContentKind::PureImage {
            if slot.exists(rusqlite::params![dest_node_id, lang])? {
                occupied.insert(dest_node_id);
            }
            if let Some(prev_title) = seen_rtf_targets.insert(dest_node_id, item.title.clone()) {
                return Err(AppError::invalid(format!(
                    "多条采集项（「{}」与「{}」）指向同一个目标章节，请调整目标章节后再入库",
                    prev_title, item.title
                )));
            }
        }
        resolved_targets.insert(item.id.clone(), dest_node_id);
    }
    if review.is_some_and(|r| r.overwrite_node_ids != occupied) {
        return Err(AppError::invalid("目标语种已有内容或覆盖范围已变化，请刷新后重新确认。"));
    }

    let mut result = Written::default();
    let mut written_by_item: HashMap<String, i64> = HashMap::new();
    let mut last_written_node_id: Option<i64> = None;
    let mut attachments = Vec::new();
    for item in items {
        match (item.target_mode, item.content_kind) {
            (CaptureItemTargetMode::Discard, _) => {
                result.skipped_count += 1;
                result.cleared_ids.push(item.id);
                continue;
            }
            (CaptureItemTargetMode::AttachParallelImage, CaptureContentKind::PureImage) => {
                attachments.push((item, last_written_node_id));
                continue;
            }
            (CaptureItemTargetMode::AttachParallelImage, _) => {
                result.skipped_count += 1;
                result.warnings.push(format!("「{}」需要作为章节提交，已保留在采集列表中", item.title));
                continue;
            }
            (CaptureItemTargetMode::Chapter, _) => {}
        }

        let dest_node_id = *resolved_targets
            .get(&item.id)
            .ok_or_else(|| AppError::invalid("请选择要写入的目标章节"))?;
        let content = store.content(&item)?;
        if item.content_kind == CaptureContentKind::PureImage {
            attach(db, &item, content, dest_node_id)?;
            result.attached_image_count += 1;
        } else {
            result.warnings.extend(save_rtf_content(db, dest_node_id, Some(lang), content)?);
            result.updated_node_ids.push(dest_node_id);
        }
        written_by_item.insert(item.id.clone(), dest_node_id);
        last_written_node_id = Some(dest_node_id);
        result.cleared_ids.push(item.id);
    }

    write_attachments(db, store, attachments, &written_by_item, fallback_target_id, &mut result)?;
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
