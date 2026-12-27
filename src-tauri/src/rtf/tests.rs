use super::{parse, replacer, trim_clipboard_padding, PARSER_VERSION};
use crate::models::*;

fn layout_cell(col_index: usize, col_span: usize, row_span: usize, ids: &[i64]) -> TableCellDto {
    TableCellDto { col_index, col_span, row_span, segment_ids: ids.to_vec() }
}

fn layout_row(cells: Vec<TableCellDto>) -> TableRowDto {
    TableRowDto { cells }
}

fn assert_layout_complete(parsed: &super::ParsedRtf) {
    let mut ids = Vec::new();
    for block in &parsed.layout_blocks {
        match block {
            LayoutBlockDto::Paragraph { segment_id } => {
                assert_eq!(parsed.segment(*segment_id).unwrap().kind, SegmentKind::Body);
                ids.push(*segment_id);
            }
            LayoutBlockDto::Table { rows, .. } => {
                for id in rows.iter().flat_map(|row| &row.cells).flat_map(|cell| &cell.segment_ids) {
                    assert_eq!(parsed.segment(*id).unwrap().kind, SegmentKind::TableCell);
                    ids.push(*id);
                }
            }
        }
    }
    ids.sort_unstable();
    assert_eq!(ids, parsed.segments.iter().filter(|s| s.kind != SegmentKind::ShapeText)
        .map(|s| s.segment_id).collect::<Vec<_>>());
}

#[test]
fn layout_reconstructs_vehicle_dimension_grid_with_spans_and_empty_cells() {
    let parsed = parse(br"{\rtf1
\trowd\clvmgf\cellx1500\cellx5000\cellx8000 Class\cell Dimensions\cell Unit\cell\row
\trowd\clvmrg\cellx1500\cellx5000\cellx8000 SUV\cell\cell mm\cell\row
\trowd\clvmrg\cellx1500\cellx3250\cellx5000\cellx8000\cell Length\cell Width\cell Height\cell\row
\trowd\clvmrg\cellx1500\cellx3250\cellx5000\cellx8000 Other\cell 4900\cell\cell 1700\cell\row
}");
    assert_eq!(parsed.layout_blocks, vec![LayoutBlockDto::Table {
        column_widths_pct: vec![18.75, 21.875, 21.875, 37.5],
        rows: vec![
            layout_row(vec![layout_cell(0, 1, 4, &[0, 3, 8]), layout_cell(1, 2, 1, &[1]), layout_cell(3, 1, 1, &[2])]),
            layout_row(vec![layout_cell(1, 2, 1, &[]), layout_cell(3, 1, 1, &[4])]),
            layout_row(vec![layout_cell(1, 1, 1, &[5]), layout_cell(2, 1, 1, &[6]), layout_cell(3, 1, 1, &[7])]),
            layout_row(vec![layout_cell(1, 1, 1, &[9]), layout_cell(2, 1, 1, &[]), layout_cell(3, 1, 1, &[10])]),
        ],
    }]);
    assert_layout_complete(&parsed);
}

#[test]
fn layout_uses_late_and_repeated_row_defs_and_inherits_the_last_definition() {
    let parsed = parse(br"{\rtf1
\pard\intbl A\cell B\cell\trowd\trleft-200\cellx800\cellx2800\row
\pard\trowd\cellx1400\cellx2400 C\cell D\cell\trowd\trleft-200\cellx800\cellx2800\row
\pard\intbl E\cell F\cell\row
}");
    assert_eq!(parsed.layout_blocks, vec![LayoutBlockDto::Table {
        column_widths_pct: vec![100.0 / 3.0, 200.0 / 3.0],
        rows: vec![
            layout_row(vec![layout_cell(0, 1, 1, &[0]), layout_cell(1, 1, 1, &[1])]),
            layout_row(vec![layout_cell(0, 1, 1, &[2]), layout_cell(1, 1, 1, &[3])]),
            layout_row(vec![layout_cell(0, 1, 1, &[4]), layout_cell(1, 1, 1, &[5])]),
        ],
    }]);
    assert_layout_complete(&parsed);
}

