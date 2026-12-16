use super::*;
use crate::models::{LanguageDto, UpsertLanguageInput};
use rusqlite::params;

pub const DEFAULT_LANG: &str = "zh";

const PRESETS: [(&str, &str, &str); 6] = [
    ("zh", "中文", "中"),
    ("en", "英文", "英"),
    ("fr", "法文", "法"),
    ("ru", "俄文", "俄"),
    ("es", "西班牙文", "西"),
    ("pt", "葡萄牙文", "葡"),
];

pub fn normalize_lang(lang: Option<&str>) -> String {
    let lang = lang.unwrap_or_default().trim();
    if lang.is_empty() {
        DEFAULT_LANG.to_owned()
    } else {
        lang.to_lowercase()
    }
}

pub(crate) fn ensure_language_exists(conn: &Connection, lang: &str) -> Result<()> {
    if !conn.prepare_cached("SELECT 1 FROM languages WHERE code = ?1")?.exists([lang])? {
        return Err(AppError::invalid(format!("语种「{lang}」尚未添加")));
    }
    Ok(())
}

fn has_lang_column(conn: &Connection) -> rusqlite::Result<bool> {
    conn.prepare("SELECT 1 FROM pragma_table_info('fragments') WHERE name = 'lang'")?.exists([])
}

pub(super) fn migrate_languages(conn: &Connection) -> Result<()> {
    if !has_lang_column(conn)? {
        conn.pragma_update(None, "foreign_keys", false)?;
        let migrated = (|| -> Result<()> {
            let tx = mutation(conn)?;
            if !has_lang_column(&tx)? {
                rebuild_fragments(&tx)?;
            }
            fragments::check_foreign_keys(&tx)?;
            tx.commit()?;
            Ok(())
        })();
        let restored = conn.pragma_update(None, "foreign_keys", true);
        migrated?;
        restored?;
        fragments::check_foreign_keys(conn)?;
    }

    let tx = mutation(conn)?;
    fragments::ensure_decoupled_column(&tx)?;
    tx.execute_batch(LANGUAGES_SCHEMA)?;
    let empty = !tx.prepare("SELECT 1 FROM languages")?.exists([])?;
    let timestamp = now();
    for (index, (code, name, short_label)) in PRESETS.into_iter().enumerate() {
        if empty || code == DEFAULT_LANG {
            tx.execute(
                "INSERT OR IGNORE INTO languages(code, name, short_label, sort_order,
                                                  is_default, is_builtin, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, 1, ?6)",
                params![code, name, short_label, index as i64, code == DEFAULT_LANG, timestamp],
            )?;
        }
    }
    tx.execute("UPDATE languages SET is_default = 1 WHERE code = ?1 AND is_default = 0", [DEFAULT_LANG])?;
    register_fragment_languages(&tx)?;
    tx.commit()?;
    Ok(())
}

fn rebuild_fragments(conn: &Connection) -> Result<()> {
    fragments::ensure_decoupled_column(conn)?;
    let sequence: Option<i64> = conn.query_row(
        "SELECT seq FROM sqlite_sequence WHERE name = 'fragments'", [], |row| row.get(0),
    ).optional()?;
    conn.execute_batch(&FRAGMENTS_SCHEMA.replacen("IF NOT EXISTS fragments(", "fragments_new(", 1))?;
    conn.execute_batch(
        "INSERT INTO fragments_new(id, node_id, lang, raw_rtf, content_hash, parser_version,
                                   plain_text, preview_html, rtf_meta_json, created_at, updated_at, global_decoupled)
         SELECT id, node_id, 'zh', raw_rtf, content_hash, parser_version, plain_text, preview_html,
                rtf_meta_json, created_at, updated_at, global_decoupled FROM fragments;
         DROP TABLE fragments;
         ALTER TABLE fragments_new RENAME TO fragments;
         CREATE INDEX IF NOT EXISTS idx_fragments_node_lang ON fragments(node_id, lang);",
    )?;
    if let Some(sequence) = sequence {
        conn.execute("INSERT INTO sqlite_sequence(name, seq)
                      SELECT 'fragments', ?1 WHERE NOT EXISTS (
                          SELECT 1 FROM sqlite_sequence WHERE name = 'fragments'
                      )", [sequence])?;
        conn.execute("UPDATE sqlite_sequence SET seq = max(seq, ?1) WHERE name = 'fragments'", [sequence])?;
    }
    Ok(())
}

