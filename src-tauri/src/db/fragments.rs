use super::*;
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
    raw: Vec<u8>,
    content_hash: String,
    parser_version: i64,
    preview_html: Option<String>,
    updated_at: String,
}

const FRAGMENT_SELECT: &str =
    "SELECT f.id, f.node_id, f.raw_rtf, f.content_hash, f.parser_version,
            CASE WHEN ?2 THEN f.preview_html END,
            f.updated_at, b.encoding, b.raw_size, b.data
     FROM fragments f LEFT JOIN rtf_blobs b ON b.content_hash = f.content_hash";

pub(super) fn refresh_non_editable_metadata(conn: &Connection) -> Result<()> {
    let tx = conn.unchecked_transaction()?;
    let ids = collect(&tx,
        "SELECT id FROM fragments WHERE json_extract(rtf_meta_json, '$.editable') IS NOT 1",
        [], |row| row.get::<_, i64>(0),
    )?;
    let mut update = tx.prepare(
        "UPDATE fragments SET rtf_meta_json = ?2, plain_text = ?3, parser_version = ?4 WHERE id = ?1",
    )?;
    for id in ids {
        let fragment = fragment_by_id(&tx, id)?;
        let parsed = rtf::parse(&fragment.raw);
        if parsed.meta.editable {
            update.execute(params![id, serde_json::to_string(&parsed.meta)?,
                parsed.plain_text(), PARSER_VERSION])?;
        }
    }
    drop(update);
    tx.commit()?;
    Ok(())
}

fn read_fragment(conn: &Connection, filter: &str, id: i64, include_html: bool) -> Result<Option<Fragment>> {
    let mut statement = conn.prepare_cached(&format!("{FRAGMENT_SELECT} WHERE {filter} = ?1"))?;
    let mut rows = statement.query(params![id, include_html])?;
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
    })
}

fn fragment_for_node(conn: &Connection, node_id: i64) -> Result<Option<Fragment>> {
    read_fragment(conn, "f.node_id", node_id, true)
}

fn required_fragment(conn: &Connection, node_id: i64) -> Result<Fragment> {
    fragment_for_node(conn, node_id)?.ok_or_else(|| AppError::new(
        "FRAGMENT_NOT_FOUND", format!("Node {node_id} has no fragment"),
    ))
}

fn fragment_by_id(conn: &Connection, id: i64) -> Result<Fragment> {
    read_fragment(conn, "f.id", id, true)?.ok_or_else(|| AppError::missing("Fragment", id))
}

const BINDING_SELECT: &str = "
SELECT b.id, b.fragment_id, b.variable_id, v.key, v.label, b.mode, b.source_text, b.scope, b.locator_json, v.description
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
    })
}

fn binding_by_id(conn: &Connection, binding_id: i64) -> Result<VariableBindingDto> {
    require_row(conn.query_row(&format!("{BINDING_SELECT} WHERE b.id = ?1"), [binding_id], binding_row),
        "Binding", binding_id)
}

fn bindings(conn: &Connection, fragment_id: i64) -> Result<Vec<VariableBindingDto>> {
    Ok(collect(conn, &format!("{BINDING_SELECT} WHERE b.fragment_id = ?1 ORDER BY b.id"),
        [fragment_id], binding_row)?)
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
    let mut bindings = bindings(conn, fragment.id)?;
    for binding in &mut bindings {
        mark_stale(binding, &parsed, &fragment.content_hash);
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
            asset.data = storage::decode_asset(std::mem::take(&mut asset.data))?;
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
        id: fragment.id, node_id: fragment.node_id, content_hash: fragment.content_hash,
        parser_version: fragment.parser_version, rtf_bytes_len: fragment.raw.len(),
        plain_text: parsed.plain_text(), preview_html, segments: parsed.segments.iter().map(|s| s.dto()).collect(),
        rtf_meta: parsed.meta, bindings, updated_at: fragment.updated_at,
    })
}

struct AssemblyChapter {
    node_id: i64,
    title: String,
    kind: NodeKind,
    condition_note: String,
    tags: Vec<String>,
    has_preview_html: bool,
}