#[test]
fn layout_interleaves_body_and_tables_and_excludes_shape_segments() {
    let parsed = parse(br"{\rtf1 Intro\par
\trowd\cellx1000 A\cell\row
{\shp{\*\shpinst{\shptxt Callout\trowd\trleft-500\cellx7500\cell\row}}}
\pard Middle\par
\trowd\cellx1000 B\cell\row
}");
    assert_eq!(parsed.segments[2].kind, SegmentKind::ShapeText);
    assert_eq!(parsed.layout_blocks, vec![
        LayoutBlockDto::Paragraph { segment_id: 0 },
        LayoutBlockDto::Table {
            column_widths_pct: vec![100.0],
            rows: vec![layout_row(vec![layout_cell(0, 1, 1, &[1])])],
        },
        LayoutBlockDto::Paragraph { segment_id: 3 },
        LayoutBlockDto::Table {
            column_widths_pct: vec![100.0],
            rows: vec![layout_row(vec![layout_cell(0, 1, 1, &[4])])],
        },
    ]);
    assert_layout_complete(&parsed);
    assert_eq!(serde_json::to_value(&parsed.layout_blocks[..2]).unwrap(), serde_json::json!([
        { "kind": "paragraph", "segmentId": 0 },
        { "kind": "table", "columnWidthsPct": [100.0], "rows": [
            { "cells": [{ "colIndex": 0, "colSpan": 1, "rowSpan": 1, "segmentIds": [1] }] }
        ] }
    ]));
}

#[test]
fn layout_snaps_jitter_and_keeps_stray_vertical_continuations() {
    let parsed = parse(br"{\rtf1
\trowd\clvmgf\cellx1000\cellx4000 A\cell B\cell\row
\trowd\trleft20\clvmrg\cellx1020\clvmrg\cellx4020 C\cell D\cell\row
\trowd\cellx1010\cellx4010 E\cell F\cell\row
\trowd\clvmrg\cellx1000\cellx4000 G\cell H\cell\row
}");
    assert_eq!(parsed.layout_blocks, vec![LayoutBlockDto::Table {
        column_widths_pct: vec![25.0, 75.0],
        rows: vec![
            layout_row(vec![layout_cell(0, 1, 2, &[0, 2]), layout_cell(1, 1, 1, &[1])]),
            layout_row(vec![layout_cell(1, 1, 1, &[3])]),
            layout_row(vec![layout_cell(0, 1, 1, &[4]), layout_cell(1, 1, 1, &[5])]),
            layout_row(vec![layout_cell(0, 1, 1, &[6]), layout_cell(1, 1, 1, &[7])]),
        ],
    }]);
    assert_layout_complete(&parsed);
}

#[test]
fn layout_keeps_nested_segments_and_legacy_horizontal_merge_content() {
    let parsed = parse(br"{\rtf1
\trowd\clmgf\cellx1000\clmrg\cellx2000\cellx4000
A{\pard\intbl\itap2 B\nestcell C\nestcell
{\*\nesttableprops\trowd\trleft-900\cellx300\cellx400\nestrow}\nestrow}D\cell E\cell F\cell\row
}");
    assert_eq!(parsed.plain_text(), "A\nB\nC\nD\nE\nF");
    assert_eq!(parsed.layout_blocks, vec![LayoutBlockDto::Table {
        column_widths_pct: vec![25.0, 25.0, 50.0],
        rows: vec![layout_row(vec![layout_cell(0, 2, 1, &[0, 1, 2, 3, 4]), layout_cell(2, 1, 1, &[5])])],
    }]);
    assert_layout_complete(&parsed);
}

#[test]
fn layout_splits_tables_at_empty_body_paragraph_and_flushes_unclosed_row() {
    let parsed = parse(br"{\rtf1\trowd\cellx1000 A\cell\row\pard\par\intbl B\cell C}");
    assert_eq!(parsed.segments[1].text, "\n");
    assert_eq!(parsed.layout_blocks, vec![
        LayoutBlockDto::Table {
            column_widths_pct: vec![100.0],
            rows: vec![layout_row(vec![layout_cell(0, 1, 1, &[0])])],
        },
        LayoutBlockDto::Paragraph { segment_id: 1 },
        LayoutBlockDto::Table {
            column_widths_pct: vec![50.0, 50.0],
            rows: vec![layout_row(vec![layout_cell(0, 1, 1, &[2]), layout_cell(1, 1, 1, &[3])])],
        },
    ]);
    assert_layout_complete(&parsed);
}

