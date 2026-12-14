use super::{parse, replacer, trim_clipboard_padding, PARSER_VERSION};
use crate::models::*;

fn global(id: i64, source: &str) -> VariableBindingDto {
    VariableBindingDto {
        id, fragment_id: 1, variable_id: id, variable_key: id.to_string(),
        variable_label: format!("Variable {id}"), mode: BindingMode::GlobalText,
        source_text: source.into(), scope: BindingScope::All, locator: None,
        stale: false, stale_reason: None,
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
    let mut truncated = b"{\\rtf1{\\pict\\bin3 X}\0".to_vec();
    trim_clipboard_padding(&mut truncated);
    assert!(truncated.ends_with(&[b'}', 0]));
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
fn malformed_rtf_cannot_be_rendered_and_unresolved_copy_requires_override() {
    for raw in [
        b"" as &[u8], br"{\rtf1 missing", br"{\rtf1 excess}}",
        br"{\rtf1{\pict\bin18446744073709551616 q}}", br"{\rtf1\uc-1 X}",
        br"{\rtf1\u-10179?}", br"{\rtf1\'zz}",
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
