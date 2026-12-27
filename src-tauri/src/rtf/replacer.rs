use super::{ParsedRtf, Segment, PARSER_VERSION};
use crate::error::{AppError, Result};
use crate::models::*;
use std::borrow::Cow;
use std::collections::HashMap;
use std::ops::Range;

pub fn ensure_editable(parsed: &ParsedRtf) -> Result<()> {
    if parsed.meta.editable {
        Ok(())
    } else {
        Err(AppError::new("RTF_NOT_EDITABLE", parsed.meta.parse_warnings.join("; ")))
    }
}

fn whole_atom_spans(segment: &Segment, chars: &Range<usize>) -> bool {
    let atoms = &segment.atoms;
    chars.start < chars.end && chars.end <= atoms.len() &&
        (chars.start == 0 || atoms[chars.start - 1].byte_end <= atoms[chars.start].byte_start) &&
        (chars.end == atoms.len() || atoms[chars.end - 1].byte_end <= atoms[chars.end].byte_start) &&
        !atoms[chars.clone()].iter().any(|atom| atom.protected) &&
        !atoms[chars.start + 1..chars.end].iter().any(|atom| atom.barrier_before)
}

pub fn make_locator(
    parsed: &ParsedRtf,
    content_hash: &str,
    scope: BindingScope,
    segment_id: i64,
    chars: Range<usize>,
) -> Result<ExactLocatorDto> {
    ensure_editable(parsed)?;
    let segment = parsed.segment(segment_id).filter(|segment| scope.includes(segment.kind))
        .ok_or_else(|| AppError::invalid("Segment is missing or outside the binding scope"))?;
    if !whole_atom_spans(segment, &chars) {
        return Err(AppError::invalid("请在同一段可见正文中选择完整字符，避开换行、图片、隐藏文字和乱码。"));
    }
    let atoms = &segment.atoms;
    Ok(ExactLocatorDto {
        fragment_content_hash: content_hash.into(),
        parser_version: PARSER_VERSION,
        segment_id,
        source_byte_start: atoms[chars.start].byte_start,
        source_byte_end: atoms[chars.end - 1].byte_end,
        expected_text: atoms[chars.clone()].iter().map(|atom| atom.ch).collect(),
        prefix_context: atoms[chars.start.saturating_sub(16)..chars.start].iter().map(|a| a.ch).collect(),
        suffix_context: atoms[chars.end..chars.end.saturating_add(16).min(atoms.len())]
            .iter().map(|a| a.ch).collect(),
    })
}

fn locator_range(parsed: &ParsedRtf, binding: &VariableBindingDto) -> Option<(i64, Range<usize>)> {
    let locator = binding.locator.as_ref()?;
    let segment = parsed.segment(locator.segment_id)?;
    if !binding.scope.includes(segment.kind) {
        return None;
    }
    let atoms = &segment.atoms;
    let start = atoms.partition_point(|atom| atom.byte_start < locator.source_byte_start);
    let end = atoms.partition_point(|atom| atom.byte_end <= locator.source_byte_end);
    let chars = start..end;
    if !whole_atom_spans(segment, &chars) ||
        atoms[start].byte_start != locator.source_byte_start ||
        atoms[end - 1].byte_end != locator.source_byte_end ||
        !atoms[chars.clone()].iter().map(|atom| atom.ch).eq(locator.expected_text.chars()) ||
        locator.expected_text != binding.source_text
    {
        return None;
    }
    Some((locator.segment_id, chars))
}

pub fn stale_reason(
    parsed: &ParsedRtf,
    content_hash: &str,
    binding: &VariableBindingDto,
) -> Option<String> {
    if binding.mode != BindingMode::ExactOccurrence {
        return None;
    }
    let reason = match binding.locator.as_ref() {
        None => "Exact occurrence locator is missing",
        Some(locator) if locator.fragment_content_hash != content_hash => "Fragment content changed",
        Some(locator) if locator.parser_version != PARSER_VERSION => "RTF parser version changed",
        _ if !parsed.meta.editable => "Fragment is not editable",
        _ if locator_range(parsed, binding).is_none() => "Exact occurrence no longer matches",
        _ => return None,
    };
    Some(reason.into())
}

pub fn global_matches(
    parsed: &ParsedRtf,
    scope: BindingScope,
    source: &str,
) -> Vec<(i64, Range<usize>)> {
    let length = source.chars().count();
    if length == 0 {
        return Vec::new();
    }
    let mut ranges = Vec::new();
    for segment in parsed.segments.iter().filter(|s| scope.includes(s.kind)) {
        // Search UTF-8 text, but expose scalar offsets exactly as the editor does.
        let mut tail = segment.text.as_str();
        let mut cursor = 0;
        while let Some(offset) = tail.find(source) {
            let start = cursor + tail[..offset].chars().count();
            let range = start..start + length;
            let found = &tail[offset..];
            if whole_atom_spans(segment, &range) {
                cursor = range.end;
                ranges.push((segment.segment_id, range));
                tail = &found[source.len()..];
            } else {
                // A later, overlapping occurrence may lie wholly in visible text.
                cursor = start + 1;
                tail = &found[segment.atoms[start].ch.len_utf8()..];
            }
        }
    }
    ranges
}

