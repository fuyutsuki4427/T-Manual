use super::*;
use crate::models::ParallelImageDto;
use base64::{engine::general_purpose::STANDARD, Engine};
use rusqlite::params;
use sha2::{Digest, Sha256};

pub(crate) const PARALLEL_IMAGE_LIMIT: usize = 20 * 1024 * 1024;
const MAX_STORED_BLOB_LEN: i64 = (PARALLEL_IMAGE_LIMIT + storage::ASSET_DEFLATE_MAGIC.len()) as i64;

pub(crate) struct NewParallelImage {
    pub mime: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub data: Vec<u8>,
    pub note: String,
}

pub(super) const PARALLEL_IMAGES_SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS node_parallel_images(
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    node_id INTEGER NOT NULL REFERENCES nodes(id) ON DELETE CASCADE,
    content_hash TEXT NOT NULL,
    mime_type TEXT NOT NULL,
    width INTEGER NULL,
    height INTEGER NULL,
    bytes_len INTEGER NOT NULL,
    data BLOB NOT NULL,
    note TEXT NOT NULL DEFAULT '',
    sort_order INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_node_parallel_images_node_id
    ON node_parallel_images(node_id, sort_order, id);
"#;

pub(super) fn migrate_parallel_images(conn: &Connection) -> Result<()> {
    conn.execute_batch(PARALLEL_IMAGES_SCHEMA)?;
    Ok(())
}

const PARALLEL_IMAGE_SELECT: &str = "
SELECT id, node_id, content_hash, mime_type, width, height, bytes_len,
       CASE WHEN length(data) <= ?2 THEN data ELSE NULL END,
       length(data), note, sort_order, created_at, updated_at
FROM node_parallel_images";

fn parallel_image_row(row: &Row<'_>) -> Result<ParallelImageDto> {
    let mime: String = row.get(3)?;
    let declared_len: i64 = row.get(6)?;
    let stored_len: i64 = row.get(8)?;
    if declared_len <= 0
        || declared_len as usize > PARALLEL_IMAGE_LIMIT
        || stored_len <= 0
        || stored_len > MAX_STORED_BLOB_LEN
    {
        return Err(AppError::new(
            "DATABASE_ERROR",
            "Stored parallel image exceeds allowed size limit",
        ));
    }
    let stored: Vec<u8> = row
        .get::<_, Option<Vec<u8>>>(7)?
        .ok_or_else(|| AppError::new("DATABASE_ERROR", "Stored parallel image data exceeds size limit"))?;
    let raw = storage::decode_asset_with_limit(stored, PARALLEL_IMAGE_LIMIT as u64)?;
    if raw.len() as i64 != declared_len {
        return Err(AppError::new(
            "DATABASE_ERROR",
            "Stored parallel image size does not match decoded content",
        ));
    }
    let width = row
        .get::<_, Option<i64>>(4)?
        .and_then(|value| u32::try_from(value).ok())
        .filter(|&value| value > 0);
    let height = row
        .get::<_, Option<i64>>(5)?
        .and_then(|value| u32::try_from(value).ok())
        .filter(|&value| value > 0);
    let bytes_len = raw.len();
    let data_url = format!("data:{mime};base64,{}", STANDARD.encode(&raw));
    Ok(ParallelImageDto {
        id: row.get(0)?,
        node_id: row.get(1)?,
        hash: row.get(2)?,
        mime,
        width,
        height,
        bytes_len,
        note: row.get(9)?,
        sort_order: row.get(10)?,
        data_url,
        created_at: row.get(11)?,
        updated_at: row.get(12)?,
    })
}

fn parallel_image_by_id(conn: &Connection, id: i64) -> Result<ParallelImageDto> {
    let mut stmt = conn.prepare(&format!("{PARALLEL_IMAGE_SELECT} WHERE id = ?1"))?;
    let mut rows = stmt.query(params![id, MAX_STORED_BLOB_LEN])?;
    let Some(row) = rows.next()? else {
        return Err(AppError::missing("ParallelImage", id));
    };
    parallel_image_row(row)
}

fn validate_and_prepare(item: NewParallelImage) -> Result<(String, Option<i64>, Option<i64>, i64, String, Vec<u8>, String)> {
    if item.data.is_empty() {
        return Err(AppError::invalid("图片数据不能为空"));
    }
    if item.data.len() > PARALLEL_IMAGE_LIMIT {
        return Err(AppError::invalid(format!(
            "单张并行图片不能超过 {} MB",
            PARALLEL_IMAGE_LIMIT / (1024 * 1024)
        )));
    }
    let mime = item.mime.trim().to_string();
    if !matches!(
        mime.as_str(),
        "image/png" | "image/jpeg" | "image/webp" | "image/gif"
    ) {
        return Err(AppError::invalid(format!("不支持的图片格式: {mime}")));
    }
    let hash = hex::encode(Sha256::digest(&item.data));
    let bytes_len = item.data.len() as i64;
    let encoded = storage::encode_asset(item.data)?;
    Ok((
        mime,
        item.width.map(i64::from),
        item.height.map(i64::from),
        bytes_len,
        hash,
        encoded,
        item.note.trim().to_string(),
    ))
}

impl Database {
    pub fn list_parallel_images(&self, node_id: i64) -> Result<Vec<ParallelImageDto>> {
        let conn = self.connection()?;
        super::nodes::ensure_node(conn, node_id)?;
        let mut stmt = conn.prepare(&format!(
            "{PARALLEL_IMAGE_SELECT} WHERE node_id = ?1 ORDER BY sort_order, id"
        ))?;
        let mut rows = stmt.query(params![node_id, MAX_STORED_BLOB_LEN])?;
        let mut out = Vec::new();
        while let Some(row) = rows.next()? {
            out.push(parallel_image_row(row)?);
        }
        Ok(out)
    }

    pub fn add_parallel_images_batch(
        &self,
        node_id: i64,
        items: Vec<NewParallelImage>,
    ) -> Result<Vec<ParallelImageDto>> {
        if items.is_empty() {
            return Ok(Vec::new());
        }
        let prepared: Vec<_> = items
            .into_iter()
            .map(validate_and_prepare)
            .collect::<Result<Vec<_>>>()?;

        let timestamp = now();
        let tx = self.connection()?.unchecked_transaction()?;
        super::nodes::ensure_node(&tx, node_id)?;
        let mut next_order: i64 = tx.query_row(
            "SELECT COALESCE(MAX(sort_order) + 1, 0) FROM node_parallel_images WHERE node_id = ?1",
            [node_id],
            |row| row.get(0),
        )?;
        let mut inserted_ids = Vec::with_capacity(prepared.len());
        {
            let mut insert = tx.prepare(
                "INSERT INTO node_parallel_images(
                    node_id, content_hash, mime_type, width, height, bytes_len, data, note, sort_order, created_at, updated_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?10)",
            )?;
            for (mime, width, height, bytes_len, hash, encoded, note) in prepared {
                insert.execute(params![
                    node_id,
                    hash,
                    mime,
                    width,
                    height,
                    bytes_len,
                    encoded,
                    note,
                    next_order,
                    timestamp,
                ])?;
                inserted_ids.push(tx.last_insert_rowid());
                next_order += 1;
            }
        }
        tx.execute(
            "UPDATE nodes SET updated_at = ?2 WHERE id = ?1",
            params![node_id, timestamp],
        )?;
        let mut out = Vec::with_capacity(inserted_ids.len());
        for id in inserted_ids {
            out.push(parallel_image_by_id(&tx, id)?);
        }
        tx.commit()?;
        Ok(out)
    }

    pub fn add_parallel_image(
        &self,
        node_id: i64,
        mime: &str,
        width: Option<u32>,
        height: Option<u32>,
        raw_data: Vec<u8>,
        note: &str,
    ) -> Result<ParallelImageDto> {
        let mut created = self.add_parallel_images_batch(
            node_id,
            vec![NewParallelImage {
                mime: mime.to_string(),
                width,
                height,
                data: raw_data,
                note: note.to_string(),
            }],
        )?;
        Ok(created.remove(0))
    }

    pub fn update_parallel_image_note(
        &self,
        id: i64,
        note: &str,
        expected_node_id: Option<i64>,
    ) -> Result<ParallelImageDto> {
        let tx = self.connection()?.unchecked_transaction()?;
        let timestamp = now();
        let updated_rows = if let Some(node_id) = expected_node_id {
            tx.execute(
                "UPDATE node_parallel_images SET note = ?2, updated_at = ?3 WHERE id = ?1 AND node_id = ?4",
                params![id, note.trim(), timestamp, node_id],
            )?
        } else {
            tx.execute(
                "UPDATE node_parallel_images SET note = ?2, updated_at = ?3 WHERE id = ?1",
                params![id, note.trim(), timestamp],
            )?
        };
        changed(updated_rows, "ParallelImage", id)?;
        let dto = parallel_image_by_id(&tx, id)?;
        tx.commit()?;
        Ok(dto)
    }

    pub fn delete_parallel_image(&self, id: i64, expected_node_id: Option<i64>) -> Result<()> {
        let conn = self.connection()?;
        let tx = conn.unchecked_transaction()?;
        let node_id: i64 = require_row(
            tx.query_row(
                "SELECT node_id FROM node_parallel_images WHERE id = ?1",
                [id],
                |row| row.get(0),
            ),
            "ParallelImage",
            id,
        )?;
        if let Some(expected) = expected_node_id {
            if node_id != expected {
                return Err(AppError::invalid("图片不属于当前指定章节，已阻止误删"));
            }
        }
        tx.execute("DELETE FROM node_parallel_images WHERE id = ?1", [id])?;
        tx.execute(
            "UPDATE nodes SET updated_at = ?2 WHERE id = ?1",
            params![node_id, now()],
        )?;
        tx.commit()?;
        storage::incremental_vacuum(conn)?;
        Ok(())
    }

    pub fn get_parallel_image_raw(&self, id: i64) -> Result<(String, Vec<u8>)> {
        let conn = self.connection()?;
        let (mime, declared_len, stored_len, stored): (String, i64, i64, Option<Vec<u8>>) =
            require_row(
                conn.query_row(
                    "SELECT mime_type, bytes_len, length(data),
                            CASE WHEN length(data) <= ?2 THEN data ELSE NULL END
                     FROM node_parallel_images WHERE id = ?1",
                    params![id, MAX_STORED_BLOB_LEN],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
                ),
                "ParallelImage",
                id,
            )?;
        if declared_len <= 0
            || declared_len as usize > PARALLEL_IMAGE_LIMIT
            || stored_len <= 0
            || stored_len > MAX_STORED_BLOB_LEN
        {
            return Err(AppError::new(
                "DATABASE_ERROR",
                "Stored parallel image exceeds allowed size limit",
            ));
        }
        let stored = stored.ok_or_else(|| {
            AppError::new("DATABASE_ERROR", "Stored parallel image data exceeds size limit")
        })?;
        let raw = storage::decode_asset_with_limit(stored, PARALLEL_IMAGE_LIMIT as u64)?;
        if raw.len() as i64 != declared_len {
            return Err(AppError::new(
                "DATABASE_ERROR",
                "Stored parallel image size does not match decoded content",
            ));
        }
        Ok((mime, raw))
    }
}