fn global(id: i64, source: &str) -> VariableBindingDto {
    VariableBindingDto {
        id, fragment_id: None, variable_id: id, variable_key: id.to_string(),
        variable_label: format!("Variable {id}"), variable_description: String::new(),
        mode: BindingMode::GlobalText,
        source_text: source.into(), scope: BindingScope::All, locator: None,
        stale: false, stale_reason: None, excluded_in_fragment: false, match_count_in_fragment: 0,
        global_affected_fragments: 0, global_affected_occurrences: 0,
    }
}

#[test]
fn structural_controls_hidden_text_and_images_cannot_be_parameter_spans() {
    for control in ["par", "line", "sect", "page"] {
        let raw = format!(r"{{\rtf1 A\{control} 100}}");
        let parsed = parse(raw.as_bytes());
        assert!(replacer::make_locator(&parsed, "h", BindingScope::All, 0, 0..5).is_err());
        assert!(replacer::global_matches(&parsed, BindingScope::All, "A\n100").is_empty());
    }
    let raw = br"{\rtf1 A{\pict\bin3 abc}100 {\v A100} A{\b 100}}";
    let parsed = parse(raw);
    let result = replacer::render(raw, &parsed, "h", &[global(1, "A100")], &values(&[(1, "B")]), true);
    let (bytes, outcome) = result.into_copy(false).unwrap();
    assert_eq!(outcome.replaced_count, 1);
    assert_eq!(bytes, br"{\rtf1 A{\pict\bin3 abc}100 {\v A100} {\uc1 B}{\b }}");
}

#[test]
fn blank_values_do_not_erase_a_specification_even_if_unresolved_are_allowed() {
    let raw = br"{\rtf1 PTO 540 rpm}";
    for value in ["", " \r\n ", "\t", "\0"] {
        let render = || replacer::render(raw, &parse(raw), "h", &[global(1, "540")], &values(&[(1, value)]), true);
        assert_eq!(render().into_copy(false).unwrap_err().code, "UNRESOLVED_BINDINGS");
        assert_eq!(render().into_copy(true).unwrap().0, raw);
    }
}

#[test]
fn discontiguous_surrogate_and_dbcs_spans_leave_intervening_bytes_in_place() {
    let raw = b"{\\rtf1\\ansicpg936 \\'bb\r\n\\'fa\\u-10179?{\\b\\u-8704?}A100}";
    let parsed = parse(raw);
    assert_eq!(parsed.plain_text(), "机😀A100");
    let result = replacer::render(raw, &parsed, "h", &[global(1, "机😀")], &values(&[(1, "Z")]), true);
    let bytes = result.into_copy(false).unwrap().0;
    assert_eq!(bytes, b"{\\rtf1\\ansicpg936 {\\uc1 Z}\r\n{\\b}A100}");
    assert_eq!(parse(&bytes).plain_text(), "ZA100");
}

fn values(entries: &[(i64, &str)]) -> VariableValues {
    entries.iter().map(|(key, value)| (key.to_string(), (*value).into())).collect()
}

#[test]
fn replacement_preserves_binary_and_structure_byte_for_byte() {
    let prefix = br"{\rtf1{\pict\bin5 ";
    let binary = [0x8f, 0, 0xff, b'}', b'\\'];
    let tail = br"}A{\b 100}\par untouched}";
    let raw = [prefix.as_slice(), &binary, tail].concat();
    let parsed = parse(&raw);
    assert!(parsed.meta.editable);
    assert!(parsed.meta.has_pictures);
    let rendered = replacer::render(&raw, &parsed, "hash", &[global(1, "A100")], &values(&[(1, "Z")]), true);
    assert_eq!(rendered.preview.warnings.len(), 1);
    let (actual, result) = rendered.into_copy(false).unwrap();
    let expected = [prefix.as_slice(), &binary, br"}{\uc1 Z}{\b }\par untouched}"].concat();
    assert_eq!(actual, expected);
    assert_eq!(result.replaced_count, 1);
    let mut clipboard = [raw.as_slice(), &[0, 0, 0]].concat();
    trim_clipboard_padding(&mut clipboard);
    assert_eq!(clipboard, raw);
}

