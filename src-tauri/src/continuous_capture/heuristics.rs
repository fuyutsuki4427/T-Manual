use crate::models::{CaptureContentKind, RtfMeta};

use CaptureContentKind::*;

pub(super) fn suggest_title(plain_text: &str, content_kind: CaptureContentKind) -> String {
    if let Some(line) = plain_text.lines().find(|line| !line.trim().is_empty()) {
        return line
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .take(48)
            .collect::<String>()
            .trim_end()
            .to_owned();
    }
    match content_kind {
        RtfTable => "[表格片段]",
        PureImage => "[纯图片]",
        RtfMixed | RtfImageOnly => "[图文片段]",
        RtfText => "[未命名片段]",
    }
    .into()
}

const CHINESE_NUMERALS: &str = "一二三四五六七八九十";

pub(super) fn infer_heading_depth(title: &str) -> Option<i64> {
    let title = title.trim_start();
    if let Some(rest) = title.strip_prefix('第') {
        let suffix = rest.trim_start_matches(|ch: char| {
            ch.is_ascii_digit() || ch == '百' || CHINESE_NUMERALS.contains(ch)
        });
        if suffix.len() < rest.len() {
            match suffix.chars().next() {
                Some('章') => return Some(0),
                Some('节') => return Some(1),
                _ => {}
            }
        }
    }

    let suffix = title.trim_start_matches(|ch| CHINESE_NUMERALS.contains(ch));
    if suffix.len() < title.len() && suffix.starts_with('、') {
        return Some(0);
    }

    for (open, close) in [('(', ')'), ('（', '）')] {
        if let Some((number, _)) = title.strip_prefix(open).and_then(|rest| rest.split_once(close)) {
            if !number.is_empty() {
                if number.chars().all(|ch| CHINESE_NUMERALS.contains(ch)) {
                    return Some(1);
                }
                if number.chars().all(|ch| ch.is_ascii_digit()) {
                    return Some(2);
                }
            }
        }
    }

    let digits = |ch: char| ch.is_ascii_digit();
    let mut suffix = title.trim_start_matches(digits);
    if suffix.len() == title.len() {
        return None;
    }
    let mut depth = 0;
    while let Some(rest) = suffix.strip_prefix('.') {
        let next = rest.trim_start_matches(digits);
        if next.len() == rest.len() {
            return Some(depth);
        }
        depth += 1;
        suffix = next;
    }
    (depth > 0 || suffix.starts_with('、')).then_some(depth)
}

pub(super) fn recompute_sequence_depths(titles: impl IntoIterator<Item = impl AsRef<str>>) -> Vec<i64> {
    let levels: Vec<_> = titles.into_iter().map(|title| infer_heading_depth(title.as_ref())).collect();
    let minimum = levels.iter().flatten().copied().min().unwrap_or(0);
    let mut previous = 0;
    levels.into_iter().map(|level| {
        if let Some(level) = level {
            previous = (level - minimum).clamp(0, 4);
        }
        previous
    }).collect()
}

pub(super) fn classify_rtf_content(plain_text: &str, meta: &RtfMeta) -> CaptureContentKind {
    let visual = meta.has_pictures || meta.has_shape_text || meta.has_group_shapes;
    match (meta.has_tables, visual) {
        (false, true) if plain_text.trim().is_empty() => RtfImageOnly,
        (true, true) | (false, true) => RtfMixed,
        (true, false) => RtfTable,
        (false, false) => RtfText,
    }
}
