use super::heuristics::{classify_rtf_content, recompute_sequence_depths, suggest_title};
use crate::clipboard::{image::CapturedImage, ClipboardCapture};
use crate::db::{json_column, nodes::normalize_tags, now, open_connection};
use crate::error::{AppError, Result};
use crate::html_preview;
use crate::models::*;
use crate::rtf;
use base64::{engine::general_purpose::STANDARD, Engine};
use rusqlite::{params, Connection, OptionalExtension, Row};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

const INVALID_HTML: &str = "Clipboard HTML has invalid CF_HTML offsets or text";
static NEXT_ID: AtomicU64 = AtomicU64::new(0);

pub(super) struct DraftContent {
    pub raw_rtf: Option<Vec<u8>>,
    pub raw_html: Option<Vec<u8>>,
    pub image_bytes: Option<Vec<u8>>,
    pub plain_text: String,
    pub warnings: Vec<String>,
}

pub(super) struct NewDraft {
    pub item: CaptureDraftItemDto,
    pub content: DraftContent,
}

impl NewDraft {
    fn new(
        content_kind: CaptureContentKind,
        content_hash: String,
        target_mode: CaptureItemTargetMode,
        content: DraftContent,
    ) -> Self {
        let id = format!(
            "cap_{}_{}",
            chrono::Utc::now().timestamp_millis(),
            NEXT_ID.fetch_add(1, Ordering::Relaxed)
        );
        let title = suggest_title(&content.plain_text, content_kind);
        Self {
            item: CaptureDraftItemDto {
                id,
                sort_order: 0,
                captured_at: now(),
                content_kind,
                content_hash,
                suggested_title: title.clone(),
                title,
                inferred_depth: 0,
                depth: 0,
                node_kind: NodeKind::Normal,
                target_mode,
                attach_to_item_id: None,
                attach_to_node_id: None,
                attach_target_key: None,
                bind_to_node_id: None,
                bind_target_key: None,
                tags: Vec::new(),
                condition_note: String::new(),
                image_note: String::new(),
                plain_excerpt: content.plain_text.trim().chars().take(240).collect(),
                rtf_bytes_len: content.raw_rtf.as_ref().map(|raw| raw.len() as i64),
                has_tables: false,
                has_floating_tables: false,
                has_group_shapes: false,
                has_pictures: false,
                image_mime: None,
                image_width: None,
                image_height: None,
                image_bytes_len: content.image_bytes.as_ref().map(|bytes| bytes.len() as i64),
                duplicate_in_session_of_id: None,
                duplicate_in_library: Vec::new(),
            },
            content,
        }
    }

    pub fn rtf(capture: ClipboardCapture) -> Self {
        let parsed = rtf::parse(&capture.rtf);
        let plain_text = parsed.plain_text();
        let meta = parsed.meta;
        let kind = classify_rtf_content(&plain_text, &meta);
        let hash = hex::encode(Sha256::digest(&capture.rtf));
        let mut warnings = capture.warnings;
        warnings.extend(meta.parse_warnings);
        let mut draft = Self::new(kind, hash, CaptureItemTargetMode::Chapter, DraftContent {
            raw_rtf: Some(capture.rtf),
            raw_html: capture.html,
            image_bytes: None,
            plain_text,
            warnings,
        });
        draft.item.has_tables = meta.has_tables;
        draft.item.has_floating_tables = meta.has_floating_tables;
        draft.item.has_group_shapes = meta.has_group_shapes;
        draft.item.has_pictures = meta.has_pictures;
        draft
    }

    pub fn image(image: CapturedImage) -> Self {
        let hash = hex::encode(Sha256::digest(&image.data));
        let mut draft = Self::new(CaptureContentKind::PureImage, hash, CaptureItemTargetMode::AttachParallelImage, DraftContent {
            raw_rtf: None,
            raw_html: None,
            image_bytes: Some(image.data),
            plain_text: String::new(),
            warnings: Vec::new(),
        });
        draft.item.image_mime = Some(image.mime);
        draft.item.image_width = image.width;
        draft.item.image_height = image.height;
        draft
    }
}

pub(super) struct CaptureStore(Connection);