#[test]
fn clipboard_padding_stops_at_the_root_terminator() {
    for (input, expected) in [
        (b"{\\rtf1 ok}\0\xAB\xCD" as &[u8], br"{\rtf1 ok}" as &[u8]),
        (b"{\\rtf1 ok}\r\n \0\xAB", b"{\\rtf1 ok}\r\n "),
        (b"{\\rtf1{\\pict\\bin3 X}\0", b"{\\rtf1{\\pict\\bin3 X}\0"),
        (b"{\\rtf1 ok}extra", b"{\\rtf1 ok}extra"),
        (b"{\\rtf1 ok}extra\0", b"{\\rtf1 ok}extra\0"),
    ] {
        let mut clipboard = input.to_vec();
        trim_clipboard_padding(&mut clipboard);
        assert_eq!(clipboard, expected);
    }
    assert!(parse(b"{\\rtf1 ok}\0 \0\r\n").meta.editable);
    for raw in [b"{\\rtf1 ok}extra" as &[u8], b"{\\rtf1 ok}\0extra"] {
        let parsed = parse(raw);
        assert!(!parsed.meta.editable);
        assert_eq!(parsed.meta.parse_warnings, ["Unexpected bytes after the RTF root group"]);
    }
}

#[test]
fn hex_nuls_are_invisible_and_preserved_in_body_shape_and_metadata() {
    let raw = br"{\rtf1 A\'00100{\shp{\*\shpinst{\sp{\sn wzName}{\sv Picture 1\'00}}{\shptxt A\'00100}}}}";
    let parsed = parse(raw);
    assert!(parsed.meta.editable);
    assert!(parsed.meta.parse_warnings.is_empty());
    assert_eq!(parsed.plain_text(), "A100\nA100");
    let rendered = replacer::render(raw, &parsed, "hash", &[global(1, "A100")], &values(&[(1, "Z")]), true);
    let (actual, result) = rendered.into_copy(false).unwrap();
    assert_eq!((result.replaced_count, result.shape_replaced_count), (2, 1));
    assert_eq!(actual, br"{\rtf1 {\uc1 Z}\'00{\shp{\*\shpinst{\sp{\sn wzName}{\sv Picture 1\'00}}{\shptxt {\uc1 Z}\'00}}}}");
}

#[test]
fn raw_nuls_are_invisible_and_preserved_in_body_and_excluded_groups() {
    let raw = b"{\\rtf1{\\*\\datastore hidden\0data}{\\*\\'00 hidden}{\\*\0 hidden}A\x00100}";
    let parsed = parse(raw);
    assert!(parsed.meta.editable);
    assert!(parsed.meta.parse_warnings.is_empty());
    assert_eq!(parsed.plain_text(), "A100");
    let rendered = replacer::render(raw, &parsed, "hash", &[global(1, "A100")], &values(&[(1, "Z")]), true);
    let (actual, _) = rendered.into_copy(false).unwrap();
    assert_eq!(actual, b"{\\rtf1{\\*\\datastore hidden\0data}{\\*\\'00 hidden}{\\*\0 hidden}{\\uc1 Z}\0}");
}

#[test]
fn replacement_group_delimits_uc_and_preserves_leading_spaces() {
    let raw = br"{\rtf1 X}";
    let parsed = parse(raw);
    for (input, expected) in [
        ("123型", br"{\rtf1 {\uc1 123\u22411?}}" as &[u8]),
        (" 型", br"{\rtf1 {\uc1  \u22411?}}"),
        ("\\{\r\n}", br"{\rtf1 {\uc1 \\\{ \}}}"),
    ] {
        let rendered = replacer::render(raw, &parsed, "hash", &[global(1, "X")], &values(&[(1, input)]), true);
        let (actual, _) = rendered.into_copy(false).unwrap();
        assert_eq!(actual, expected);
        assert!(parse(&actual).meta.editable);
    }
}

#[test]
fn replacements_do_not_cascade_and_conflicts_always_block_copy() {
    let raw = br"{\rtf1 A100 / A200}";
    let parsed = parse(raw);
    let bindings = [global(1, "A100"), global(2, "A200")];
    let replacement_values = values(&[(1, "A200"), (2, "A300"), (3, "X")]);
    let result = replacer::render(raw, &parsed, "hash", &bindings, &replacement_values, true);
    assert_eq!(result.preview.segment_previews[0].rendered_text, "A200 / A300");
    assert_eq!(parse(&result.into_copy(false).unwrap().0).plain_text(), "A200 / A300");

    let bindings = [global(1, "A100"), global(3, "100 / A")];
    let incomplete = replacer::render(raw, &parsed, "hash", &bindings, &values(&[(1, "Z"), (3, "")]), true);
    assert_eq!(incomplete.into_copy(true).unwrap_err().code, "BINDING_CONFLICT");
    let result = replacer::render(raw, &parsed, "hash", &bindings, &replacement_values, true);
    assert_eq!(result.preview.conflicts.len(), 1);
    assert_eq!(result.into_copy(true).unwrap_err().code, "BINDING_CONFLICT");
}

