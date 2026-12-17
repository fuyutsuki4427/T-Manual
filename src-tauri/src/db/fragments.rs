use super::*;
use super::languages::{ensure_language_exists, normalize_lang, DEFAULT_LANG};
use crate::html_preview::{self, HtmlPreview, PreviewAsset};
use crate::models::*;
use crate::rtf::{self, replacer, ExtractedPicture, ParsedRtf, PARSER_VERSION};
use rusqlite::params;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

struct Fragment {
    id: i64,
    node_id: i64,
    lang: String,
    raw: Vec<u8>,
    content_hash: String,
    parser_version: i64,
    preview_html: Option<String>,
    updated_at: String,
    global_decoupled: bool,
}

const FRAGMENT_SELECT: &str =
    "SELECT f.id, f.node_id, f.raw_rtf, f.content_hash, f.parser_version,
            CASE WHEN ?2 THEN f.preview_html END,
            f.updated_at, b.encoding, b.raw_size, b.data, f.lang, f.global_decoupled";

pub(super) const GLOBAL_BINDINGS_SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS fragment_global_exclusions(
    fragment_id INTEGER NOT NULL REFERENCES fragments(id) ON DELETE CASCADE,
    binding_id INTEGER NOT NULL REFERENCES variable_bindings(id) ON DELETE CASCADE,
    created_at TEXT NOT NULL,
    PRIMARY KEY(fragment_id, binding_id)
);
CREATE TABLE IF NOT EXISTS fragment_global_matches(
    fragment_id INTEGER NOT NULL REFERENCES fragments(id) ON DELETE CASCADE,
    binding_id INTEGER NOT NULL REFERENCES variable_bindings(id) ON DELETE CASCADE,
    match_count INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY(fragment_id, binding_id)
);
CREATE INDEX IF NOT EXISTS idx_fragment_global_matches_binding
    ON fragment_global_matches(binding_id);
CREATE INDEX IF NOT EXISTS idx_fragment_global_exclusions_binding
    ON fragment_global_exclusions(binding_id);
";

pub(super) fn ensure_decoupled_column(conn: &Connection) -> Result<()> {
    if !conn.prepare("SELECT 1 FROM pragma_table_info('fragments') WHERE name = 'global_decoupled'")?.exists([])? {
        conn.execute_batch(
            "ALTER TABLE fragments ADD COLUMN global_decoupled INTEGER NOT NULL DEFAULT 0
             CHECK(global_decoupled IN (0, 1))",
        )?;
    }
    Ok(())
}

fn has_match_table(conn: &Connection) -> rusqlite::Result<bool> {
    conn.prepare("SELECT 1 FROM sqlite_schema WHERE type = 'table' AND name = 'fragment_global_matches'")?.exists([])
}

pub(super) fn migrate_global_bindings(conn: &Connection) -> Result<()> {
    // SQLite only allows changing foreign_keys outside a transaction.
    conn.pragma_update(None, "foreign_keys", false)?;
    let migrated = (|| -> Result<()> {
        let tx = rusqlite::Transaction::new_unchecked(conn, rusqlite::TransactionBehavior::Immediate)?;
        ensure_decoupled_column(&tx)?;
        let had_matches = has_match_table(&tx)?;
        tx.execute_batch(GLOBAL_BINDINGS_SCHEMA)?;
        let required_fragment: bool = tx.query_row(
            r#"SELECT "notnull" FROM pragma_table_info('variable_bindings') WHERE name = 'fragment_id'"#,
            [], |row| row.get(0),
        )?;
        let rebuild = required_fragment || tx.prepare(
            "SELECT 1 FROM variable_bindings WHERE mode = 'global_text' AND fragment_id IS NOT NULL",
        )?.exists([])?;
        if rebuild {
            check_foreign_keys(&tx)?;
            tx.execute("DELETE FROM fragment_global_matches", [])?;
            rebuild_legacy_bindings(&tx)?;
        }
        tx.execute_batch(
            "CREATE INDEX IF NOT EXISTS idx_variable_bindings_fragment ON variable_bindings(fragment_id);
             CREATE INDEX IF NOT EXISTS idx_variable_bindings_mode ON variable_bindings(mode, source_text, scope);",
        )?;
        let version: i64 = tx.pragma_query_value(None, "user_version", |row| row.get(0))?;
        if version < 2 || rebuild || !had_matches {
            tx.execute("DELETE FROM fragment_global_matches", [])?;
            let ids = collect(&tx,
                "SELECT f.id FROM fragments f WHERE json_extract(f.rtf_meta_json, '$.editable') = 1
                 AND EXISTS (SELECT 1 FROM variable_bindings b
                             WHERE b.mode = 'global_text' AND instr(f.plain_text, b.source_text) > 0)",
                [], |row| row.get::<_, i64>(0),
            )?;
            for id in ids {
                let fragment = fragment_by_id(&tx, id)?;
                refresh_fragment_matches(&tx, id, &rtf::parse(&fragment.raw))?;
            }
            tx.pragma_update(None, "user_version", 2)?;
        }
        // Check before committing so a bad legacy reference cannot leave a partial migration.
        check_foreign_keys(&tx)?;
        tx.commit()?;
        Ok(())
    })();
    conn.pragma_update(None, "foreign_keys", true)?;
    migrated?;
    check_foreign_keys(conn)
}

pub(super) fn check_foreign_keys(conn: &Connection) -> Result<()> {
    if conn.prepare("PRAGMA foreign_key_check")?.exists([])? {
        return Err(AppError::new("DATABASE_ERROR", "Invalid references in the database"));
    }
    Ok(())
}