pub(crate) fn register_fragment_languages(conn: &Connection) -> Result<()> {
    let missing = collect(conn,
        "SELECT DISTINCT f.lang FROM fragments f
         WHERE NOT EXISTS (SELECT 1 FROM languages l WHERE l.code = f.lang) ORDER BY f.lang",
        [], |row| row.get::<_, String>(0),
    )?;
    let timestamp = now();
    for lang in missing {
        conn.execute(
            "INSERT INTO languages(code, name, short_label, sort_order, created_at)
             VALUES (?1, ?1, ?2, (SELECT coalesce(max(sort_order), -1) + 1 FROM languages), ?3)",
            params![lang, lang.to_uppercase(), timestamp],
        )?;
    }
    Ok(())
}

fn list(conn: &Connection) -> Result<Vec<LanguageDto>> {
    Ok(collect(conn,
        "SELECT l.code, l.name, l.short_label, l.sort_order, l.is_default, l.is_builtin,
                coalesce(f.fragment_count, 0)
         FROM languages l LEFT JOIN (
             SELECT lang, count(*) AS fragment_count FROM fragments GROUP BY lang
         ) f ON f.lang = l.code ORDER BY l.sort_order, l.code",
        [], |row| Ok(LanguageDto {
            code: row.get(0)?, name: row.get(1)?, short_label: row.get(2)?, sort_order: row.get(3)?,
            is_default: row.get(4)?, is_builtin: row.get(5)?, fragment_count: row.get(6)?,
        }),
    )?)
}

impl Database {
    pub fn list_languages(&self) -> Result<Vec<LanguageDto>> {
        list(self.connection()?)
    }

    pub fn upsert_language(&self, input: UpsertLanguageInput) -> Result<Vec<LanguageDto>> {
        let code = input.code.trim().to_lowercase();
        if !(1..=16).contains(&code.len())
            || !code.as_bytes()[0].is_ascii_alphanumeric()
            || !code.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
        {
            return Err(AppError::invalid("语种代码须为 1 至 16 位小写字母、数字、下划线或连字符，且以字母或数字开头"));
        }
        let name = input.name.trim();
        if name.is_empty() || name.chars().count() > 32 {
            return Err(AppError::invalid("语种名称须为 1 至 32 个字符"));
        }
        let label = input.short_label.as_deref().unwrap_or_default().trim();
        let short_label = if label.is_empty() { name.chars().take(2).collect() } else { label.to_owned() };
        let tx = mutation(self.connection()?)?;
        tx.execute(
            "INSERT INTO languages(code, name, short_label, sort_order, created_at)
             VALUES (?1, ?2, ?3, coalesce(?4, (SELECT coalesce(max(sort_order), -1) + 1 FROM languages)), ?5)
             ON CONFLICT(code) DO UPDATE SET name = excluded.name, short_label = excluded.short_label,
                 sort_order = coalesce(?4, languages.sort_order)",
            params![code, name, short_label, input.sort_order, now()],
        )?;
        let result = list(&tx)?;
        tx.commit()?;
        Ok(result)
    }

    pub fn delete_language(&self, code: &str) -> Result<Vec<LanguageDto>> {
        let code = normalize_lang(Some(code));
        let tx = mutation(self.connection()?)?;
        if tx.prepare("SELECT 1 FROM languages WHERE code = ?1 AND is_default = 1")?.exists([&code])? {
            return Err(AppError::invalid("默认语种不可删除"));
        }
        let count: i64 = tx.query_row("SELECT count(*) FROM fragments WHERE lang = ?1", [&code], |row| row.get(0))?;
        if count > 0 {
            return Err(AppError::invalid(format!("该语种下仍有 {count} 个章节内容，请先删除对应内容后再移除语种")));
        }
        tx.execute("DELETE FROM languages WHERE code = ?1", [&code])?;
        let result = list(&tx)?;
        tx.commit()?;
        Ok(result)
    }
}