#[test]
fn shape_callouts_are_exact_and_segments_are_isolated() {
    let raw = br"{\rtf1 body\trowd\intbl C1\cell C2\cell\row{\shpgrp{\shp{\*\shpinst metadata{\shptxt 1}}}{\shp{\*\shpinst{\shptxt 1.1}}}{\shprslt{\shptxt hidden}}}{\nonshppict{\shptxt hidden}}tail}";
    let parsed = parse(raw);
    assert!(parsed.meta.editable);
    assert!(parsed.meta.has_group_shapes);
    assert_eq!(parsed.segments.iter().map(|s| (s.kind, s.text.as_str())).collect::<Vec<_>>(), vec![
        (SegmentKind::Body, "body"), (SegmentKind::TableCell, "C1"),
        (SegmentKind::TableCell, "C2"), (SegmentKind::ShapeText, "1"),
        (SegmentKind::ShapeText, "1.1"), (SegmentKind::Body, "tail"),
    ]);
    for source in ["bodyC1", "C1C2", "C21", "11.1", "hidden", "metadata"] {
        assert!(replacer::global_matches(&parsed, BindingScope::All, source).is_empty());
    }
    let locator = replacer::make_locator(&parsed, "hash", BindingScope::ShapeOnly, 3, 0..1).unwrap();
    assert_eq!(locator.parser_version, PARSER_VERSION);
    let mut binding = global(1, "1");
    binding.mode = BindingMode::ExactOccurrence;
    binding.scope = BindingScope::ShapeOnly;
    binding.locator = Some(locator);
    let result = replacer::render(raw, &parsed, "hash", &[binding], &values(&[(1, "9")]), true);
    assert_eq!(result.preview.shape_replaced_count, 1);
    assert_eq!(result.preview.segment_previews[3].rendered_text, "9");
    assert_eq!(result.preview.segment_previews[4].rendered_text, "1.1");
    assert_eq!(replacer::global_matches(&parsed, BindingScope::BodyOnly, "C1").len(), 1);
    assert!(replacer::global_matches(&parsed, BindingScope::BodyOnly, "1.1").is_empty());
}

#[test]
fn code_pages_fallbacks_and_surrogate_pairs_round_trip() {
    let raw = br"{\rtf1\ansicpg936 \'bb\'fa\'d0\'cd\uc2\u-10179\'3f\~\u-8704?? / \u-255??}";
    let parsed = parse(raw);
    assert!(parsed.meta.editable, "{:?}", parsed.meta.parse_warnings);
    assert_eq!(parsed.plain_text(), "机型😀 / \u{ff01}");
    let atoms = &parsed.segments[0].atoms;
    assert_eq!(&raw[atoms[2].byte_start..atoms[2].byte_end], br"\u-10179\'3f\~\u-8704??");
    let rendered = replacer::render(raw, &parsed, "hash", &[global(1, "😀")], &values(&[(1, "𠀀")]), true);
    let (out, _) = rendered.into_copy(false).unwrap();
    assert_eq!(parse(&out).plain_text(), "机型𠀀 / \u{ff01}");
    assert_eq!(parse(br"{\rtf1\ansicpg1252 \'80}").plain_text(), "€");
    assert_eq!(parse(br"{\rtf1\ansicpg65001 \'e6\'9c\'ba}").plain_text(), "机");
    assert_eq!(parse(br"{\rtf1\uc1\u-10179?\b\u-8704?}").plain_text(), "😀");
}

#[test]
fn wps_code_page_zero_and_unsigned_unicode_keep_fragments_editable() {
    let raw = b"{\\rtf1\\ansicpg0 \\'bb\\'fa\\uc2\\u22411\0\\'00\\uc1\\u40000?\\u55357?\\u56832?}";
    let parsed = parse(raw);
    assert!(parsed.meta.editable);
    assert!(parsed.meta.parse_warnings.is_empty());
    assert_eq!(parsed.meta.ansi_code_page, 936);
    assert_eq!(parsed.plain_text(), "\u{673a}\u{578b}\u{9c40}\u{1f600}");
}