fn rebuild_legacy_bindings(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE variable_bindings_new(
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            fragment_id INTEGER NULL REFERENCES fragments(id) ON DELETE CASCADE,
            variable_id INTEGER NOT NULL REFERENCES variable_defs(id) ON DELETE CASCADE,
            mode TEXT NOT NULL CHECK(mode IN ('global_text','exact_occurrence')),
            source_text TEXT NOT NULL,
            scope TEXT NOT NULL CHECK(scope IN ('all','body_only','shape_only')),
            locator_json TEXT NULL,
            created_at TEXT NOT NULL,
            CHECK((mode = 'global_text' AND fragment_id IS NULL) OR
                  (mode = 'exact_occurrence' AND fragment_id IS NOT NULL))
        )",
    )?;
    // Keep the original locator JSON for exact bindings, including stale locators.
    let bindings = collect(conn, &format!("{BINDING_SELECT} ORDER BY b.id"),
        [], |row| Ok((binding_row(row)?, row.get::<_, String>(10)?, row.get::<_, Option<String>>(8)?)),
    )?;
    let previous_sequence: Option<i64> = conn.query_row(
        "SELECT seq FROM sqlite_sequence WHERE name = 'variable_bindings'", [], |row| row.get(0),
    ).optional()?;
    let mut next_id = bindings.last().map_or(0, |(binding, _, _)| binding.id)
        .max(previous_sequence.unwrap_or_default());
    let mut global_rules = HashMap::new();
    let mut insert = conn.prepare(
        "INSERT INTO variable_bindings_new(id, fragment_id, variable_id, mode, source_text, scope, locator_json, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
    )?;
    for (binding, created_at, locator_json) in bindings {
        if binding.mode == BindingMode::ExactOccurrence {
            insert.execute(params![binding.id, binding.fragment_id, binding.variable_id, binding.mode.as_str(),
                binding.source_text, binding.scope.as_str(), locator_json, created_at])?;
            continue;
        }
        let key = (binding.source_text.clone(), binding.scope.as_str());
        let Some(&(kept_id, kept_variable)) = global_rules.get(&key) else {
            insert.execute(params![binding.id, Option::<i64>::None, binding.variable_id, binding.mode.as_str(),
                binding.source_text, binding.scope.as_str(), Option::<String>::None, created_at])?;
            global_rules.insert(key, (binding.id, binding.variable_id));
            continue;
        };
        conn.execute(
            "INSERT OR IGNORE INTO fragment_global_exclusions(fragment_id, binding_id, created_at)
             SELECT fragment_id, ?2, created_at FROM fragment_global_exclusions WHERE binding_id = ?1",
            params![binding.id, kept_id],
        )?;
        conn.execute("DELETE FROM fragment_global_exclusions WHERE binding_id = ?1", [binding.id])?;
        let Some(fragment_id) = binding.fragment_id.filter(|_| binding.variable_id != kept_variable) else {
            continue;
        };
        set_exclusion(conn, fragment_id, kept_id, true)?;
        let fragment = fragment_by_id(conn, fragment_id)?;
        let parsed = rtf::parse(&fragment.raw);
        if !parsed.meta.editable {
            continue;
        }
        let matches = replacer::global_matches(&parsed, binding.scope, &binding.source_text);
        for (index, (segment_id, chars)) in matches.into_iter().enumerate() {
            let locator = replacer::make_locator(&parsed, &fragment.content_hash, binding.scope, segment_id, chars)?;
            let id = if index == 0 {
                binding.id
            } else {
                next_id = next_id.checked_add(1).ok_or_else(|| AppError::invalid("Binding ID overflow"))?;
                next_id
            };
            insert.execute(params![id, fragment_id, binding.variable_id, BindingMode::ExactOccurrence.as_str(),
                locator.expected_text, binding.scope.as_str(), serde_json::to_string(&locator)?, created_at])?;
        }
    }
    drop(insert);
    conn.execute_batch(
        "DROP TABLE variable_bindings;
         ALTER TABLE variable_bindings_new RENAME TO variable_bindings;",
    )?;
    // Deduplication must not make discarded or previously deleted binding IDs reusable.
    if conn.execute(
        "UPDATE sqlite_sequence SET seq = max(seq, ?1) WHERE name = 'variable_bindings'", [next_id],
    )? == 0 && next_id > 0 {
        conn.execute("INSERT INTO sqlite_sequence(name, seq) VALUES ('variable_bindings', ?1)", [next_id])?;
    }
    Ok(())
}

fn store_match(conn: &Connection, fragment_id: i64, binding_id: i64, count: usize) -> Result<()> {
    if count > 0 {
        conn.prepare_cached(
            "INSERT INTO fragment_global_matches(fragment_id, binding_id, match_count) VALUES (?1, ?2, ?3)",
        )?.execute(params![fragment_id, binding_id, count])?;
    }
    Ok(())
}

fn refresh_fragment_matches(conn: &Connection, fragment_id: i64, parsed: &ParsedRtf) -> Result<()> {
    conn.execute("DELETE FROM fragment_global_matches WHERE fragment_id = ?1", [fragment_id])?;
    if parsed.meta.editable {
        let candidates = collect(conn, &format!(
            "{BINDING_SELECT} WHERE b.mode = 'global_text'
             AND instr(?1, b.source_text) > 0"
        ), [parsed.plain_text()], binding_row)?;
        for binding in candidates {
            store_match(conn, fragment_id, binding.id, global_match_count(parsed, &binding))?;
        }
    }
    Ok(())
}

fn refresh_binding_matches(conn: &Connection, binding: &VariableBindingDto) -> Result<()> {
    conn.execute("DELETE FROM fragment_global_matches WHERE binding_id = ?1", [binding.id])?;
    let ids = collect(conn,
        "SELECT id FROM fragments WHERE instr(plain_text, ?1) > 0
         AND json_extract(rtf_meta_json, '$.editable') = 1",
        [&binding.source_text], |row| row.get::<_, i64>(0),
    )?;
    for id in ids {
        let fragment = read_fragment(conn, "f.id = ?1", params![id, false])?
            .ok_or_else(|| AppError::missing("Fragment", id))?;
        let parsed = rtf::parse(&fragment.raw);
        store_match(conn, id, binding.id, global_match_count(&parsed, binding))?;
    }
    Ok(())
}

pub(super) fn refresh_non_editable_metadata(conn: &Connection) -> Result<()> {
    let tx = conn.unchecked_transaction()?;
    let ids = collect(&tx,
        "SELECT id FROM fragments WHERE json_extract(rtf_meta_json, '$.editable') IS NOT 1",
        [], |row| row.get::<_, i64>(0),
    )?;
    let refresh_matches = has_match_table(&tx)?;
    let mut update = tx.prepare(
        "UPDATE fragments SET rtf_meta_json = ?2, plain_text = ?3, parser_version = ?4 WHERE id = ?1",
    )?;
    for id in ids {
        let fragment = read_fragment(&tx, "f.id = ?1", params![id, false])?
            .ok_or_else(|| AppError::missing("Fragment", id))?;
        let parsed = rtf::parse(&fragment.raw);
        if parsed.meta.editable {
            update.execute(params![id, serde_json::to_string(&parsed.meta)?,
                parsed.plain_text(), PARSER_VERSION])?;
            if refresh_matches {
                refresh_fragment_matches(&tx, id, &parsed)?;
            }
        }
    }
    drop(update);
    tx.commit()?;
    Ok(())
}

fn read_fragment(conn: &Connection, filter: &str, params: impl Params) -> Result<Option<Fragment>> {
    let mut statement = conn.prepare_cached(&format!(
        "{FRAGMENT_SELECT}
         FROM fragments f LEFT JOIN rtf_blobs b ON b.content_hash = f.content_hash
         WHERE {filter}"
    ))?;
    let mut rows = statement.query(params)?;
    rows.next()?.map(fragment_row).transpose()
}

fn fragment_row(row: &Row<'_>) -> Result<Fragment> {
    let content_hash: String = row.get(3)?;
    let legacy_raw: Vec<u8> = row.get(2)?;
    let raw = if legacy_raw.is_empty() {
        let encoding: String = row.get::<_, Option<String>>(7)?.ok_or_else(|| {
            AppError::new("DATABASE_ERROR", format!("Missing stored RTF blob {content_hash}"))
        })?;
        storage::decode_blob(&encoding, row.get(8)?, row.get(9)?)?
    } else {
        legacy_raw
    };
    Ok(Fragment {
        id: row.get(0)?, node_id: row.get(1)?, raw, content_hash,
        parser_version: row.get(4)?, preview_html: row.get(5)?, updated_at: row.get(6)?,
        lang: row.get(10)?, global_decoupled: row.get(11)?,
    })
}

fn fragment_for_node(conn: &Connection, node_id: i64, lang: &str, include_html: bool) -> Result<Option<Fragment>> {
    read_fragment(conn, "f.node_id = ?1 AND f.lang = ?3", params![node_id, include_html, lang])
}

fn required_fragment(conn: &Connection, node_id: i64, lang: &str) -> Result<Fragment> {
    fragment_for_node(conn, node_id, lang, true)?.ok_or_else(|| AppError::new(
        "FRAGMENT_NOT_FOUND", format!("Node {node_id} has no fragment for language {lang}"),
    ))
}

fn fragment_by_id(conn: &Connection, id: i64) -> Result<Fragment> {
    read_fragment(conn, "f.id = ?1", params![id, true])?.ok_or_else(|| AppError::missing("Fragment", id))
}

