use super::{parse, replacer, trim_clipboard_padding, PARSER_VERSION};
use crate::models::*;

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