#[test]
fn invalid_ansi_byte_warns_but_allows_replacements_elsewhere() {
    let raw = br"{\rtf1\ansicpg936 \'b0 A100}";
    let parsed = parse(raw);
    assert!(parsed.meta.editable);
    assert_eq!(parsed.plain_text(), "\u{fffd} A100");
    assert_eq!(parsed.meta.parse_warnings, ["Invalid character sequence for the RTF ANSI code page"]);
    let rendered = replacer::render(raw, &parsed, "hash", &[global(1, "A100")], &values(&[(1, "Z")]), true);
    let (actual, _) = rendered.into_copy(false).unwrap();
    assert_eq!(actual, br"{\rtf1\ansicpg936 \'b0 {\uc1 Z}}");
}

#[test]
fn malformed_rtf_cannot_be_rendered_and_unresolved_copy_requires_override() {
    for raw in [
        b"" as &[u8], br"{\rtf1 missing", br"{\rtf1 excess}}",
        br"{\rtf1{\pict\bin18446744073709551616 q}}", br"{\rtf1\uc-1 X}",
        br"{\rtf1\u-10179?}", br"{\rtf1\'zz}", br"{\rtf1\",
        br"{\rtf1\u-32769?}", br"{\rtf1\u65536?}",
    ] {
        assert!(!parse(raw).meta.editable, "{raw:?}");
    }
    let raw = br"{\rtf1 original}";
    let build = || replacer::render(raw, &parse(raw), "hash", &[global(1, "missing")], &values(&[(1, "value")]), true);
    assert_eq!(build().into_copy(false).unwrap_err().code, "UNRESOLVED_BINDINGS");
    let (copied, result) = build().into_copy(true).unwrap();
    assert_eq!(copied, raw);
    assert_eq!(result.warnings.len(), 1);
}

const ROTATED_LABEL: &str = concat!(
    r"{\shp {\*\shpinst \shplid1050 ",
    r"{\sp {\sn shapeType}{\sv 202}}{\sp {\sn Rotation}{\sv -5898240}}",
    r"{\sp {\sn anchorText}{\sv 0}}{\sp {\sn txflTextFlow}{\sv 0}}{\sp {\sn fFilled}{\sv 0}}{\sp {\sn fLine}{\sv 0}}",
    r"{\shptxt \pard \plain \ql {\fs28 F}{\par }}}{\shprslt {\pict }}}",
);

#[test]
fn wps_rotated_label_survives_clipboard_preparation() {
    let sibling = ROTATED_LABEL.replace("-5898240", "0").replace("28 F", "28 B");
    let raw = format!(r"{{\rtf1{{\shpgrp {{\*\shpinst {ROTATED_LABEL}{sibling}}}}}}}");
    let expected = raw.replace("-5898240", "00000000")
        .replacen(r"anchorText}{\sv 0", r"anchorText}{\sv 1", 1)
        .replacen(r"{\shptxt", concat!(
            r"{\sp {\sn dxTextLeft}{\sv 0}}{\sp {\sn dyTextTop}{\sv 0}}",
            r"{\sp {\sn dxTextRight}{\sv 0}}{\sp {\sn dyTextBottom}{\sv 0}}{\shptxt",
        ), 1)
        .replacen(r"txflTextFlow}{\sv 0", r"txflTextFlow}{\sv 2", 1)
        .replacen(r"\ql ", r"\qc ", 1);
    let mut copy = raw.into_bytes();
    let original = parse(&copy).plain_text();
    assert!(original.contains('F'));
    super::prepare_clipboard(&mut copy);
    assert_eq!(copy, expected.as_bytes());
    assert_eq!(parse(&copy).plain_text(), original);
    super::prepare_clipboard(&mut copy);
    assert_eq!(copy, expected.as_bytes());
}

#[test]
fn wps_preserves_explicit_insets_between_two_default_labels() {
    let custom = ROTATED_LABEL.replace(r"{\shptxt", r"{\sp {\sn dxTextLeft}{\sv 12700}}{\shptxt");
    let mut copy = format!(r"{{\rtf1{{\shpgrp {ROTATED_LABEL}{custom}{ROTATED_LABEL}}}}}").into_bytes();
    super::prepare_clipboard(&mut copy);
    let text = std::str::from_utf8(&copy).unwrap();
    assert_eq!(text.matches(r"dxTextLeft}{\sv 0").count(), 2);
    assert_eq!(text.matches(r"dxTextLeft}{\sv 12700").count(), 1);
    assert_eq!(text.matches(r"txflTextFlow}{\sv 2").count(), 3);
    assert!(parse(&copy).meta.editable);
}