const BINDING_SELECT: &str = "
SELECT b.id, b.fragment_id, b.variable_id, v.key, v.label, b.mode, b.source_text, b.scope, b.locator_json, v.description, b.created_at
FROM variable_bindings b JOIN variable_defs v ON v.id = b.variable_id";

fn binding_row(row: &Row<'_>) -> rusqlite::Result<VariableBindingDto> {
    fn invalid_enum(column: usize) -> rusqlite::Error {
        rusqlite::Error::FromSqlConversionFailure(
            column, rusqlite::types::Type::Text, Box::new(AppError::invalid("Unknown binding enum")),
        )
    }
    let mode = match row.get::<_, String>(5)?.as_str() {
        "global_text" => BindingMode::GlobalText,
        "exact_occurrence" => BindingMode::ExactOccurrence,
        _ => return Err(invalid_enum(5)),
    };
    let scope = match row.get::<_, String>(7)?.as_str() {
        "all" => BindingScope::All,
        "body_only" => BindingScope::BodyOnly,
        "shape_only" => BindingScope::ShapeOnly,
        _ => return Err(invalid_enum(7)),
    };
    let locator = row.get::<_, Option<String>>(8)?
        .and_then(|json| serde_json::from_str(&json).ok());
    Ok(VariableBindingDto {
        id: row.get(0)?, fragment_id: row.get(1)?, variable_id: row.get(2)?,
        variable_key: row.get(3)?, variable_label: row.get(4)?,
        variable_description: row.get(9)?, mode,
        source_text: row.get(6)?, scope, locator, stale: false, stale_reason: None,
        excluded_in_fragment: false, match_count_in_fragment: 0,
        global_affected_fragments: 0, global_affected_occurrences: 0,
    })
}

fn binding_by_id(conn: &Connection, binding_id: i64) -> Result<VariableBindingDto> {
    require_row(conn.query_row(&format!("{BINDING_SELECT} WHERE b.id = ?1"), [binding_id], binding_row),
        "Binding", binding_id)
}

fn fragment_binding_candidates(
    conn: &Connection, fragment: &Fragment, include_inactive: bool,
) -> Result<Vec<VariableBindingDto>> {
    Ok(collect(conn, &format!(
        "{BINDING_SELECT}
         WHERE (b.mode = 'exact_occurrence' AND b.fragment_id = ?1)
            OR (b.mode = 'global_text' AND (?2 OR (?3 AND NOT EXISTS (
                SELECT 1 FROM fragment_global_exclusions e WHERE e.fragment_id = ?1 AND e.binding_id = b.id
            ))))
         ORDER BY b.id"
    ), params![fragment.id, include_inactive, !fragment.global_decoupled], binding_row)?)
}

fn effective_bindings_for_render(
    conn: &Connection, fragment: &Fragment, parsed: &ParsedRtf,
) -> Result<Vec<VariableBindingDto>> {
    let mut bindings = fragment_binding_candidates(conn, fragment, false)?;
    bindings.retain(|binding| binding.mode == BindingMode::ExactOccurrence ||
        global_match_count(parsed, binding) > 0);
    Ok(bindings)
}

fn global_match_count(parsed: &ParsedRtf, binding: &VariableBindingDto) -> usize {
    if parsed.meta.editable {
        replacer::global_matches(parsed, binding.scope, &binding.source_text).len()
    } else {
        0
    }
}

fn describe_binding(
    conn: &Connection, binding: &mut VariableBindingDto, fragment_id: Option<i64>,
) -> Result<()> {
    if binding.mode == BindingMode::ExactOccurrence {
        let count = i64::from(!binding.stale);
        binding.match_count_in_fragment = count as usize;
        binding.global_affected_fragments = count;
        binding.global_affected_occurrences = count;
        return Ok(());
    }
    let (fragments, occurrences) = conn.prepare_cached(
        "SELECT count(*), coalesce(sum(m.match_count), 0)
         FROM fragment_global_matches m JOIN fragments f ON f.id = m.fragment_id
         WHERE m.binding_id = ?1 AND m.match_count > 0 AND f.global_decoupled = 0
           AND NOT EXISTS (
               SELECT 1 FROM fragment_global_exclusions e
               WHERE e.fragment_id = m.fragment_id AND e.binding_id = m.binding_id
           )",
    )?.query_row([binding.id], |row| Ok((row.get(0)?, row.get(1)?)))?;
    binding.global_affected_fragments = fragments;
    binding.global_affected_occurrences = occurrences;
    if let Some(fragment_id) = fragment_id {
        binding.excluded_in_fragment = conn.prepare_cached(
            "SELECT 1 FROM fragment_global_exclusions WHERE fragment_id = ?1 AND binding_id = ?2",
        )?.exists(params![fragment_id, binding.id])?;
    }
    Ok(())
}

fn duplicate_global_rule(
    conn: &Connection, source: &str, scope: BindingScope, except_id: Option<i64>,
) -> Result<Option<(i64, i64)>> {
    Ok(conn.query_row(
        "SELECT id, variable_id FROM variable_bindings WHERE mode = 'global_text'
         AND source_text = ?1 AND scope = ?2 AND (?3 IS NULL OR id != ?3) ORDER BY id LIMIT 1",
        params![source, scope.as_str(), except_id], |row| Ok((row.get(0)?, row.get(1)?)),
    ).optional()?)
}

fn set_exclusion(conn: &Connection, fragment_id: i64, binding_id: i64, excluded: bool) -> Result<()> {
    if excluded {
        conn.execute(
            "INSERT OR IGNORE INTO fragment_global_exclusions(fragment_id, binding_id, created_at) VALUES (?1, ?2, ?3)",
            params![fragment_id, binding_id, now()],
        )?;
    } else {
        conn.execute(
            "DELETE FROM fragment_global_exclusions WHERE fragment_id = ?1 AND binding_id = ?2",
            params![fragment_id, binding_id],
        )?;
    }
    Ok(())
}

fn binding_result(
    conn: &Connection, mut binding: VariableBindingDto,
    context: Option<(&Fragment, &ParsedRtf)>, mut warnings: Vec<String>,
) -> Result<UpdateBindingResult> {
    if let Some((fragment, parsed)) = context {
        mark_stale(&mut binding, parsed, &fragment.content_hash);
        if binding.mode == BindingMode::GlobalText {
            binding.match_count_in_fragment = global_match_count(parsed, &binding);
            if binding.match_count_in_fragment == 0 {
                warnings.push("Source text does not occur in the binding scope".into());
            }
            if fragment.global_decoupled {
                warnings.push("当前片段已解除与全文内变量规则的关联".into());
            }
        }
    }
    describe_binding(conn, &mut binding, context.map(|(fragment, _)| fragment.id))?;
    let match_count = i32::try_from(binding.match_count_in_fragment)
        .map_err(|_| AppError::invalid("Too many matches"))?;
    Ok(UpdateBindingResult {
        match_count, global_affected_fragments: binding.global_affected_fragments,
        global_affected_occurrences: binding.global_affected_occurrences, binding, warnings,
    })
}

fn mark_stale(binding: &mut VariableBindingDto, parsed: &ParsedRtf, hash: &str) {
    binding.stale_reason = replacer::stale_reason(parsed, hash, binding);
    binding.stale = binding.stale_reason.is_some();
}