struct Metadata {
    item: CaptureDraftItemDto,
    manual_depth: bool,
}

fn missing_item(id: &str) -> AppError {
    AppError::new("NOT_FOUND", format!("采集条目 {id} 不存在"))
}

fn read_item(row: &Row<'_>) -> rusqlite::Result<Metadata> {
    let mut item: CaptureDraftItemDto = json_column(row, 0)?;
    // Earlier WebViews and the Rust watcher persisted different key spellings.
    if let Some(id) = item.bind_target_key.as_deref().and_then(|s| s.strip_prefix("preassembly:")) {
        item.bind_target_key = Some(format!("pre_{id}"));
    }
    item.sort_order = row.get(1)?;
    Ok(Metadata { item, manual_depth: row.get(2)? })
}

const SELECT_ITEMS: &str = "SELECT metadata_json, sort_order, manual_depth FROM capture_draft_items";

impl CaptureStore {
    pub fn open(path: &Path) -> Result<Self> {
        let conn = open_connection(path)?;
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS capture_draft_items (
                id TEXT NOT NULL UNIQUE,
                sort_order INTEGER NOT NULL,
                manual_depth INTEGER NOT NULL DEFAULT 0,
                metadata_json TEXT NOT NULL,
                raw_rtf BLOB,
                raw_html BLOB,
                image_bytes BLOB,
                plain_text TEXT NOT NULL,
                warnings_json TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS capture_draft_order ON capture_draft_items(sort_order);",
        )?;
        Ok(Self(conn))
    }

    fn metadata(conn: &Connection) -> Result<Vec<Metadata>> {
        let mut stmt = conn.prepare(&format!("{SELECT_ITEMS} ORDER BY sort_order ASC, rowid ASC"))?;
        let items = stmt.query_map([], read_item)?.collect::<rusqlite::Result<_>>()?;
        Ok(items)
    }

    fn item(&self, id: &str) -> Result<Metadata> {
        self.0.query_row(&format!("{SELECT_ITEMS} WHERE id = ?1"), [id], read_item)
            .optional()?.ok_or_else(|| missing_item(id))
    }

    pub fn list(&self) -> Result<Vec<CaptureDraftItemDto>> {
        let mut first_by_hash = HashMap::new();
        Ok(Self::metadata(&self.0)?.into_iter().map(|metadata| {
            let mut item = metadata.item;
            let first = first_by_hash.entry(item.content_hash.clone()).or_insert_with(|| item.id.clone());
            item.duplicate_in_session_of_id = (*first != item.id).then(|| first.clone());
            item
        }).collect())
    }

    pub fn insert(&self, drafts: Vec<NewDraft>) -> Result<()> {
        let tx = self.0.unchecked_transaction()?;
        let start: i64 = tx.query_row(
            "SELECT coalesce(max(sort_order), -1) + 1 FROM capture_draft_items", [], |row| row.get(0),
        )?;
        for (index, draft) in drafts.into_iter().enumerate() {
            let content = draft.content;
            tx.execute(
                "INSERT INTO capture_draft_items (
                    id, sort_order, metadata_json, raw_rtf, raw_html, image_bytes, plain_text, warnings_json
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![draft.item.id, start + index as i64, serde_json::to_string(&draft.item)?,
                    content.raw_rtf, content.raw_html, content.image_bytes, content.plain_text,
                    serde_json::to_string(&content.warnings)?],
            )?;
        }
        Self::infer(&tx, false)?;
        tx.commit()?;
        Ok(())
    }

    pub fn undo(&self) -> Result<()> {
        let tx = self.0.unchecked_transaction()?;
        tx.execute(
            "DELETE FROM capture_draft_items WHERE rowid = (SELECT max(rowid) FROM capture_draft_items)",
            [],
        )?;
        Self::infer(&tx, false)?;
        tx.commit()?;
        Ok(())
    }

    pub fn delete(&self, ids: &[String]) -> Result<()> {
        let tx = self.0.unchecked_transaction()?;
        {
            let mut stmt = tx.prepare("DELETE FROM capture_draft_items WHERE id = ?1")?;
            for id in ids {
                stmt.execute([id])?;
            }
        }
        Self::infer(&tx, false)?;
        tx.commit()?;
        Ok(())
    }