fn assembly_chapters(conn: &Connection, node_ids: &[i64]) -> Result<Vec<AssemblyChapter>> {
    let mut select = conn.prepare_cached(
        "SELECT n.title, n.kind, n.condition_note, n.tags_json, f.preview_html IS NOT NULL
         FROM nodes n JOIN fragments f ON f.node_id = n.id WHERE n.id = ?1",
    )?;
    let mut seen = HashSet::new();
    let mut chapters = Vec::new();
    for &node_id in node_ids.iter().filter(|&&id| seen.insert(id)) {
        let chapter = select.query_row([node_id], |row| {
            let kind = match row.get::<_, String>(1)?.as_str() {
                "normal" => NodeKind::Normal,
                "parallel" => NodeKind::Parallel,
                value => return Err(rusqlite::Error::FromSqlConversionFailure(
                    1,
                    rusqlite::types::Type::Text,
                    AppError::invalid(format!("Unknown node kind {value:?}")).into(),
                )),
            };
            Ok(AssemblyChapter {
                node_id, title: row.get(0)?, kind, condition_note: row.get(2)?,
                tags: json_column(row, 3)?, has_preview_html: row.get(4)?,
            })
        }).optional()?;
        chapters.extend(chapter);
    }
    Ok(chapters)
}

fn assembly_variables(
    conn: &Connection,
    preset_id: Option<i64>,
    overrides: Option<VariableValues>,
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
        values.extend(overrides);
    }
    Ok((values, variables))
}

#[derive(Debug)]
pub struct RenderedAssembly {
    pub rtf_chapters: Vec<Vec<u8>>,
    pub chapter_count: usize,
    pub total_replaced_count: usize,
    pub total_shape_replaced_count: usize,
    pub warnings: Vec<String>,
}

impl Database {
    pub fn get_fragment(&self, node_id: i64) -> Result<Option<FragmentDetail>> {
        self.get_fragment_with_picture_cache(node_id, |_, raw| Arc::new(rtf::extract_pictures(raw)))
    }

    pub fn fragment_rtf_for_images(&self, node_id: i64) -> Result<Option<(String, Vec<u8>)>> {
        Ok(read_fragment(self.connection()?, "f.node_id", node_id, false)?
            .map(|fragment| (fragment.content_hash, fragment.raw)))
    }

    pub fn get_fragment_with_picture_cache(
        &self,
        node_id: i64,
        get_or_extract: impl FnOnce(&str, &[u8]) -> Arc<Vec<ExtractedPicture>>,
    ) -> Result<Option<FragmentDetail>> {
        let conn = self.connection()?;
        fragment_for_node(conn, node_id)?
            .map(|fragment| detail(conn, fragment, get_or_extract))
            .transpose()
    }