fn detail(
    conn: &Connection,
    fragment: Fragment,
    get_or_extract: impl FnOnce(&str, &[u8]) -> Arc<Vec<ExtractedPicture>>,
) -> Result<FragmentDetail> {
    let parsed = rtf::parse(&fragment.raw);
    let mut bindings = Vec::new();
    let mut global_affected_count = 0;
    let mut global_potential_count = 0;
    let mut decoupled_global_binding_count = 0;
    for mut binding in fragment_binding_candidates(conn, &fragment, true)? {
        if binding.mode == BindingMode::GlobalText {
            binding.match_count_in_fragment = global_match_count(&parsed, &binding);
            if binding.match_count_in_fragment == 0 {
                continue;
            }
        }
        mark_stale(&mut binding, &parsed, &fragment.content_hash);
        describe_binding(conn, &mut binding, Some(fragment.id))?;
        if binding.mode == BindingMode::GlobalText {
            let matches = binding.match_count_in_fragment as i64;
            global_potential_count += matches;
            if binding.excluded_in_fragment {
                decoupled_global_binding_count += 1;
            } else if !fragment.global_decoupled {
                global_affected_count += matches;
            }
        }
        bindings.push(binding);
    }
    let preview_html = if let Some(html) = &fragment.preview_html {
        let mut assets = collect(conn,
            "SELECT a.content_hash, a.mime_type, a.data
             FROM fragment_assets f JOIN preview_assets a ON a.content_hash = f.asset_hash
             WHERE f.fragment_id = ?1",
            [fragment.id], |row| Ok(PreviewAsset {
                hash: row.get(0)?, mime: row.get(1)?, data: row.get(2)?,
            }),
        )?;
        for asset in &mut assets {
            asset.data = storage::decode_preview_asset(std::mem::take(&mut asset.data))?;
        }
        let resolved = html_preview::resolve(html, assets);
        if html_preview::has_missing_images(&resolved) {
            let pictures = get_or_extract(&fragment.content_hash, &fragment.raw);
            Some(html_preview::backfill_missing_images(&resolved, &pictures))
        } else {
            Some(resolved)
        }
    } else {
        None
    };
    Ok(FragmentDetail {
        id: fragment.id, node_id: fragment.node_id, lang: fragment.lang, content_hash: fragment.content_hash,
        parser_version: fragment.parser_version, rtf_bytes_len: fragment.raw.len(),
        plain_text: parsed.plain_text(), preview_html, segments: parsed.segments.iter().map(|s| s.dto()).collect(),
        layout_blocks: parsed.layout_blocks,
        rtf_meta: parsed.meta, bindings, updated_at: fragment.updated_at,
        global_decoupled: fragment.global_decoupled, global_affected_count, global_potential_count,
        decoupled_global_binding_count,
    })
}

struct AssemblyChapter {
    fragment_id: i64,
    node_id: i64,
    title: String,
    kind: NodeKind,
    layout_columns: i64,
    condition_note: String,
    tags: Vec<String>,
    has_preview_html: bool,
}

#[derive(Default)]
struct AssemblySelection {
    chapters: Vec<AssemblyChapter>,
    missing_lang_node_ids: Vec<i64>,
    fallback_node_ids: Vec<i64>,
}

fn assembly_chapters(conn: &Connection, node_ids: &[i64], lang: &str, fallback: bool) -> Result<AssemblySelection> {
    let mut select = conn.prepare_cached(
        "SELECT n.title, n.kind, n.condition_note, n.tags_json, f.id, d.id,
                CASE WHEN f.id IS NOT NULL THEN f.preview_html ELSE d.preview_html END IS NOT NULL,
                n.layout_columns
         FROM nodes n
         LEFT JOIN fragments f ON f.node_id = n.id AND f.lang = ?2
         LEFT JOIN fragments d ON d.node_id = n.id AND d.lang = ?3 AND f.id IS NULL
         WHERE n.id = ?1",
    )?;
    let fallback_lang = (fallback && lang != DEFAULT_LANG).then_some(DEFAULT_LANG);
    let mut seen = HashSet::new();
    let mut selection = AssemblySelection::default();
    for &node_id in node_ids.iter().filter(|&&id| seen.insert(id)) {
        let row = select.query_row(params![node_id, lang, fallback_lang], |row| {
            let target_id: Option<i64> = row.get(4)?;
            let fallback_id: Option<i64> = row.get(5)?;
            let Some(fragment_id) = target_id.or(fallback_id) else { return Ok(None) };
            let kind = match row.get::<_, String>(1)?.as_str() {
                "normal" => NodeKind::Normal,
                "parallel" => NodeKind::Parallel,
                value => return Err(rusqlite::Error::FromSqlConversionFailure(
                    1,
                    rusqlite::types::Type::Text,
                    AppError::invalid(format!("Unknown node kind {value:?}")).into(),
                )),
            };
            Ok(Some((AssemblyChapter {
                fragment_id, node_id, title: row.get(0)?, kind, condition_note: row.get(2)?,
                tags: json_column(row, 3)?, has_preview_html: row.get(6)?, layout_columns: row.get(7)?,
            }, target_id.is_none())))
        }).optional()?.flatten();
        match row {
            Some((chapter, used_fallback)) => {
                if used_fallback {
                    selection.missing_lang_node_ids.push(node_id);
                    selection.fallback_node_ids.push(node_id);
                }
                selection.chapters.push(chapter);
            }
            None => selection.missing_lang_node_ids.push(node_id),
        }
    }
    Ok(selection)
}

fn assembly_variables(
    conn: &Connection,
    preset_id: Option<i64>,
    overrides: Option<&VariableValues>,
) -> Result<(VariableValues, Vec<AssemblyVariableUsageDto>)> {
    let variables = collect(conn,
        "SELECT id, key, label, category, description, default_value FROM variable_defs ORDER BY category, label, id",
        [], |row| Ok(AssemblyVariableUsageDto {
            variable_id: row.get(0)?, key: row.get(1)?, label: row.get(2)?,
            category: row.get(3)?, description: row.get(4)?, default_value: row.get(5)?,
            effective_value: String::new(),
            chapter_count: 0, occurrence_count: 0, unresolved_count: 0, node_ids: Vec::new(),
        }),
    )?;
    let mut values: VariableValues = variables.iter()
        .map(|variable| (variable.variable_id.to_string(), variable.default_value.clone()))
        .collect();
    if let Some(id) = preset_id {
        values.extend(super::library::preset(conn, id)?.values);
    }
    if let Some(overrides) = overrides {
        values.extend(overrides.iter().map(|(key, value)| (key.clone(), value.clone())));
    }
    Ok((values, variables))
}

#[derive(Debug, PartialEq)]
pub struct RenderedAssemblyChapter {
    pub rtf: Vec<u8>,
    pub layout_columns: u8,
}

#[derive(Debug)]
pub struct RenderedAssembly {
    pub lang: String,
    pub missing_lang_node_ids: Vec<i64>,
    pub fallback_node_ids: Vec<i64>,
    pub chapters: Vec<RenderedAssemblyChapter>,
    pub chapter_count: usize,
    pub total_replaced_count: usize,
    pub total_shape_replaced_count: usize,
    pub warnings: Vec<String>,
}

impl Database {
    pub(crate) fn rebuild_all_global_matches(&self) -> Result<()> {
        let tx = mutation(self.connection()?)?;
        tx.execute("DELETE FROM fragment_global_matches", [])?;
        let ids = collect(&tx, "SELECT id FROM fragments
            WHERE EXISTS (SELECT 1 FROM variable_bindings WHERE mode = 'global_text')",
            [], |row| row.get(0))?;
        for id in ids {
            let fragment = fragment_by_id(&tx, id)?;
            refresh_fragment_matches(&tx, id, &rtf::parse(&fragment.raw))?;
        }
        tx.commit()?;
        Ok(())
    }