    pub fn clear(&self) -> Result<()> {
        self.0.execute("DELETE FROM capture_draft_items", [])?;
        Ok(())
    }

    fn save_metadata(conn: &Connection, metadata: &Metadata) -> Result<()> {
        conn.execute(
            "UPDATE capture_draft_items SET metadata_json = ?2, manual_depth = ?3 WHERE id = ?1",
            params![metadata.item.id, serde_json::to_string(&metadata.item)?, metadata.manual_depth],
        )?;
        Ok(())
    }

    pub fn update(&self, input: UpdateCaptureItemInput) -> Result<()> {
        let mut metadata = self.item(&input.id)?;
        let item = &mut metadata.item;
        if let Some(title) = input.title {
            item.title = title;
        }
        if let Some(depth) = input.depth {
            item.depth = depth.clamp(0, 4);
            metadata.manual_depth = true;
        }
        if let Some(kind) = input.node_kind {
            item.node_kind = kind;
        }
        if let Some(mode) = input.target_mode {
            item.target_mode = mode;
        }
        if input.update_attach_target.unwrap_or(false) {
            item.attach_to_item_id = input.attach_to_item_id;
            item.attach_to_node_id = input.attach_to_node_id;
            item.attach_target_key = input.attach_to_node_id.and(input.attach_target_key);
        } else {
            if let Some(id) = input.attach_to_item_id {
                item.attach_to_item_id = Some(id);
            }
            if let Some(id) = input.attach_to_node_id {
                item.attach_to_node_id = Some(id);
                item.attach_target_key = input.attach_target_key;
            }
        }
        if input.update_bind_target.unwrap_or(false) {
            item.bind_to_node_id = input.bind_to_node_id;
            item.bind_target_key = input.bind_to_node_id.and(input.bind_target_key);
        } else if let Some(id) = input.bind_to_node_id {
            item.bind_to_node_id = Some(id);
            if input.bind_target_key.is_some() {
                item.bind_target_key = input.bind_target_key;
            }
        }
        if let Some(tags) = input.tags {
            item.tags = normalize_tags(tags);
        }
        if let Some(note) = input.condition_note {
            item.condition_note = note;
        }
        if let Some(note) = input.image_note {
            item.image_note = note;
        }
        Self::save_metadata(&self.0, &metadata)
    }