    pub fn save_fragment(
        &self,
        node_id: i64,
        raw: &[u8],
        preview: Option<HtmlPreview>,
        captured_formats: Vec<String>,
        mut warnings: Vec<String>,
    ) -> Result<CaptureResult> {
        let conn = self.connection()?;
        let parsed = rtf::parse(raw);
        let hash = hex::encode(Sha256::digest(raw));
        let timestamp = now();
        let mut tx = conn.unchecked_transaction()?;
        super::nodes::ensure_node(&tx, node_id)?;
        let overwritten = tx.prepare("SELECT 1 FROM fragments WHERE node_id = ?1")?.exists([node_id])?;
        storage::insert_blob(&tx, &hash, raw, &timestamp)?;
        let fragment_id: i64 = tx.query_row(
            "INSERT INTO fragments(node_id, raw_rtf, content_hash, parser_version, plain_text,
                                   preview_html, rtf_meta_json, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, NULL, ?6, ?7, ?7)
             ON CONFLICT(node_id) DO UPDATE SET
                raw_rtf = excluded.raw_rtf, content_hash = excluded.content_hash,
                parser_version = excluded.parser_version, plain_text = excluded.plain_text,
                preview_html = NULL, rtf_meta_json = excluded.rtf_meta_json, updated_at = excluded.updated_at
             RETURNING id",
            params![node_id, &[] as &[u8], hash, PARSER_VERSION, parsed.plain_text(),
                serde_json::to_string(&parsed.meta)?, timestamp],
            |row| row.get(0),
        )?;
        tx.execute("DELETE FROM fragment_assets WHERE fragment_id = ?1", [fragment_id])?;
        tx.execute("UPDATE nodes SET updated_at = ?2 WHERE id = ?1", params![node_id, timestamp])?;
        if let Some(preview) = preview {
            let preview_result = (|| -> Result<()> {
                let preview_tx = tx.savepoint()?;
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
        let fragment = self.get_fragment(node_id)?
            .ok_or_else(|| AppError::new("FRAGMENT_NOT_FOUND", format!("Node {node_id} has no fragment")))?;
        warnings.extend(fragment.rtf_meta.parse_warnings.iter().cloned());
        let stale_bindings_count = fragment.bindings.iter().filter(|binding| binding.stale).count();
        Ok(CaptureResult { fragment, captured_formats, stale_bindings_count, warnings })
    }

    pub fn delete_fragment(&self, node_id: i64) -> Result<()> {
        let conn = self.connection()?;
        let tx = conn.unchecked_transaction()?;
        if tx.execute("DELETE FROM fragments WHERE node_id = ?1", [node_id])? != 0 {
            tx.execute("UPDATE nodes SET updated_at = ?2 WHERE id = ?1", params![node_id, now()])?;
        }
        storage::collect_unused_blobs(&tx)?;
        collect_unused_assets(&tx)?;
        tx.commit()?;
        storage::incremental_vacuum(conn)?;
        Ok(())
    }

    pub fn raw_fragment(&self, node_id: i64) -> Result<Vec<u8>> {
        Ok(required_fragment(self.connection()?, node_id)?.raw)
    }

    pub fn render_fragment(
        &self,
        node_id: i64,
        preset_id: Option<i64>,
        overrides: Option<VariableValues>,
        produce_rtf: bool,
    ) -> Result<replacer::Rendered> {
        let conn = self.connection()?;
        let fragment = required_fragment(conn, node_id)?;
        let parsed = rtf::parse(&fragment.raw);
        let bindings = bindings(conn, fragment.id)?;
        let mut values: VariableValues = collect(conn,
            "SELECT DISTINCT CAST(v.id AS TEXT), v.default_value FROM variable_defs v
             JOIN variable_bindings b ON v.id = b.variable_id WHERE b.fragment_id = ?1",
             [fragment.id], |row| Ok((row.get(0)?, row.get(1)?)),
        )?.into_iter().collect();
        if let Some(id) = preset_id {
            values.extend(super::library::preset(conn, id)?.values);
        }
        if let Some(overrides) = overrides {
            values.extend(overrides);
        }
        Ok(replacer::render(&fragment.raw, &parsed, &fragment.content_hash, &bindings, &values, produce_rtf))
    }

    pub(crate) fn manual_assembly_chapter_count(&self, node_ids: &[i64]) -> Result<usize> {
        Ok(assembly_chapters(self.connection()?, node_ids)?.len())
    }

    pub fn preview_manual_assembly(
        &self,
        node_ids: &[i64],
        preset_id: Option<i64>,
        overrides: Option<VariableValues>,
    ) -> Result<ManualAssemblyPreviewResult> {
        let conn = self.connection()?;
        let (values, mut variables) = assembly_variables(conn, preset_id, overrides)?;
        let mut usage: HashMap<_, _> = variables.iter_mut()
            .map(|variable| (variable.variable_id, variable)).collect();
        let mut chapters = Vec::new();
        for chapter in assembly_chapters(conn, node_ids)? {
            let Some(fragment) = read_fragment(conn, "f.node_id", chapter.node_id, false)? else {
                continue;
            };
            let parsed = rtf::parse(&fragment.raw);
            let bindings = bindings(conn, fragment.id)?;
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
            ok: conflict_chapter_count == 0 && unresolved_chapter_count == 0,
            total_chapters: chapters.len(),
            total_replaced_count: chapters.iter().map(|chapter| chapter.replaced_count).sum(),
            total_shape_replaced_count: chapters.iter().map(|chapter| chapter.shape_replaced_count).sum(),
            conflict_chapter_count, unresolved_chapter_count, chapters, variables,
        })
    }

    pub fn render_manual_assembly(
        &self,
        node_ids: &[i64],
        preset_id: Option<i64>,
        overrides: Option<VariableValues>,
        allow_unresolved: bool,
    ) -> Result<RenderedAssembly> {
        let conn = self.connection()?;
        let chapters = assembly_chapters(conn, node_ids)?;
        if chapters.is_empty() {
            return Err(AppError::invalid("请至少选择一个已录入内容的章节进行组装"));
        }
        let (values, _) = assembly_variables(conn, preset_id, overrides)?;
        let mut rtf_chapters = Vec::with_capacity(chapters.len());
        let mut total_replaced_count = 0;
        let mut total_shape_replaced_count = 0;
        let mut warnings = Vec::new();
        for chapter in chapters {
            let Some(fragment) = read_fragment(conn, "f.node_id", chapter.node_id, false)? else {
                continue;
            };
            let parsed = rtf::parse(&fragment.raw);
            let bindings = bindings(conn, fragment.id)?;
            let rendered = replacer::render(
                &fragment.raw, &parsed, &fragment.content_hash, &bindings, &values, true,
            );
            let title = chapter.title;
            let (mut bytes, result) = rendered.into_copy(allow_unresolved)
                .map_err(|error| AppError::new(&error.code, format!("章节「{title}」{}", error.message)))?;
            rtf::prepare_clipboard(&mut bytes);
            rtf_chapters.push(bytes);
            total_replaced_count += result.replaced_count;
            total_shape_replaced_count += result.shape_replaced_count;
            warnings.extend(result.warnings.into_iter().map(|warning| format!("「{title}」{warning}")));
        }
        if rtf_chapters.is_empty() {
            return Err(AppError::invalid("请至少选择一个已录入内容的章节进行组装"));
        }
        Ok(RenderedAssembly {
            chapter_count: rtf_chapters.len(), rtf_chapters, total_replaced_count,
            total_shape_replaced_count, warnings,
        })
    }

    pub fn create_binding(&self, input: CreateBindingInput) -> Result<CreateBindingResult> {
        if input.source_text.is_empty() {
            return Err(AppError::invalid("Source text cannot be empty"));
        }
        let tx = self.connection()?.unchecked_transaction()?;
        let fragment = fragment_by_id(&tx, input.fragment_id)?;
        super::library::ensure_variable(&tx, input.variable_id)?;
        let parsed = rtf::parse(&fragment.raw);
        replacer::ensure_editable(&parsed)?;
        let (locator, match_count) = match input.mode {
            BindingMode::GlobalText => (None, replacer::global_matches(&parsed, input.scope, &input.source_text).len()),
            BindingMode::ExactOccurrence => {
                let (Some(segment), Some(start), Some(end)) = (input.segment_id, input.char_start, input.char_end)
                    else { return Err(AppError::invalid("Exact occurrence requires segmentId, charStart and charEnd")) };
                let locator = replacer::make_locator(&parsed, &fragment.content_hash, input.scope, segment, start..end)?;
                if locator.expected_text != input.source_text {
                    return Err(AppError::invalid("Selected characters differ from sourceText"));
                }
                (Some(serde_json::to_string(&locator)?), 1)
            }
        };
        let match_count = i32::try_from(match_count).map_err(|_| AppError::invalid("Too many matches"))?;
        tx.execute(
            "INSERT INTO variable_bindings(fragment_id, variable_id, mode, source_text, scope, locator_json, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![input.fragment_id, input.variable_id, input.mode.as_str(), input.source_text,
                input.scope.as_str(), locator, now()],
        )?;
        let binding = binding_by_id(&tx, tx.last_insert_rowid())?;
        let warnings = if match_count == 0 {
            vec!["Source text does not occur in the binding scope".into()]
        } else {
            Vec::new()
        };
        tx.commit()?;
        Ok(CreateBindingResult { binding, match_count, warnings })
    }