    #[cfg(test)]
    pub fn get_fragment(&self, node_id: i64) -> Result<Option<FragmentDetail>> {
        self.get_fragment_for_lang(node_id, None)
    }

    pub fn get_fragment_for_lang(&self, node_id: i64, lang: Option<&str>) -> Result<Option<FragmentDetail>> {
        self.get_fragment_with_picture_cache_for_lang(node_id, lang, |_, raw| Arc::new(rtf::extract_pictures(raw)))
    }

    pub fn fragment_rtf_for_images_for_lang(&self, node_id: i64, lang: Option<&str>) -> Result<Option<(String, Vec<u8>)>> {
        Ok(fragment_for_node(self.connection()?, node_id, &normalize_lang(lang), false)?
            .map(|fragment| (fragment.content_hash, fragment.raw)))
    }

    pub fn get_fragment_with_picture_cache_for_lang(
        &self,
        node_id: i64,
        lang: Option<&str>,
        get_or_extract: impl FnOnce(&str, &[u8]) -> Arc<Vec<ExtractedPicture>>,
    ) -> Result<Option<FragmentDetail>> {
        let conn = self.connection()?;
        fragment_for_node(conn, node_id, &normalize_lang(lang), true)?
            .map(|fragment| detail(conn, fragment, get_or_extract))
            .transpose()
    }

    pub fn find_nodes_by_fragment_hashes(
        &self,
        hashes: &[String],
    ) -> Result<HashMap<String, Vec<CaptureDuplicateMatchDto>>> {
        let conn = self.connection()?;
        let distinct: HashSet<_> = hashes.iter().collect();
        let distinct: Vec<_> = distinct.into_iter().collect();
        let mut matches = HashMap::<String, Vec<CaptureDuplicateMatchDto>>::new();
        for chunk in distinct.chunks(500) {
            let parameters = vec!["?"; chunk.len()].join(", ");
            let mut stmt = conn.prepare(&format!(
                "SELECT DISTINCT f.content_hash, n.id, n.title FROM fragments f
                 JOIN nodes n ON n.id = f.node_id
                 WHERE f.content_hash IN ({parameters}) ORDER BY n.id ASC"
            ))?;
            let mut rows = stmt.query(rusqlite::params_from_iter(chunk.iter().copied()))?;
            while let Some(row) = rows.next()? {
                matches.entry(row.get(0)?).or_default().push(CaptureDuplicateMatchDto {
                    node_id: row.get(1)?,
                    title: row.get(2)?,
                });
            }
        }
        Ok(matches)
    }

    #[cfg(test)]
    pub fn save_fragment(
        &self,
        node_id: i64,
        raw: &[u8],
        preview: Option<HtmlPreview>,
        captured_formats: Vec<String>,
        warnings: Vec<String>,
    ) -> Result<CaptureResult> {
        self.save_fragment_for_lang(node_id, None, raw, preview, captured_formats, warnings)
    }

