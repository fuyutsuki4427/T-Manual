use super::{effective_bindings_for_render, read_fragment};
use crate::db::languages::{normalize_lang, DEFAULT_LANG};
use crate::db::{collect, json_column, library, Database};
use crate::error::{AppError, Result};
use crate::models::*;
use crate::rtf::{self, replacer};
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::{HashMap, HashSet};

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

fn assembly_chapters(
    conn: &Connection,
    node_ids: &[i64],
    lang: &str,
    fallback: bool,
) -> Result<AssemblySelection> {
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
        let row = select
            .query_row(params![node_id, lang, fallback_lang], |row| {
                let target_id: Option<i64> = row.get(4)?;
                let fallback_id: Option<i64> = row.get(5)?;
                let Some(fragment_id) = target_id.or(fallback_id) else {
                    return Ok(None);
                };
                let kind = match row.get::<_, String>(1)?.as_str() {
                    "normal" => NodeKind::Normal,
                    "parallel" => NodeKind::Parallel,
                    value => {
                        return Err(rusqlite::Error::FromSqlConversionFailure(
                            1,
                            rusqlite::types::Type::Text,
                            AppError::invalid(format!("Unknown node kind {value:?}")).into(),
                        ))
                    }
                };
                Ok(Some((
                    AssemblyChapter {
                        fragment_id,
                        node_id,
                        title: row.get(0)?,
                        kind,
                        condition_note: row.get(2)?,
                        tags: json_column(row, 3)?,
                        has_preview_html: row.get(6)?,
                        layout_columns: row.get(7)?,
                    },
                    target_id.is_none(),
                )))
            })
            .optional()?
            .flatten();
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
    let mut values: VariableValues = variables
        .iter()
        .map(|variable| {
            (
                variable.variable_id.to_string(),
                variable.default_value.clone(),
            )
        })
        .collect();
    library::apply_parameters(conn, &mut values, preset_id, overrides)?;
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

impl RenderedAssembly {
    // A preview may intentionally report missing chapters. The desktop writer
    // must never publish a shorter book than the user's confirmed selection.
    pub(crate) fn ensure_complete(&self) -> Result<()> {
        if self.missing_lang_node_ids.len() != self.fallback_node_ids.len() {
            return Err(AppError::new(
                "ASSEMBLY_CHANGED",
                "所选章节已删除或缺少目标语种，请刷新组装清单。",
            ));
        }
        Ok(())
    }
}

fn render_chapter(
    conn: &Connection,
    fragment_id: i64,
    values: &VariableValues,
    produce_rtf: bool,
) -> Result<(replacer::Rendered, Vec<VariableBindingDto>)> {
    let fragment = read_fragment(conn, "f.id = ?1", params![fragment_id, false])?
        .ok_or_else(|| AppError::missing("Fragment", fragment_id))?;
    let parsed = rtf::parse(&fragment.raw);
    let bindings = effective_bindings_for_render(conn, &fragment, &parsed)?;
    let rendered = replacer::render(
        &fragment.raw,
        &parsed,
        &fragment.content_hash,
        &bindings,
        values,
        produce_rtf,
    );
    Ok((rendered, bindings))
}

impl Database {
    #[cfg(test)]
    pub(crate) fn manual_assembly_chapter_count(&self, node_ids: &[i64]) -> Result<usize> {
        self.manual_assembly_chapter_count_for_lang(node_ids, None, false)
    }

    pub(crate) fn manual_assembly_chapter_count_for_lang(
        &self,
        node_ids: &[i64],
        lang: Option<&str>,
        fallback_to_default_lang: bool,
    ) -> Result<usize> {
        Ok(assembly_chapters(
            self.connection()?,
            node_ids,
            &normalize_lang(lang),
            fallback_to_default_lang,
        )?
        .chapters
        .len())
    }

    #[cfg(test)]
    pub fn preview_manual_assembly(
        &self,
        node_ids: &[i64],
        preset_id: Option<i64>,
        overrides: Option<VariableValues>,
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
        let mut usage: HashMap<_, _> = variables
            .iter_mut()
            .map(|variable| (variable.variable_id, variable))
            .collect();
        let mut chapters = Vec::new();
        for chapter in selection.chapters {
            let (rendered, bindings) = render_chapter(conn, chapter.fragment_id, &values, false)?;
            let preview = rendered.preview;
            for binding in &bindings {
                if let Some(variable) = usage.get_mut(&binding.variable_id) {
                    if variable.node_ids.last() != Some(&chapter.node_id) {
                        variable.node_ids.push(chapter.node_id);
                    }
                    variable.occurrence_count += binding.match_count_in_fragment;
                }
            }
            for issue in &preview.unresolved_bindings {
                if let Some(variable) = usage.get_mut(&issue.variable_id) {
                    variable.unresolved_count += 1;
                }
            }
            chapters.push(AssemblyChapterPreviewDto {
                node_id: chapter.node_id,
                title: chapter.title,
                kind: chapter.kind,
                layout_columns: chapter.layout_columns,
                condition_note: chapter.condition_note,
                tags: chapter.tags,
                has_preview_html: chapter.has_preview_html,
                ok: preview.ok,
                replaced_count: preview.replaced_count,
                shape_replaced_count: preview.shape_replaced_count,
                unresolved_bindings: preview.unresolved_bindings,
                conflicts: preview.conflicts,
                warnings: preview.warnings,
                segment_previews: preview.segment_previews,
            });
        }
        variables.retain(|variable| !variable.node_ids.is_empty());
        for variable in &mut variables {
            variable.chapter_count = variable.node_ids.len();
            variable.effective_value = values[&variable.variable_id.to_string()].clone();
        }
        let conflict_chapter_count = chapters
            .iter()
            .filter(|chapter| !chapter.conflicts.is_empty())
            .count();
        let unresolved_chapter_count = chapters
            .iter()
            .filter(|chapter| !chapter.unresolved_bindings.is_empty())
            .count();
        Ok(ManualAssemblyPreviewResult {
            lang,
            missing_lang_node_ids: selection.missing_lang_node_ids,
            fallback_node_ids: selection.fallback_node_ids,
            ok: !chapters.is_empty() && chapters.iter().all(|chapter| chapter.ok),
            total_chapters: chapters.len(),
            total_replaced_count: chapters.iter().map(|chapter| chapter.replaced_count).sum(),
            total_shape_replaced_count: chapters
                .iter()
                .map(|chapter| chapter.shape_replaced_count)
                .sum(),
            conflict_chapter_count,
            unresolved_chapter_count,
            chapters,
            variables,
        })
    }

    #[cfg(test)]
    pub fn render_manual_assembly(
        &self,
        node_ids: &[i64],
        preset_id: Option<i64>,
        overrides: Option<VariableValues>,
        allow_unresolved: bool,
    ) -> Result<RenderedAssembly> {
        self.render_manual_assembly_for_lang(
            node_ids,
            None,
            false,
            preset_id,
            overrides.as_ref(),
            allow_unresolved,
        )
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
            let (rendered, _) = render_chapter(conn, chapter.fragment_id, &values, true)?;
            let title = chapter.title;
            let (mut bytes, result) = rendered.into_copy(allow_unresolved).map_err(|error| {
                AppError::new(&error.code, format!("章节「{title}」{}", error.message))
            })?;
            rtf::prepare_clipboard(&mut bytes);
            chapters.push(RenderedAssemblyChapter {
                rtf: bytes,
                layout_columns: validate_layout_columns(chapter.layout_columns)?,
            });
            total_replaced_count += result.replaced_count;
            total_shape_replaced_count += result.shape_replaced_count;
            warnings.extend(
                result
                    .warnings
                    .into_iter()
                    .map(|warning| format!("「{title}」{warning}")),
            );
        }
        Ok(RenderedAssembly {
            lang,
            missing_lang_node_ids: selection.missing_lang_node_ids,
            fallback_node_ids: selection.fallback_node_ids,
            chapter_count: chapters.len(),
            chapters,
            total_replaced_count,
            total_shape_replaced_count,
            warnings,
        })
    }
}