pub fn binding_matches(
    parsed: &ParsedRtf,
    content_hash: &str,
    binding: &VariableBindingDto,
) -> std::result::Result<Vec<(i64, Range<usize>)>, String> {
    if let Some(reason) = stale_reason(parsed, content_hash, binding) {
        return Err(reason);
    }
    if !parsed.meta.editable {
        return Err("Fragment is not editable".into());
    }
    let matches = match binding.mode {
        BindingMode::GlobalText => global_matches(parsed, binding.scope, &binding.source_text),
        BindingMode::ExactOccurrence => locator_range(parsed, binding).into_iter().collect(),
    };
    if matches.is_empty() {
        Err("Source text does not occur in the binding scope".into())
    } else {
        Ok(matches)
    }
}

pub fn highlights(
    parsed: &ParsedRtf,
    content_hash: &str,
    binding: &VariableBindingDto,
) -> Vec<MatchHighlightDto> {
    let matches = binding_matches(parsed, content_hash, binding);
    let stale = matches.is_err() && stale_reason(parsed, content_hash, binding).is_some();
    matches.unwrap_or_else(|_| {
        if stale && parsed.meta.editable &&
            binding.locator.as_ref().is_some_and(|locator| locator.parser_version == PARSER_VERSION)
        {
            locator_range(parsed, binding).into_iter().collect()
        } else {
            Vec::new()
        }
    }).into_iter().map(|(segment_id, range)| {
        let segment = parsed.segment(segment_id).expect("resolved segment");
        MatchHighlightDto {
            binding_id: binding.id, variable_id: binding.variable_id, segment_id,
            char_start: range.start, char_end: range.end, stale,
            matched_text: segment.atoms[range].iter().map(|atom| atom.ch).collect(),
        }
    }).collect()
}

fn single_line(value: &str) -> Cow<'_, str> {
    if value.contains(['\r', '\n']) {
        Cow::Owned(value.replace("\r\n", " ").replace(['\r', '\n'], " "))
    } else {
        Cow::Borrowed(value)
    }
}

fn encode(value: &str) -> Vec<u8> {
    use std::io::Write;
    let mut bytes = br"{\uc1 ".to_vec();
    for unit in value.encode_utf16() {
        match unit {
            92 | 123 | 125 => bytes.extend_from_slice(&[b'\\', unit as u8]),
            32..=126 => bytes.push(unit as u8),
            _ => write!(bytes, "\\u{}?", unit as i16).expect("writing to Vec"),
        }
    }
    bytes.push(b'}');
    bytes
}

struct Edit<'a> {
    binding_id: i64,
    segment: &'a Segment,
    chars: Range<usize>,
    value: &'a str,
}

impl Edit<'_> {
    fn start(&self) -> usize {
        self.segment.atoms[self.chars.start].byte_start
    }

    fn end(&self) -> usize {
        self.segment.atoms[self.chars.end - 1].byte_end
    }
}

pub struct Rendered {
    pub preview: RenderPreviewResult,
    pub rtf: Option<Vec<u8>>,
}

impl Rendered {
    pub fn into_copy(self, allow_unresolved: bool) -> Result<(Vec<u8>, CopyResult)> {
        let preview = self.preview;
        if let Some(conflict) = preview.conflicts.first() {
            return Err(AppError::new("BINDING_CONFLICT", conflict.description.clone()));
        }
        let rtf = self.rtf.ok_or_else(|| AppError::new("RTF_NOT_EDITABLE", preview.warnings.join("; ")))?;
        if !allow_unresolved && !preview.unresolved_bindings.is_empty() {
            return Err(AppError::new("UNRESOLVED_BINDINGS", format!(
                "{} binding(s) could not be resolved", preview.unresolved_bindings.len()
            )));
        }
        let mut warnings = preview.warnings;
        for issue in preview.unresolved_bindings {
            warnings.push(format!("{}: {}", issue.variable_label, issue.reason));
        }
        let result = CopyResult {
            ok: true, rtf_bytes_len: rtf.len(), replaced_count: preview.replaced_count,
            shape_replaced_count: preview.shape_replaced_count, warnings,
        };
        Ok((rtf, result))
    }
}