    pub fn batch_update(&self, input: BatchUpdateCaptureItemsInput) -> Result<()> {
        let tx = self.0.unchecked_transaction()?;
        let add = input.add_tags.unwrap_or_default();
        let remove = normalize_tags(input.remove_tags.unwrap_or_default());
        for id in input.ids.iter().collect::<HashSet<_>>() {
            let mut metadata = self.item(id)?;
            let item = &mut metadata.item;
            if let Some(depth) = input.set_depth.or_else(|| input.depth_delta.map(|delta| item.depth.saturating_add(delta))) {
                item.depth = depth.clamp(0, 4);
                metadata.manual_depth = true;
            }
            if let Some(kind) = input.node_kind {
                item.node_kind = kind;
            }
            if let Some(mode) = input.target_mode {
                item.target_mode = mode;
            }
            if input.update_bind_target.unwrap_or(false) {
                item.bind_to_node_id = input.bind_to_node_id;
                item.bind_target_key = input.bind_to_node_id.and_then(|_| input.bind_target_key.clone());
            } else if let Some(node_id) = input.bind_to_node_id {
                item.bind_to_node_id = Some(node_id);
                if input.bind_target_key.is_some() {
                    item.bind_target_key = input.bind_target_key.clone();
                }
            }
            item.tags.extend(add.iter().cloned());
            item.tags = normalize_tags(std::mem::take(&mut item.tags));
            item.tags.retain(|tag| !remove.contains(tag));
            Self::save_metadata(&tx, &metadata)?;
        }
        if let Some(assignments) = input.bind_assignments {
            for assignment in assignments {
                let mut metadata = tx
                    .query_row(
                        &format!("{SELECT_ITEMS} WHERE id = ?1"),
                        [&assignment.item_id],
                        read_item,
                    )
                    .optional()?
                    .ok_or_else(|| missing_item(&assignment.item_id))?;
                metadata.item.bind_to_node_id = assignment.node_id;
                metadata.item.bind_target_key =
                    assignment.node_id.and_then(|_| input.bind_target_key.clone());
                Self::save_metadata(&tx, &metadata)?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn reorder(&self, ids: Vec<String>) -> Result<()> {
        let tx = self.0.unchecked_transaction()?;
        let mut existing: HashSet<_> = Self::metadata(&tx)?.into_iter().map(|entry| entry.item.id).collect();
        for id in &ids {
            if !existing.remove(id) {
                return Err(AppError::invalid(format!("排序包含未知或重复条目 {id}")));
            }
        }
        let rest = Self::metadata(&tx)?.into_iter()
            .map(|entry| entry.item.id)
            .filter(|id| existing.contains(id));
        for (index, id) in ids.into_iter().chain(rest).enumerate() {
            tx.execute("UPDATE capture_draft_items SET sort_order = ?2 WHERE id = ?1", params![id, index as i64])?;
        }
        Self::infer(&tx, false)?;
        tx.commit()?;
        Ok(())
    }

    fn infer(conn: &Connection, reset: bool) -> Result<()> {
        let items = Self::metadata(conn)?;
        let levels = recompute_sequence_depths(items.iter().map(|entry| {
            if reset { &entry.item.title } else { &entry.item.suggested_title }
        }));
        for (mut entry, level) in items.into_iter().zip(levels) {
            let old_depth = entry.item.depth;
            let old_inferred = entry.item.inferred_depth;
            let was_manual = entry.manual_depth;
            entry.item.inferred_depth = level;
            if reset || !was_manual {
                entry.item.depth = level;
                entry.manual_depth = false;
            }
            if old_depth != entry.item.depth || old_inferred != level || was_manual != entry.manual_depth {
                Self::save_metadata(conn, &entry)?;
            }
        }
        Ok(())
    }

    pub fn auto_infer(&self) -> Result<()> {
        let tx = self.0.unchecked_transaction()?;
        Self::infer(&tx, true)?;
        tx.commit()?;
        Ok(())
    }

    pub fn content(&self, item: &CaptureDraftItemDto) -> Result<DraftContent> {
        let id = item.id.as_str();
        let content = self.0.query_row(
            "SELECT raw_rtf, raw_html, image_bytes, plain_text, warnings_json FROM capture_draft_items WHERE id = ?1",
            [id],
            |row| Ok(DraftContent {
                raw_rtf: row.get(0)?,
                raw_html: row.get(1)?,
                image_bytes: row.get(2)?,
                plain_text: row.get(3)?,
                warnings: json_column(row, 4)?,
            }),
        ).optional()?.ok_or_else(|| missing_item(id))?;
        let bytes = match item.content_kind {
            CaptureContentKind::PureImage => content.image_bytes.as_deref(),
            _ => content.raw_rtf.as_deref(),
        }.ok_or_else(|| AppError::new("DATABASE_ERROR", "采集内容缺失"))?;
        if hex::encode(Sha256::digest(bytes)) != item.content_hash {
            return Err(AppError::new("DATABASE_ERROR", "采集内容校验失败，请重新采集该条素材。"));
        }
        Ok(content)
    }

    pub fn preview(&self, id: &str) -> Result<CaptureItemPreviewDto> {
        let item = self.item(id)?.item;
        let mut content = self.content(&item)?;
        let preview_html = content.raw_html.as_deref().and_then(|html| {
            let preview = html_preview::capture(html);
            if preview.is_none() {
                content.warnings.push(INVALID_HTML.into());
            }
            preview.map(|preview| html_preview::resolve(&preview.html, preview.assets))
        });
        let image_data_url = item.image_mime.zip(content.image_bytes).map(|(mime, bytes)| {
            format!("data:{mime};base64,{}", STANDARD.encode(bytes))
        });
        Ok(CaptureItemPreviewDto {
            id: item.id,
            content_kind: item.content_kind,
            plain_text: content.plain_text,
            preview_html,
            image_data_url,
            warnings: content.warnings,
        })
    }
}