    pub fn delete_binding(&self, id: i64) -> Result<()> {
        changed(self.connection()?.execute("DELETE FROM variable_bindings WHERE id = ?1", [id])?, "Binding", id)
    }

    pub fn rebind_stale_binding(
        &self, id: i64, segment_id: i64, char_start: usize, char_end: usize,
    ) -> Result<VariableBindingDto> {
        let tx = self.connection()?.unchecked_transaction()?;
        let binding = binding_by_id(&tx, id)?;
        let fragment = fragment_by_id(&tx, binding.fragment_id)?;
        let parsed = rtf::parse(&fragment.raw);
        if replacer::stale_reason(&parsed, &fragment.content_hash, &binding).is_none() {
            return Err(AppError::invalid("Only stale exact occurrence bindings can be rebound"));
        }
        let locator = replacer::make_locator(&parsed, &fragment.content_hash, binding.scope, segment_id, char_start..char_end)?;
        tx.execute(
            "UPDATE variable_bindings SET source_text = ?2, locator_json = ?3 WHERE id = ?1",
            params![id, locator.expected_text, serde_json::to_string(&locator)?],
        )?;
        let binding = binding_by_id(&tx, id)?;
        tx.commit()?;
        Ok(binding)
    }

    pub fn locate_variable_matches(
        &self, node_id: i64, variable_id: Option<i64>, binding_id: Option<i64>,
    ) -> Result<Vec<MatchHighlightDto>> {
        let conn = self.connection()?;
        let fragment = required_fragment(conn, node_id)?;
        let parsed = rtf::parse(&fragment.raw);
        Ok(bindings(conn, fragment.id)?.iter()
            .filter(|binding| variable_id.is_none_or(|id| binding.variable_id == id) &&
                binding_id.is_none_or(|id| binding.id == id))
            .flat_map(|binding| replacer::highlights(&parsed, &fragment.content_hash, binding))
            .collect())
    }
}