pub fn render(
    raw: &[u8],
    parsed: &ParsedRtf,
    content_hash: &str,
    bindings: &[VariableBindingDto],
    values: &VariableValues,
    produce_rtf: bool,
) -> Rendered {
    // A whole book may define thousands of variables. Normalize only those
    // used in this chapter and borrow the common single-line case.
    let values: HashMap<_, _> = bindings.iter().filter_map(|binding| {
        let id = binding.variable_id;
        values.get(&id.to_string()).map(|value| (id, single_line(value)))
    }).collect();
    let mut warnings = parsed.meta.parse_warnings.clone();
    let mut edits = Vec::new();
    let mut unresolved_bindings = Vec::new();
    for binding in bindings {
        let value = values.get(&binding.variable_id).map(|v| v.as_ref())
            .filter(|value: &&str| !value.trim().is_empty() && !value.contains('\0'));
        match binding_matches(parsed, content_hash, binding) {
            Ok(matches) => {
                if value.is_none() {
                    unresolved_bindings.push(BindingIssue {
                        binding_id: binding.id, variable_id: binding.variable_id,
                        variable_label: binding.variable_label.clone(),
                        reason: "参数值为空或含 NUL，已保留原文".into(),
                    });
                }
                for (id, chars) in matches {
                    let segment = parsed.segment(id).expect("resolved segment");
                    let atoms = &segment.atoms[chars.clone()];
                    if atoms.iter().any(|atom| atom.style_sig != atoms[0].style_sig) {
                        warnings.push(format!(
                            "Binding {} spans formatting runs in {} at group depth {}. The replacement inherits the first character's formatting.",
                            binding.id, segment.label, atoms[0].group_depth,
                        ));
                    }
                    edits.push(Edit { binding_id: binding.id, segment, chars, value: value.unwrap_or_default() });
                }
            }
            Err(reason) => unresolved_bindings.push(BindingIssue {
                binding_id: binding.id, variable_id: binding.variable_id,
                variable_label: binding.variable_label.clone(),
                reason,
            }),
        }
    }
    edits.sort_unstable_by_key(|edit| (edit.start(), edit.end(), edit.binding_id));
    let mut conflicts = Vec::new();
    let mut active: Vec<&Edit<'_>> = Vec::new();
    for edit in &edits {
        active.retain(|other| other.end() > edit.start());
        for other in &active {
            if other.binding_id != edit.binding_id {
                conflicts.push(ConflictIssue {
                    binding_id_a: other.binding_id, binding_id_b: edit.binding_id,
                    segment_id: edit.segment.segment_id,
                    description: format!(
                        "Bindings {} and {} overlap in {}",
                        other.binding_id, edit.binding_id, edit.segment.label,
                    ),
                });
            }
        }
        active.push(edit);
    }
    // Blank parameters still claim their source ranges for conflict detection.
    // Ignoring an unresolved binding must not let another rule edit that range.
    edits.retain(|edit| !edit.value.is_empty());
    let applicable = parsed.meta.editable && conflicts.is_empty();
    let applied: &[Edit<'_>] = if applicable { &edits } else { &[] };
    let mut remaining = applied.iter().peekable();
    let segment_previews = parsed.segments.iter().map(|segment| {
        let mut rendered_text = String::new();
        let mut cursor = 0;
        let mut changed_count = 0;
        while let Some(edit) = remaining.next_if(|edit| edit.segment.segment_id == segment.segment_id) {
            rendered_text.extend(segment.atoms[cursor..edit.chars.start].iter().map(|atom| atom.ch));
            rendered_text.push_str(edit.value);
            cursor = edit.chars.end;
            changed_count += 1;
        }
        rendered_text.extend(segment.atoms[cursor..].iter().map(|atom| atom.ch));
        SegmentPreviewDto {
            segment_id: segment.segment_id, kind: segment.kind, label: segment.label.clone(),
            original_text: segment.text.clone(), rendered_text, changed_count,
        }
    }).collect();
    let rtf = (applicable && produce_rtf).then(|| apply(raw, parsed, applied));
    Rendered {
        rtf,
        preview: RenderPreviewResult {
            ok: applicable && unresolved_bindings.is_empty(),
            replaced_count: applied.len(),
            shape_replaced_count: applied.iter().filter(|edit| edit.segment.kind == SegmentKind::ShapeText).count(),
            unresolved_bindings, conflicts, warnings, segment_previews,
        },
    }
}

fn apply(raw: &[u8], parsed: &ParsedRtf, edits: &[Edit<'_>]) -> Vec<u8> {
    let mut spans: Vec<(Range<usize>, Option<&str>)> = Vec::new();
    for edit in edits {
        let mut value = Some(edit.value);
        for atom in &edit.segment.atoms[edit.chars.clone()] {
            for span in atom.spans() {
                if spans.last().is_some_and(|(last, _)| last.end >= span.end) {
                    continue;
                }
                if let Some((last, _)) = spans.last_mut().filter(|(last, _)| {
                    value.is_none() && last.end == span.start
                }) {
                    last.end = span.end;
                } else {
                    spans.push((span, value.take()));
                }
            }
        }
    }
    let mut out = Vec::with_capacity(raw.len());
    let mut cursor = 0;
    for (span, value) in spans {
        out.extend_from_slice(&raw[cursor..span.start]);
        if let Some(value) = value {
            out.extend(encode(value));
        } else if parsed.undelimited_word_ends.binary_search(&span.start).is_ok() &&
            raw.get(span.end).is_some_and(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b' ' | b'-'))
        {
            // Removing this text would expose a new parameter or delimiter to an intact word.
            out.extend_from_slice(b"{}");
        }
        cursor = span.end;
    }
    out.extend_from_slice(&raw[cursor..]);
    out
}
