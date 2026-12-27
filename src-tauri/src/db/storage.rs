use super::*;
use crate::html_preview::IMAGE_LIMIT;
use flate2::{read::DeflateDecoder, write::DeflateEncoder, Compression};
use rusqlite::params;
use sha2::{Digest, Sha256};
use std::io::{Read, Write};

pub(super) const RTF_BLOBS_SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS rtf_blobs(
    content_hash TEXT PRIMARY KEY,
    encoding TEXT NOT NULL CHECK(encoding IN ('raw', 'deflate')),
    raw_size INTEGER NOT NULL,
    data BLOB NOT NULL,
    created_at TEXT NOT NULL
);
"#;

pub(super) const ASSET_DEFLATE_MAGIC: &[u8; 5] = b"\x00TMD1";

fn deflate(raw: &[u8]) -> Result<Vec<u8>> {
    let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(raw)?;
    Ok(encoder.finish()?)
}

fn inflate(data: &[u8], max_size: u64) -> Result<Vec<u8>> {
    let mut decoder = DeflateDecoder::new(data);
    let mut out = Vec::new();
    (&mut decoder).take(max_size + 1).read_to_end(&mut out).map_err(|error| {
        AppError::new("DATABASE_ERROR", format!("Invalid stored deflate stream: {error}"))
    })?;
    if out.len() as u64 > max_size || decoder.total_in() != data.len() as u64 {
        return Err(AppError::new("DATABASE_ERROR", "Invalid stored deflate stream size"));
    }
    Ok(out)
}

pub(super) fn verify_hash(raw: &[u8], hash: &str) -> Result<()> {
    if hex::encode(Sha256::digest(raw)) != hash {
        return Err(AppError::new("DATABASE_ERROR", "素材内容校验失败，请从可靠备份恢复。"));
    }
    Ok(())
}

pub(crate) fn insert_blob(
    conn: &Connection, hash: &str, raw: &[u8], created_at: &str,
) -> Result<()> {
    // An existing row is only reusable if its payload is still intact. In
    // particular, never clear the last inline copy based on a hash key alone.
    let mut statement = conn.prepare_cached(
        "SELECT encoding, raw_size, data FROM rtf_blobs WHERE content_hash = ?1",
    )?;
    if let Some(row) = statement.query([hash])?.next()? {
        let existing = decode_blob(&row.get::<_, String>(0)?, row.get(1)?, row.get(2)?)?;
        if existing != raw {
            return Err(AppError::new("DATABASE_ERROR", "相同标识的原稿内容不一致，已取消保存。"));
        }
        return Ok(());
    }
    let compressed = deflate(raw)?;
    let (encoding, data) = if compressed.len() < raw.len() {
        ("deflate", compressed.as_slice())
    } else {
        ("raw", raw)
    };
    conn.execute(
        "INSERT INTO rtf_blobs(content_hash, encoding, raw_size, data, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![hash, encoding, raw.len() as i64, data, created_at],
    )?;
    Ok(())
}

pub(super) fn decode_blob(encoding: &str, raw_size: i64, data: Vec<u8>) -> Result<Vec<u8>> {
    let raw_size = u64::try_from(raw_size)
        .map_err(|_| AppError::new("DATABASE_ERROR", "Invalid stored RTF size"))?;
    let raw = match encoding {
        "raw" => data,
        "deflate" => inflate(&data, raw_size)?,
        _ => return Err(AppError::new("DATABASE_ERROR", "Unknown stored RTF encoding")),
    };
    if raw.len() as u64 != raw_size {
        return Err(AppError::new("DATABASE_ERROR", "Stored RTF size does not match its contents"));
    }
    Ok(raw)
}

pub(crate) fn encode_asset(raw: Vec<u8>) -> Result<Vec<u8>> {
    let compressed = deflate(&raw)?;
    if ASSET_DEFLATE_MAGIC.len() + compressed.len() < raw.len() {
        let mut data = Vec::with_capacity(ASSET_DEFLATE_MAGIC.len() + compressed.len());
        data.extend_from_slice(ASSET_DEFLATE_MAGIC);
        data.extend_from_slice(&compressed);
        Ok(data)
    } else {
        Ok(raw)
    }
}

pub(crate) fn decode_asset_with_limit(data: Vec<u8>, max_size: u64) -> Result<Vec<u8>> {
    match data.strip_prefix(ASSET_DEFLATE_MAGIC) {
        Some(compressed) => inflate(compressed, max_size),
        None => {
            if data.len() as u64 > max_size {
                return Err(AppError::new(
                    "DATABASE_ERROR",
                    "Stored asset exceeds maximum allowed size",
                ));
            }
            Ok(data)
        }
    }
}

pub(crate) fn decode_preview_asset(data: Vec<u8>) -> Result<Vec<u8>> {
    decode_asset_with_limit(data, IMAGE_LIMIT as u64)
}

pub(super) fn collect_unused_blobs(conn: &Connection) -> rusqlite::Result<usize> {
    conn.execute(
        "DELETE FROM rtf_blobs WHERE NOT EXISTS
            (SELECT 1 FROM fragments WHERE content_hash = rtf_blobs.content_hash)",
        [],
    )
}

pub(super) fn incremental_vacuum(conn: &Connection) -> Result<()> {
    if !conn.is_autocommit() {
        return Ok(());
    }
    // SQLite releases one page per step of this pragma.
    let mut statement = conn.prepare("PRAGMA incremental_vacuum")?;
    let mut rows = statement.query([])?;
    while rows.next()?.is_some() {}
    Ok(())
}

pub(super) fn vacuum_incremental_mode(conn: &Connection) -> Result<()> {
    conn.execute_batch("PRAGMA auto_vacuum = INCREMENTAL; VACUUM;")?;
    Ok(())
}

pub(super) fn migrate_storage(tx: &Connection) -> Result<usize> {
    let ids = collect(tx, "SELECT id FROM fragments WHERE length(raw_rtf) > 0", [],
        |row| row.get::<_, i64>(0))?;
    if !ids.is_empty() {
        let mut read = tx.prepare(
            "SELECT raw_rtf, content_hash, created_at FROM fragments WHERE id = ?1",
        )?;
        let mut clear = tx.prepare("UPDATE fragments SET raw_rtf = x'' WHERE id = ?1")?;
        for id in &ids {
            let (raw, hash, created_at): (Vec<u8>, String, String) =
                read.query_row([id], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?;
            verify_hash(&raw, &hash)?;
            insert_blob(tx, &hash, &raw, &created_at)?;
            clear.execute([id])?;
        }
        collect_unused_blobs(tx)?;
        collect_unused_assets(tx)?;
    }
    Ok(ids.len())
}