#[test]
fn wps_leaves_other_shapes_and_binary_data_intact() {
    let grouped = format!(r"{{\shpgrp {ROTATED_LABEL}}}");
    for part in [
        ROTATED_LABEL.to_owned(),
        grouped.replace("202", "75"),
        grouped.replace("-5898240", "5898240"),
        grouped.replace(r"txflTextFlow}{\sv 0", r"txflTextFlow}{\sv 2"),
        grouped.replace(r"fLine}{\sv 0", r"fLine}{\sv 1"),
        format!(r"\bin{} {grouped}", grouped.len()),
    ] {
        let raw = format!(r"{{\rtf1 {part}}}");
        let mut copy = raw.as_bytes().to_vec();
        super::prepare_clipboard(&mut copy);
        assert_eq!(copy, raw.as_bytes());
    }
}

#[test]
fn layout_ignores_dummy_wps_trowd_inside_cells_without_cellx() {
    let raw = concat!(
        r"{\rtf1\ansi\ansicpg936",
        r"\trowd\trleft-108\clvmgf\cellx1324\cellx4323\cellx7372",
        r"\pard\intbl Tire\trowd\trleft0\cell Front\trowd\trleft0\cell 9.5-16\trowd\trleft0\cell\row",
        r"\trowd\trleft-108\clvmrg\cellx1324\cellx4323\cellx7372",
        r"\pard\intbl\trowd\trleft0\cell Rear\trowd\trleft0\cell 14.9-24\trowd\trleft0\cell\row",
        r"\trowd\trleft-108\cellx1324\cellx3022\cellx4323\cellx7372",
        r"\pard\intbl B\trowd\trleft0\cell Track\trowd\trleft0\cell Narrow\trowd\trleft0\cell 1175\trowd\trleft0\cell\row",
        r"}"
    );
    let parsed = parse(raw.as_bytes());
    assert_eq!(parsed.layout_blocks.len(), 1);
    let LayoutBlockDto::Table { rows, column_widths_pct } = &parsed.layout_blocks[0] else {
        panic!("expected a single table block");
    };
    assert_eq!(column_widths_pct.len(), 4);
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0].cells.len(), 3);
    assert_eq!(rows[0].cells[0].row_span, 2);
    assert_eq!(rows[0].cells[1].col_span, 2);
    assert_eq!(rows[1].cells.len(), 2);
    assert_eq!(rows[1].cells[0].col_index, 1);
    assert_eq!(rows[1].cells[0].col_span, 2);
    assert_eq!(rows[2].cells.len(), 4);
}

#[test]
fn multilingual_rtf_code_pages_and_unicode_variable_replacement_round_trip() {
    let cases: [(&[u8], &str, &str); 4] = [
        (br"{\rtf1\ansi\ansicpg1252 caf\'e9 cr\'e8me fa\'e7ade}", "café crème façade", "Pièce réparée"),
        (br"{\rtf1\ansi\ansicpg1252 \'bfEspa\'f1a?}", "¿España?", "Mañana"),
        (br"{\rtf1\ansi\ansicpg1252\uc1 a\u231?\u227?o e op\u231?\u245?es}", "ação e opções", "São João"),
        (br"{\rtf1\ansi\ansicpg1251 \'c2\'ee\'e7\'e4\'f3\'f8\'ed\'fb\'e9 \'f4\'e8\'eb\'fc\'f2\'f0}", "Воздушный фильтр", "50 кВт"),
    ];
    for (raw, original, replacement) in cases {
        let parsed = parse(raw);
        assert!(parsed.meta.editable, "{:?}", parsed.meta.parse_warnings);
        assert_eq!(parsed.plain_text(), original);
        let rendered = replacer::render(raw, &parsed, "hash", &[global(1, original)],
            &values(&[(1, replacement)]), true);
        let (output, result) = rendered.into_copy(false).unwrap();
        assert_eq!(result.replaced_count, 1);
        assert_eq!(parse(&output).plain_text(), replacement);
    }
}