    pub fn save_fragment_for_lang(
        &self,
        node_id: i64,
        lang: Option<&str>,
        raw: &[u8],
        preview: Option<HtmlPreview>,
        captured_formats: Vec<String>,
        mut warnings: Vec<String>,
    ) -> Result<CaptureResult> {
        let conn = self.connection()?;
        let parsed = rtf::parse(raw);
        let hash = hex::encode(Sha256::digest(raw));
        let timestamp = now();
        let tx = mutation(conn)?;
        super::nodes::ensure_node(&tx, node_id)?;
        let lang = normalize_lang(lang);
        ensure_language_exists(&tx, &lang)?;
        let overwritten = tx.prepare("SELECT 1 FROM fragments WHERE node_id = ?1 AND lang = ?2")?
            .exists(params![node_id, lang])?;
        storage::insert_blob(&tx, &hash, raw, &timestamp)?;
        let fragment_id: i64 = tx.query_row(
            "INSERT INTO fragments(node_id, lang, raw_rtf, content_hash, parser_version, plain_text,
                                   preview_html, rtf_meta_json, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL, ?7, ?8, ?8)
             ON CONFLICT(node_id, lang) DO UPDATE SET
                raw_rtf = excluded.raw_rtf, content_hash = excluded.content_hash,
                parser_version = excluded.parser_version, plain_text = excluded.plain_text,
                preview_html = NULL, rtf_meta_json = excluded.rtf_meta_json, updated_at = excluded.updated_at
             RETURNING id",
            params![node_id, lang, &[] as &[u8], hash, PARSER_VERSION, parsed.plain_text(),
                serde_json::to_string(&parsed.meta)?, timestamp],
            |row| row.get(0),
        )?;
        refresh_fragment_matches(&tx, fragment_id, &parsed)?;
        tx.execute("DELETE FROM fragment_assets WHERE fragment_id = ?1", [fragment_id])?;
        tx.execute("UPDATE nodes SET updated_at = ?2 WHERE id = ?1", params![node_id, timestamp])?;
        if let Some(preview) = preview {
            let preview_result = (|| -> Result<()> {
                let preview_tx = mutation(&tx)?;
                preview_tx.execute("UPDATE fragments SET preview_html = ?2 WHERE id = ?1",
                    params![fragment_id, preview.html])?;
                for asset in preview.assets {
                    let data = storage::encode_asset(asset.data)?;
                    preview_tx.execute(
                        "INSERT OR IGNORE INTO preview_assets(content_hash, mime_type, data, created_at)
                         VALUES (?1, ?2, ?3, ?4)", params![asset.hash, asset.mime, data, timestamp],
                    )?;
                    preview_tx.execute("INSERT INTO fragment_assets(fragment_id, asset_hash) VALUES (?1, ?2)",
                        params![fragment_id, asset.hash])?;
                }
                preview_tx.commit()?;
                Ok(())
            })();
            if let Err(error) = preview_result {
                warnings.push(format!("Could not update HTML preview cache: {}", error.message));
            }
        }
        let unused_blobs = storage::collect_unused_blobs(&tx)?;
        let unused_assets = collect_unused_assets(&tx)?;
        tx.commit()?;
        if overwritten || unused_blobs != 0 || unused_assets != 0 {
            storage::incremental_vacuum(conn)?;
        }
        let fragment = self.get_fragment_for_lang(node_id, Some(&lang))?
            .ok_or_else(|| AppError::new("FRAGMENT_NOT_FOUND", format!("Node {node_id} has no fragment")))?;
        warnings.extend(fragment.rtf_meta.parse_warnings.iter().cloned());
        let stale_bindings_count = fragment.bindings.iter().filter(|binding| binding.stale).count();
        Ok(CaptureResult { fragment, captured_formats, stale_bindings_count, warnings })
    }

    #[cfg(test)]
    pub fn delete_fragment(&self, node_id: i64) -> Result<()> {
        self.delete_fragment_for_lang(node_id, None)
    }

    pub fn delete_fragment_for_lang(&self, node_id: i64, lang: Option<&str>) -> Result<()> {
        let conn = self.connection()?;
        let tx = mutation(conn)?;
        if tx.execute("DELETE FROM fragments WHERE node_id = ?1 AND lang = ?2", params![node_id, normalize_lang(lang)])? != 0 {
            tx.execute("UPDATE nodes SET updated_at = ?2 WHERE id = ?1", params![node_id, now()])?;
        }
        storage::collect_unused_blobs(&tx)?;
        collect_unused_assets(&tx)?;
        tx.commit()?;
        storage::incremental_vacuum(conn)?;
        Ok(())
    }

    pub fn copy_fragment_to_lang(
        &self,
        node_id: i64,
        from_lang: &str,
        to_lang: &str,
        get_or_extract: impl FnOnce(&str, &[u8]) -> Arc<Vec<ExtractedPicture>>,
    ) -> Result<FragmentDetail> {
        let from_lang = normalize_lang(Some(from_lang));
        let to_lang = normalize_lang(Some(to_lang));
        if from_lang == to_lang {
            return Err(AppError::invalid("源语种与目标语种不能相同"));
        }
        let conn = self.connection()?;
        let tx = mutation(conn)?;
        ensure_language_exists(&tx, &to_lang)?;
        let source = required_fragment(&tx, node_id, &from_lang)?;
        let timestamp = now();
        let fragment_id: i64 = tx.query_row(
            "INSERT INTO fragments(node_id, lang, raw_rtf, content_hash, parser_version, plain_text,
                                   preview_html, rtf_meta_json, created_at, updated_at)
             SELECT node_id, ?2, raw_rtf, content_hash, parser_version, plain_text,
                    preview_html, rtf_meta_json, ?3, ?3 FROM fragments WHERE id = ?1
             ON CONFLICT(node_id, lang) DO UPDATE SET
                 raw_rtf = excluded.raw_rtf, content_hash = excluded.content_hash,
                 parser_version = excluded.parser_version, plain_text = excluded.plain_text,
                 preview_html = excluded.preview_html, rtf_meta_json = excluded.rtf_meta_json,
                 updated_at = excluded.updated_at
             RETURNING id",
            params![source.id, to_lang, timestamp], |row| row.get(0),
        )?;
        tx.execute("DELETE FROM fragment_assets WHERE fragment_id = ?1", [fragment_id])?;
        tx.execute(
            "INSERT INTO fragment_assets(fragment_id, asset_hash)
             SELECT ?2, asset_hash FROM fragment_assets WHERE fragment_id = ?1",
            params![source.id, fragment_id],
        )?;
        refresh_fragment_matches(&tx, fragment_id, &rtf::parse(&source.raw))?;
        tx.execute("UPDATE nodes SET updated_at = ?2 WHERE id = ?1", params![node_id, timestamp])?;
        let unused_blobs = storage::collect_unused_blobs(&tx)?;
        let unused_assets = collect_unused_assets(&tx)?;
        let result = detail(&tx, fragment_by_id(&tx, fragment_id)?, get_or_extract)?;
        tx.commit()?;
        if unused_blobs != 0 || unused_assets != 0 {
            storage::incremental_vacuum(conn)?;
        }
        Ok(result)
    }

    #[cfg(test)]
    pub fn raw_fragment(&self, node_id: i64) -> Result<Vec<u8>> {
        self.raw_fragment_for_lang(node_id, None)
    }

    pub fn raw_fragment_for_lang(&self, node_id: i64, lang: Option<&str>) -> Result<Vec<u8>> {
        Ok(required_fragment(self.connection()?, node_id, &normalize_lang(lang))?.raw)
    }

    pub(crate) fn raw_fragment_by_id(&self, fragment_id: i64) -> Result<Vec<u8>> {
        Ok(read_fragment(self.connection()?, "f.id = ?1", params![fragment_id, false])?
            .ok_or_else(|| AppError::missing("Fragment", fragment_id))?.raw)
    }

    #[cfg(test)]
    pub fn render_fragment(
        &self, node_id: i64, preset_id: Option<i64>, overrides: Option<VariableValues>, produce_rtf: bool,
    ) -> Result<replacer::Rendered> {
        self.render_fragment_for_lang(node_id, None, preset_id, overrides, produce_rtf)
    }

    pub fn render_fragment_for_lang(
        &self,
        node_id: i64,
        lang: Option<&str>,
        preset_id: Option<i64>,
        overrides: Option<VariableValues>,
        produce_rtf: bool,
    ) -> Result<replacer::Rendered> {
        let conn = self.connection()?;
        let fragment = required_fragment(conn, node_id, &normalize_lang(lang))?;
        let parsed = rtf::parse(&fragment.raw);
        let bindings = effective_bindings_for_render(conn, &fragment, &parsed)?;
        let mut values = VariableValues::new();
        let mut default_value = conn.prepare_cached("SELECT default_value FROM variable_defs WHERE id = ?1")?;
        for variable_id in bindings.iter().map(|binding| binding.variable_id).collect::<HashSet<_>>() {
            let value = default_value.query_row([variable_id], |row| row.get(0))?;
            values.insert(variable_id.to_string(), value);
        }
        if let Some(id) = preset_id {
            values.extend(super::library::preset(conn, id)?.values);
        }
        if let Some(overrides) = overrides {
            values.extend(overrides);
        }
        Ok(replacer::render(&fragment.raw, &parsed, &fragment.content_hash, &bindings, &values, produce_rtf))
    }

    #[cfg(test)]
    pub(crate) fn manual_assembly_chapter_count(&self, node_ids: &[i64]) -> Result<usize> {
        self.manual_assembly_chapter_count_for_lang(node_ids, None, false)
    }

    pub(crate) fn manual_assembly_chapter_count_for_lang(
        &self, node_ids: &[i64], lang: Option<&str>, fallback_to_default_lang: bool,
    ) -> Result<usize> {
        Ok(assembly_chapters(self.connection()?, node_ids, &normalize_lang(lang), fallback_to_default_lang)?.chapters.len())
    }

    #[cfg(test)]
    pub fn preview_manual_assembly(
        &self, node_ids: &[i64], preset_id: Option<i64>, overrides: Option<VariableValues>,
    ) -> Result<ManualAssemblyPreviewResult> {
        self.preview_manual_assembly_for_lang(node_ids, None, false, preset_id, overrides.as_ref())
    }

    pub fn preview_manual_assembly_for_lang(
        &self,
        node_ids: &[i64],
        lang: Option<&str>,
        fallback_to_default_lang: bool,
        preset_id: Option<i64>,
        overrides: Option<&VariableValues>,
    ) -> Result<ManualAssemblyPreviewResult> {
        let conn = self.connection()?;
        let lang = normalize_lang(lang);
        let selection = assembly_chapters(conn, node_ids, &lang, fallback_to_default_lang)?;
        let (values, mut variables) = assembly_variables(conn, preset_id, overrides)?;
        let mut usage: HashMap<_, _> = variables.iter_mut()
            .map(|variable| (variable.variable_id, variable)).collect();
        let mut chapters = Vec::new();
        for chapter in selection.chapters {
            let fragment = fragment_by_id(conn, chapter.fragment_id)?;
            let parsed = rtf::parse(&fragment.raw);
            let bindings = effective_bindings_for_render(conn, &fragment, &parsed)?;
            let preview = replacer::render(
                &fragment.raw, &parsed, &fragment.content_hash, &bindings, &values, false,
            ).preview;
            for binding in &bindings {
                if let Some(variable) = usage.get_mut(&binding.variable_id) {
                    if variable.node_ids.last() != Some(&chapter.node_id) {
                        variable.node_ids.push(chapter.node_id);
                    }
                    variable.occurrence_count += replacer::highlights(&parsed, &fragment.content_hash, binding)
                        .into_iter().filter(|highlight| !highlight.stale).count();
                }
            }
            for issue in &preview.unresolved_bindings {
                if let Some(variable) = usage.get_mut(&issue.variable_id) {
                    variable.unresolved_count += 1;
                }
            }
            chapters.push(AssemblyChapterPreviewDto {
                node_id: chapter.node_id, title: chapter.title, kind: chapter.kind,
                layout_columns: chapter.layout_columns,
                condition_note: chapter.condition_note, tags: chapter.tags,
                has_preview_html: chapter.has_preview_html,
                ok: preview.ok, replaced_count: preview.replaced_count,
                shape_replaced_count: preview.shape_replaced_count,
                unresolved_bindings: preview.unresolved_bindings, conflicts: preview.conflicts,
                warnings: preview.warnings, segment_previews: preview.segment_previews,
            });
        }
        variables.retain(|variable| !variable.node_ids.is_empty());
        for variable in &mut variables {
            variable.chapter_count = variable.node_ids.len();
            variable.effective_value = values[&variable.variable_id.to_string()].clone();
        }
        let conflict_chapter_count = chapters.iter().filter(|chapter| !chapter.conflicts.is_empty()).count();
        let unresolved_chapter_count = chapters.iter().filter(|chapter| !chapter.unresolved_bindings.is_empty()).count();
        Ok(ManualAssemblyPreviewResult {
            lang, missing_lang_node_ids: selection.missing_lang_node_ids,
            fallback_node_ids: selection.fallback_node_ids,
            ok: conflict_chapter_count == 0 && unresolved_chapter_count == 0,
            total_chapters: chapters.len(),
            total_replaced_count: chapters.iter().map(|chapter| chapter.replaced_count).sum(),
            total_shape_replaced_count: chapters.iter().map(|chapter| chapter.shape_replaced_count).sum(),
            conflict_chapter_count, unresolved_chapter_count, chapters, variables,
        })
    }

    #[cfg(test)]
    pub fn render_manual_assembly(
        &self, node_ids: &[i64], preset_id: Option<i64>, overrides: Option<VariableValues>, allow_unresolved: bool,
    ) -> Result<RenderedAssembly> {
        self.render_manual_assembly_for_lang(node_ids, None, false, preset_id, overrides.as_ref(), allow_unresolved)
    }

    pub fn render_manual_assembly_for_lang(
        &self,
        node_ids: &[i64],
        lang: Option<&str>,
        fallback_to_default_lang: bool,
        preset_id: Option<i64>,
        overrides: Option<&VariableValues>,
        allow_unresolved: bool,
    ) -> Result<RenderedAssembly> {
        let conn = self.connection()?;
        let lang = normalize_lang(lang);
        let selection = assembly_chapters(conn, node_ids, &lang, fallback_to_default_lang)?;
        if selection.chapters.is_empty() {
            return Err(AppError::invalid("请至少选择一个已录入内容的章节进行组装"));
        }
        let (values, _) = assembly_variables(conn, preset_id, overrides)?;
        let mut chapters = Vec::with_capacity(selection.chapters.len());
        let mut total_replaced_count = 0;
        let mut total_shape_replaced_count = 0;
        let mut warnings = Vec::new();
        for chapter in selection.chapters {
            let fragment = fragment_by_id(conn, chapter.fragment_id)?;
            let parsed = rtf::parse(&fragment.raw);
            let bindings = effective_bindings_for_render(conn, &fragment, &parsed)?;
            let rendered = replacer::render(
                &fragment.raw, &parsed, &fragment.content_hash, &bindings, &values, true,
            );
            let title = chapter.title;
            let (mut bytes, result) = rendered.into_copy(allow_unresolved)
                .map_err(|error| AppError::new(&error.code, format!("章节「{title}」{}", error.message)))?;
            rtf::prepare_clipboard(&mut bytes);
            chapters.push(RenderedAssemblyChapter {
                rtf: bytes,
                layout_columns: validate_layout_columns(chapter.layout_columns)?,
            });
            total_replaced_count += result.replaced_count;
            total_shape_replaced_count += result.shape_replaced_count;
            warnings.extend(result.warnings.into_iter().map(|warning| format!("「{title}」{warning}")));
        }
        Ok(RenderedAssembly {
            lang, missing_lang_node_ids: selection.missing_lang_node_ids,
            fallback_node_ids: selection.fallback_node_ids,
            chapter_count: chapters.len(), chapters, total_replaced_count,
            total_shape_replaced_count, warnings,
        })
    }

    pub fn create_binding(&self, input: CreateBindingInput) -> Result<CreateBindingResult> {
        if input.source_text.is_empty() {
            return Err(AppError::invalid("Source text cannot be empty"));
        }
        let tx = Mutation::new(self.connection()?, rusqlite::TransactionBehavior::Immediate)?;
        let fragment = fragment_by_id(&tx, input.fragment_id)?;
        super::library::ensure_variable(&tx, input.variable_id)?;
        let parsed = rtf::parse(&fragment.raw);
        let mut warnings = Vec::new();
        let mut existing_id = None;
        let (fragment_id, locator) = match input.mode {
            BindingMode::GlobalText => {
                if let Some((id, variable_id)) = duplicate_global_rule(&tx, &input.source_text, input.scope, None)? {
                    if variable_id != input.variable_id {
                        return Err(AppError::invalid("相同源文本和范围的全文内规则已绑定到其他变量"));
                    }
                    set_exclusion(&tx, fragment.id, id, false)?;
                    existing_id = Some(id);
                    warnings.push("已存在相同的全文内变量规则，已直接复用".into());
                }
                (None, None)
            }
            BindingMode::ExactOccurrence => {
                let (Some(segment), Some(start), Some(end)) = (input.segment_id, input.char_start, input.char_end)
                    else { return Err(AppError::invalid("Exact occurrence requires segmentId, charStart and charEnd")) };
                let locator = replacer::make_locator(&parsed, &fragment.content_hash, input.scope, segment, start..end)?;
                if locator.expected_text != input.source_text {
                    return Err(AppError::invalid("Selected characters differ from sourceText"));
                }
                (Some(fragment.id), Some(serde_json::to_string(&locator)?))
            }
        };
        let binding = if let Some(id) = existing_id {
            binding_by_id(&tx, id)?
        } else {
            tx.execute(
                "INSERT INTO variable_bindings(fragment_id, variable_id, mode, source_text, scope, locator_json, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![fragment_id, input.variable_id, input.mode.as_str(), input.source_text,
                    input.scope.as_str(), locator, now()],
            )?;
            let binding = binding_by_id(&tx, tx.last_insert_rowid())?;
            if input.mode == BindingMode::GlobalText {
                refresh_binding_matches(&tx, &binding)?;
            }
            binding
        };
        let result = binding_result(&tx, binding, Some((&fragment, &parsed)), warnings)?;
        tx.commit()?;
        Ok(CreateBindingResult {
            binding: result.binding, match_count: result.match_count, warnings: result.warnings,
            global_affected_fragments: result.global_affected_fragments,
            global_affected_occurrences: result.global_affected_occurrences,
        })
    }

    pub fn update_binding(&self, input: UpdateBindingInput) -> Result<UpdateBindingResult> {
        let tx = Mutation::new(self.connection()?, rusqlite::TransactionBehavior::Immediate)?;
        let mut binding = binding_by_id(&tx, input.binding_id)?;
        let previous_mode = binding.mode;
        let previous_fragment_id = binding.fragment_id;
        let previous_scope = binding.scope;
        let mut source_text = input.source_text.as_deref().unwrap_or(&binding.source_text).to_owned();
        if source_text.is_empty() {
            return Err(AppError::invalid("Source text cannot be empty"));
        }
        binding.mode = input.mode.unwrap_or(binding.mode);
        binding.scope = input.scope.unwrap_or(binding.scope);
        binding.variable_id = input.variable_id.unwrap_or(binding.variable_id);
        super::library::ensure_variable(&tx, binding.variable_id)?;
        let context_id = input.fragment_id.or(previous_fragment_id);
        let fragment = context_id.map(|id| fragment_by_id(&tx, id)).transpose()?;
        let parsed = fragment.as_ref().map(|fragment| rtf::parse(&fragment.raw));
        let context = fragment.as_ref().zip(parsed.as_ref());
        let locator_json = match binding.mode {
            BindingMode::GlobalText => {
                if duplicate_global_rule(&tx, &source_text, binding.scope, Some(binding.id))?.is_some() {
                    return Err(AppError::invalid("相同源文本和范围的全文内规则已存在"));
                }
                binding.fragment_id = None;
                None
            }
            BindingMode::ExactOccurrence => {
                let (fragment, parsed) = context.ok_or_else(|| AppError::invalid("Exact occurrence requires fragmentId"))?;
                binding.fragment_id = Some(fragment.id);
                let selection = match (input.segment_id, input.char_start, input.char_end) {
                    (Some(segment), Some(start), Some(end)) => Some((segment, start..end)),
                    (None, None, None) if previous_mode == BindingMode::GlobalText => {
                        let matches = replacer::global_matches(parsed, binding.scope, &source_text);
                        match matches.as_slice() {
                            [(segment, chars)] if parsed.meta.editable => Some((*segment, chars.clone())),
                            _ => return Err(AppError::invalid(
                                "该全文变量在当前片段有 0 处或多处匹配，请在片段中划选精准锚点位置",
                            )),
                        }
                    }
                    (None, None, None) if previous_fragment_id == binding.fragment_id => None,
                    _ => return Err(AppError::invalid("Re-anchoring requires segmentId, charStart and charEnd")),
                };
                if let Some((segment, chars)) = selection {
                    let locator = replacer::make_locator(parsed, &fragment.content_hash, binding.scope, segment, chars)?;
                    source_text = locator.expected_text.clone();
                    Some(serde_json::to_string(&locator)?)
                } else {
                    if previous_scope != binding.scope {
                        if let Some(reason) = replacer::stale_reason(parsed, &fragment.content_hash, &binding) {
                            return Err(AppError::invalid(reason));
                        }
                    }
                    source_text.clone_from(&binding.source_text);
                    // Keep the stored locator verbatim when the anchor is unchanged.
                    tx.query_row("SELECT locator_json FROM variable_bindings WHERE id = ?1",
                        [binding.id], |row| row.get(0))?
                }
            }
        };
        tx.execute(
            "UPDATE variable_bindings SET fragment_id = ?2, variable_id = ?3, mode = ?4,
                source_text = ?5, scope = ?6, locator_json = ?7 WHERE id = ?1",
            params![binding.id, binding.fragment_id, binding.variable_id, binding.mode.as_str(),
                source_text, binding.scope.as_str(), locator_json],
        )?;
        let binding = binding_by_id(&tx, binding.id)?;
        if binding.mode == BindingMode::GlobalText {
            refresh_binding_matches(&tx, &binding)?;
        } else if previous_mode == BindingMode::GlobalText {
            tx.execute("DELETE FROM fragment_global_matches WHERE binding_id = ?1", [binding.id])?;
            tx.execute("DELETE FROM fragment_global_exclusions WHERE binding_id = ?1", [binding.id])?;
        }
        let result = binding_result(&tx, binding, context, Vec::new())?;
        tx.commit()?;
        Ok(result)
    }

    #[cfg(test)]
    pub fn set_fragment_global_decoupled(
        &self, node_id: i64, decoupled: bool,
        get_or_extract: impl FnOnce(&str, &[u8]) -> Arc<Vec<ExtractedPicture>>,
    ) -> Result<FragmentDetail> {
        self.set_fragment_global_decoupled_for_lang(node_id, None, decoupled, get_or_extract)
    }

    pub fn set_fragment_global_decoupled_for_lang(
        &self, node_id: i64, lang: Option<&str>, decoupled: bool,
        get_or_extract: impl FnOnce(&str, &[u8]) -> Arc<Vec<ExtractedPicture>>,
    ) -> Result<FragmentDetail> {
        let tx = mutation(self.connection()?)?;
        let lang = normalize_lang(lang);
        changed(tx.execute(
            "UPDATE fragments SET global_decoupled = ?2 WHERE node_id = ?1 AND lang = ?3",
            params![node_id, decoupled, lang],
        )?, "Fragment for node", node_id)?;
        let result = detail(&tx, required_fragment(&tx, node_id, &lang)?, get_or_extract)?;
        tx.commit()?;
        Ok(result)
    }

    pub fn set_fragment_binding_excluded(&self, fragment_id: i64, binding_id: i64, excluded: bool) -> Result<()> {
        let tx = mutation(self.connection()?)?;
        require_row(tx.query_row("SELECT 1 FROM fragments WHERE id = ?1", [fragment_id], |_| Ok(())),
            "Fragment", fragment_id)?;
        if binding_by_id(&tx, binding_id)?.mode != BindingMode::GlobalText {
            return Err(AppError::invalid("Only global text bindings can be excluded"));
        }
        set_exclusion(&tx, fragment_id, binding_id, excluded)?;
        tx.commit()?;
        Ok(())
    }

    pub fn delete_binding(&self, id: i64) -> Result<()> {
        changed(self.connection()?.execute("DELETE FROM variable_bindings WHERE id = ?1", [id])?, "Binding", id)
    }

    pub fn rebind_stale_binding(
        &self, id: i64, segment_id: i64, char_start: usize, char_end: usize,
    ) -> Result<VariableBindingDto> {
        let tx = mutation(self.connection()?)?;
        let binding = binding_by_id(&tx, id)?;
        let fragment_id = binding.fragment_id.ok_or_else(|| {
            AppError::invalid("Only stale exact occurrence bindings can be rebound")
        })?;
        let fragment = fragment_by_id(&tx, fragment_id)?;
        let parsed = rtf::parse(&fragment.raw);
        if replacer::stale_reason(&parsed, &fragment.content_hash, &binding).is_none() {
            return Err(AppError::invalid("Only stale exact occurrence bindings can be rebound"));
        }
        let locator = replacer::make_locator(&parsed, &fragment.content_hash, binding.scope, segment_id, char_start..char_end)?;
        tx.execute(
            "UPDATE variable_bindings SET source_text = ?2, locator_json = ?3 WHERE id = ?1",
            params![id, locator.expected_text, serde_json::to_string(&locator)?],
        )?;
        let mut binding = binding_by_id(&tx, id)?;
        mark_stale(&mut binding, &parsed, &fragment.content_hash);
        describe_binding(&tx, &mut binding, Some(fragment.id))?;
        tx.commit()?;
        Ok(binding)
    }

    #[cfg(test)]
    pub fn locate_variable_matches(
        &self, node_id: i64, variable_id: Option<i64>, binding_id: Option<i64>,
    ) -> Result<Vec<MatchHighlightDto>> {
        self.locate_variable_matches_for_lang(node_id, None, variable_id, binding_id)
    }

    pub fn locate_variable_matches_for_lang(
        &self, node_id: i64, lang: Option<&str>, variable_id: Option<i64>, binding_id: Option<i64>,
    ) -> Result<Vec<MatchHighlightDto>> {
        let conn = self.connection()?;
        let fragment = required_fragment(conn, node_id, &normalize_lang(lang))?;
        let parsed = rtf::parse(&fragment.raw);
        Ok(effective_bindings_for_render(conn, &fragment, &parsed)?.iter()
            .filter(|binding| variable_id.is_none_or(|id| binding.variable_id == id) &&
                binding_id.is_none_or(|id| binding.id == id))
            .flat_map(|binding| replacer::highlights(&parsed, &fragment.content_hash, binding))
            .collect())
    }
}
