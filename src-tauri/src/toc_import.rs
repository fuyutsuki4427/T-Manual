use std::collections::HashMap;

use crate::models::{TocParseOptions, TocParseResult, TocParsedItemDto, TocSkippedLineDto};

const MAX_DEPTH: i64 = 5;
const CHINESE_NUMERALS: &str = "零一二三四五六七八九十百千";
const ROMAN_ONES: [&str; 10] = ["", "I", "II", "III", "IV", "V", "VI", "VII", "VIII", "IX"];

#[derive(Clone, Copy, PartialEq, Eq)]
enum NumberingKind {
    Chapter,
    CnDun,
    DecimalRoot,
    Appendix,
    Ranked(u8),
}

impl NumberingKind {
    fn rank(self, appendix_rank: u8) -> u8 {
        match self {
            Self::Chapter => 20,
            Self::CnDun => 30,
            Self::DecimalRoot => 40,
            Self::Appendix => appendix_rank,
            Self::Ranked(rank) => rank,
        }
    }
}

struct Numbering {
    end: usize,
    kind: NumberingKind,
}

struct PageTail<'a> {
    title: &'a str,
    page: Option<&'a str>,
    needs_signal: bool,
}

struct Candidate {
    text: String,
    prefix_start: usize,
    title_end: usize,
    indent: usize,
    page: Option<String>,
    has_signal: bool,
    needs_signal: bool,
}

impl Candidate {
    fn body(&self) -> &str {
        &self.text[self.prefix_start..]
    }
}

enum Line {
    Candidate(Candidate),
    Skipped(&'static str, Option<String>),
    Blank,
}

pub fn parse_toc_outline(raw_text: &str, options: TocParseOptions) -> TocParseResult {
    let source = raw_text.replace("\r\n", "\n").replace('\r', "\n");
    let lines: Vec<_> = source.split_terminator('\n')
        .map(|raw| (raw, prepare_line(raw, options.clean_artifacts)))
        .collect();
    let mut count = 0usize;
    let mut signal_count = 0;
    let mut occurrences = HashMap::new();
    for (_, line) in &lines {
        if let Line::Candidate(candidate) = line {
            count += 1;
            signal_count += usize::from(candidate.has_signal);
            if !candidate.has_signal && leading_numbering(candidate.body(), options.clean_artifacts).is_none() {
                *occurrences.entry(candidate.text.as_str()).or_insert(0) += 1;
            }
        }
    }
    let has_document_signal = count > 0 && signal_count >= count.div_ceil(2);

    let mut result = TocParseResult { items: Vec::new(), skipped: Vec::new(), warnings: Vec::new() };
    let mut item_levels = Vec::new();
    for (index, &(raw, ref line)) in lines.iter().enumerate() {
        let line_number = index + 1;
        let candidate = match line {
            Line::Blank => continue,
            Line::Skipped(reason, page) => {
                if let (Some(previous), Some(page)) = (result.items.last_mut(), page) {
                    if previous.page_number.is_none() {
                        previous.page_number = Some(page.clone());
                    }
                }
                result.skipped.push(skipped(line_number, raw, reason));
                continue;
            }
            Line::Candidate(candidate) => candidate,
        };
        if has_document_signal && occurrences.get(candidate.text.as_str()).copied().unwrap_or(0) >= 2 {
            result.skipped.push(skipped(line_number, raw, "重复页眉/页脚"));
            continue;
        }
        let use_tail = !candidate.needs_signal || has_document_signal;
        let (text, page_number) = if use_tail {
            (&candidate.body()[..candidate.title_end], candidate.page.clone())
        } else {
            (candidate.body(), None)
        };
        let prefix = leading_numbering(text, options.clean_artifacts);
        let (clean_title, without_numbering, numbering) = format_title(text, prefix.as_ref());
        result.items.push(TocParsedItemDto {
            line_number,
            raw_line: raw.to_owned(),
            title: if options.strip_numbering { without_numbering.clone() } else { clean_title },
            title_without_numbering: without_numbering,
            numbering,
            page_number,
            depth: 0,
            inferred_by: "flat".into(),
        });
        item_levels.push((candidate.indent, prefix.map(|prefix| prefix.kind)));
    }
    if options.infer_hierarchy {
        infer_levels(&mut result.items, &item_levels);
    }
    result
}

fn skipped(line_number: usize, raw: &str, reason: &str) -> TocSkippedLineDto {
    TocSkippedLineDto { line_number, raw_line: raw.to_owned(), reason: reason.to_owned() }
}

fn prepare_line(raw: &str, clean: bool) -> Line {
    let normalized: String = raw.chars().filter_map(|ch| match ch {
        '\u{FEFF}' | '\u{200B}' | '\u{200C}' | '\u{200D}' | '\u{00AD}'
        | '\u{000C}' | '\u{000B}' | '\u{FFFC}' => None,
        '\u{00A0}' => Some(' '),
        _ => Some(ch),
    }).collect();
    let indent = normalized.chars().take_while(|ch| ch.is_whitespace())
        .map(column_width).sum::<usize>();
    let text = normalized.trim();
    if text.is_empty() {
        return if clean { Line::Skipped("空行", None) } else { Line::Blank };
    }
    let mut indent = indent;
    let mut page = None;
    let mut has_signal = false;
    let mut needs_signal = false;
    let mut prefix_start = 0;
    let mut title_end = text.len();
    if clean {
        let heading: String = text.chars()
            .filter(|ch| !ch.is_whitespace() && !matches!(ch, ':' | '：'))
            .collect();
        if matches!(heading.to_ascii_uppercase().as_str(),
            "目录" | "总目录" | "章节目录" | "内容目录" | "图目录" | "表目录"
            | "CONTENTS" | "TABLEOFCONTENTS" | "TOC")
        {
            return Line::Skipped("目录标题行", None);
        }
        if text.chars().all(|ch| ch.is_whitespace() || ".·•‧∙⋅…⋯。-—–_=*~～|".contains(ch)) {
            return Line::Skipped("分隔线/点线", None);
        }
        if let Some(token) = page_number(text, true) {
            return Line::Skipped("独立页码行", Some(token.to_owned()));
        }
        let body = strip_outline_prefix(text);
        prefix_start = text.len() - body.len();
        indent += text[..prefix_start].chars().map(column_width).sum::<usize>();
        if body.is_empty() {
            return Line::Skipped("分隔线/点线", None);
        }
        let tail = trailing_page(body);
        title_end = tail.as_ref().map_or(body.len(), |tail| tail.title.len());
        has_signal = tail.is_some() || body.contains('\t');
        if let Some(tail) = tail {
            page = tail.page.map(str::to_owned);
            needs_signal = tail.needs_signal;
        }
    }
    Line::Candidate(Candidate { text: text.to_owned(), prefix_start, title_end, indent, page, has_signal, needs_signal })
}

fn column_width(ch: char) -> usize {
    match ch {
        '\t' => 4,
        '\u{3000}' => 2,
        _ => 1,
    }
}

fn strip_outline_prefix(mut text: &str) -> &str {
    loop {
        let tree = text.trim_start_matches(['│', '├', '└', '─', '┃', '┣', '┗', '━']);
        if tree.len() < text.len() {
            text = tree.trim_start();
            continue;
        }
        if let Some(rest) = text.strip_prefix(['|', '+', '\x60', '\\']) {
            if rest.starts_with("--") || (text.starts_with('|') && rest.starts_with(char::is_whitespace)) {
                text = rest.trim_start_matches('-').trim_start();
                continue;
            }
        }
        if let Some(rest) = text.strip_prefix(['-', '*', '+', '•']) {
            if rest.starts_with(char::is_whitespace) {
                text = rest.trim_start();
            }
        }
        return text;
    }
}

fn digit_prefix(text: &str) -> &str {
    text.trim_start_matches(|ch: char| ch.is_ascii_digit())
}

fn is_arabic(text: &str, standalone: bool) -> bool {
    if text.is_empty() || !digit_prefix(text).is_empty() {
        return false;
    }
    standalone || text.parse::<u16>().is_ok_and(|value| (1..=9999).contains(&value))
}

fn is_roman_page(text: &str) -> bool {
    if text.is_empty() || text.len() > 7 {
        return false;
    }
    let roman = text.to_ascii_uppercase();
    let ones = roman.trim_start_matches('X');
    roman.len() - ones.len() <= 3 && ROMAN_ONES.contains(&ones)
}

fn is_roman_numbering(text: &str) -> bool {
    if text.is_empty() || text.len() > 15 {
        return false;
    }
    let roman = text.to_ascii_uppercase();
    let mut remaining = roman.as_str();
    for place in [
        &["MMM", "MM", "M"][..],
        &["DCCC", "DCC", "DC", "CCC", "CD", "CM", "CC", "D", "C"],
        &["LXXX", "LXX", "LX", "XXX", "XL", "XC", "XX", "L", "X"],
    ] {
        if let Some(rest) = place.iter().find_map(|&digits| remaining.strip_prefix(digits)) {
            remaining = rest;
        }
    }
    ROMAN_ONES.contains(&remaining)
}

fn english_prefix<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    text.get(..prefix.len()).filter(|head| head.eq_ignore_ascii_case(prefix))?;
    text.get(prefix.len()..)
}

// Return the page token itself, without the labels and wrappers printed by the source.
fn page_number(text: &str, standalone: bool) -> Option<&str> {
    let text = text.trim();
    let paired = [('(', ')'), ('[', ']'), ('（', '）'), ('-', '-'), ('—', '—'), ('–', '–')];
    let mut token = paired.iter().find_map(|&(open, close)| {
        text.strip_prefix(open)?.strip_suffix(close)
    }).unwrap_or(text).trim();
    if let Some(digits) = token.strip_prefix('第').and_then(|rest| rest.strip_suffix('页')) {
        let digits = digits.trim();
        return is_arabic(digits, standalone).then_some(digits);
    }
    if let Some(rest) = english_prefix(token, "P.").or_else(|| {
        english_prefix(token, "Page").filter(|rest| rest.starts_with(char::is_whitespace))
    }) {
        token = rest.trim();
    }
    if is_arabic(token, standalone) || is_roman_page(token) {
        return Some(token);
    }
    if let Some((head, tail)) = token.split_once('-') {
        let letter = head.len() == 1 && head.as_bytes()[0].is_ascii_alphabetic();
        if (letter || is_arabic(head, standalone)) && is_arabic(tail, standalone) {
            return Some(token);
        }
    }
    if standalone && token.split_once('/').is_some_and(|(page, total)| {
        is_arabic(page, true) && is_arabic(total, true)
    }) {
        return Some(token);
    }
    None
}

fn is_leader(ch: char) -> bool {
    "\t.·•‧∙⋅…⋯。—–-_~～".contains(ch)
}

fn explicit_leader(text: &str) -> Option<PageTail<'_>> {
    let mut title_end = None;
    let mut previous_end = 0;
    let mut chars = text.char_indices().peekable();
    let mut leader_only = None;
    while let Some((start, first)) = chars.next() {
        if !is_leader(first) {
            continue;
        }
        let mut previous = first;
        let mut valid = !".-_。".contains(first);
        while let Some(&(_, ch)) = chars.peek() {
            if !is_leader(ch) {
                break;
            }
            valid |= !".-_。".contains(ch) || ch == previous;
            previous = ch;
            chars.next();
        }
        if !valid {
            continue;
        }
        let end = chars.peek().map_or(text.len(), |&(index, _)| index);
        if end == start + first.len_utf8()
            && "~～—–".contains(first)
            && text[..start].ends_with(|ch: char| ch.is_ascii_digit())
            && text[end..].starts_with(|ch: char| ch.is_ascii_digit())
        {
            continue;
        }
        if title_end.is_none() || !text[previous_end..start].trim().is_empty() {
            title_end = Some(start);
        }
        previous_end = end;
        let title = text[..title_end.unwrap_or(start)].trim_end();
        if title.is_empty() {
            continue;
        }
        let remainder = text[end..].trim();
        if let Some(page) = page_number(remainder, false) {
            return Some(PageTail { title, page: Some(page), needs_signal: false });
        }
        if remainder.is_empty() {
            leader_only = Some(PageTail { title, page: None, needs_signal: false });
        }
    }
    leader_only
}

fn trailing_page(text: &str) -> Option<PageTail<'_>> {
    let explicit = explicit_leader(text);
    if explicit.as_ref().is_some_and(|tail| tail.page.is_some()) {
        return explicit;
    }

    // A page token has at most a few non-space characters, even when PDF spacing expands it.
    let mut non_space = 0;
    let mut spaced = None;
    for (start, ch) in text.char_indices().rev() {
        if ch.is_whitespace() { continue; }
        non_space += 1;
        if non_space > 24 || start == 0 { break; }
        let before = &text[..start];
        let title = before.trim_end();
        if title.is_empty() {
            continue;
        }
        let suffix = &text[start..];
        let wrapped = matches!(ch, '[' | '(' | '（' | '-' | '—' | '–');
        let gap = &before[title.len()..];
        if gap.is_empty() && !wrapped {
            continue;
        }
        let Some(page) = page_number(suffix, false) else { continue };
        let labeled = page.len() != suffix.len();
        let strong = gap.chars().count() >= 2 || labeled;
        if strong {
            let title = explicit_leader(title).map_or(title, |tail| tail.title);
            spaced = Some(PageTail { title, page: Some(page), needs_signal: false });
        } else if is_arabic(page, false)
            && page.parse::<u16>().is_ok_and(|value| value <= 1999)
            && !guarded_title(title)
        {
            spaced = Some(PageTail { title, page: Some(page), needs_signal: true });
        }
    }
    spaced.or(explicit)
}

fn guarded_title(text: &str) -> bool {
    let previous = text.split_whitespace().next_back().unwrap_or_default();
    matches!(previous.to_ascii_uppercase().as_str(),
        "ISO" | "GB" | "GB/T" | "SAE" | "DIN" | "EN" | "IEC" | "ANSI"
        | "CE" | "EPA" | "TIER" | "STAGE" | "EURO" | "MODEL" | "TYPE" | "SERIES"
        | "国" | "第" | "每" | "约" | "共" | "含" | "图" | "表" | "附录")
        || is_arabic(text, true)
        || leading_numbering(text, true).is_some_and(|prefix| prefix.end == text.len())
}

fn leading_numbering(text: &str, markdown: bool) -> Option<Numbering> {
    if markdown {
        let body = text.trim_start_matches('#');
        let length = text.len() - body.len();
        if (1..=6).contains(&length) && body.starts_with(char::is_whitespace) {
            return Some(Numbering { end: length, kind: NumberingKind::Ranked(10 + length as u8 * 10) });
        }
    }
    if let Some(rest) = text.strip_prefix('第') {
        let tail = rest.trim_start_matches(|ch: char| CHINESE_NUMERALS.contains(ch) || ch.is_ascii_digit());
        if tail.len() < rest.len() {
            for (suffix, kind) in [
                ("篇", NumberingKind::Ranked(10)), ("部分", NumberingKind::Ranked(10)),
                ("章", NumberingKind::Chapter), ("节", NumberingKind::Ranked(25)),
            ] {
                if let Some(after) = tail.strip_prefix(suffix) {
                    return Some(Numbering { end: text.len() - after.len(), kind });
                }
            }
        }
    }
    if let Some(rest) = text.strip_prefix("附录") {
        let value = rest.trim_start();
        let tail = value.trim_start_matches(|ch: char| CHINESE_NUMERALS.contains(ch) || ch.is_ascii_digit());
        let end = if tail.len() < value.len() {
            Some(text.len() - tail.len())
        } else {
            value.as_bytes().first().filter(|ch| ch.is_ascii_alphabetic())
                .filter(|_| !value[1..].starts_with(|ch: char| ch.is_ascii_alphanumeric()))
                .map(|_| text.len() - value.len() + 1)
        };
        if let Some(end) = end {
            return Some(Numbering { end, kind: NumberingKind::Appendix });
        }
    }
    for (label, kind) in [
        ("Part", NumberingKind::Ranked(10)),
        ("Chapter", NumberingKind::Chapter),
        ("Ch.", NumberingKind::Chapter),
        ("Section", NumberingKind::Ranked(25)),
        ("Sec.", NumberingKind::Ranked(25)),
        ("Appendix", NumberingKind::Appendix),
    ] {
        let Some(rest) = english_prefix(text, label).filter(|rest| rest.starts_with(char::is_whitespace)) else {
            continue;
        };
        let value = rest.trim_start();
        let tail = value.trim_start_matches(|ch: char| ch.is_ascii_alphanumeric());
        let token = &value[..value.len() - tail.len()];
        let allow_letter = matches!(kind, NumberingKind::Ranked(10) | NumberingKind::Appendix);
        if is_arabic(token, true) || is_roman_numbering(token)
            || (allow_letter && token.len() == 1 && token.as_bytes()[0].is_ascii_alphabetic())
        {
            return Some(Numbering { end: text.len() - tail.len(), kind });
        }
    }

    let chinese_tail = text.trim_start_matches(|ch| CHINESE_NUMERALS.contains(ch));
    if chinese_tail.len() < text.len() && chinese_tail.starts_with(['、', '．']) {
        return Some(Numbering { end: text.len() - chinese_tail.len() + '、'.len_utf8(), kind: NumberingKind::CnDun });
    }
    if let Some(rest) = text.strip_prefix(['(', '（']) {
        let tail = rest.trim_start_matches(|ch: char| CHINESE_NUMERALS.contains(ch) || ch.is_ascii_digit());
        if let Some(close) = tail.chars().next().filter(|&ch| matches!(ch, ')' | '）')) {
            let token = &rest[..rest.len() - tail.len()];
            if !token.is_empty() && token.chars().all(|ch| CHINESE_NUMERALS.contains(ch)) {
                return Some(Numbering { end: text.len() - tail.len() + close.len_utf8(), kind: NumberingKind::Ranked(35) });
            }
            if is_arabic(token, true) {
                return Some(Numbering { end: text.len() - tail.len() + close.len_utf8(), kind: NumberingKind::Ranked(85) });
            }
        }
    }
    let digit_tail = digit_prefix(text);
    if digit_tail.len() < text.len() {
        if let Some(close) = digit_tail.chars().next().filter(|&ch| matches!(ch, ')' | '）')) {
            return Some(Numbering { end: text.len() - digit_tail.len() + close.len_utf8(), kind: NumberingKind::Ranked(85) });
        }
        if digit_tail.starts_with('、') {
            return Some(Numbering { end: text.len() - digit_tail.len() + '、'.len_utf8(), kind: NumberingKind::DecimalRoot });
        }
        return dotted_numbering(text, digit_tail, NumberingKind::DecimalRoot);
    }
    let letter_tail = text.trim_start_matches(|ch: char| ch.is_ascii_alphabetic());
    let letters = &text[..text.len() - letter_tail.len()];
    // Keep the appendix-style single letters C., D., L. and M. in the alphabetic family.
    if is_roman_page(letters) || (letters.len() > 1 && is_roman_numbering(letters)) {
        if let Some(dot) = letter_tail.chars().next().filter(|&ch| matches!(ch, '.' | '．' | '、')) {
            if !letter_tail[dot.len_utf8()..].starts_with(|ch: char| ch.is_ascii_digit()) {
                return Some(Numbering { end: letters.len() + dot.len_utf8(), kind: NumberingKind::Ranked(30) });
            }
        }
    }
    if letters.len() == 1 && letter_tail.starts_with(['.', '．']) {
        return dotted_numbering(text, letter_tail, NumberingKind::Ranked(40));
    }
    if let Some(ch) = text.chars().next().filter(|ch| ('①'..='⑳').contains(ch)) {
        return Some(Numbering { end: ch.len_utf8(), kind: NumberingKind::Ranked(90) });
    }
    None
}

fn dotted_numbering(text: &str, mut tail: &str, root: NumberingKind) -> Option<Numbering> {
    let mut components = 1;
    let mut trailing_dot = false;
    while let Some(after_dot) = tail.strip_prefix(['.', '．']) {
        let after_digits = digit_prefix(after_dot);
        tail = after_digits;
        if after_digits.len() == after_dot.len() {
            trailing_dot = true;
            break;
        }
        components += 1;
    }
    if components > 1 && !trailing_dot && tail.starts_with(|ch: char| ch.is_ascii_alphanumeric()) {
        return None;
    }
    if components == 1 && !trailing_dot
        && (!tail.starts_with(char::is_whitespace) || starts_with_unit(tail.trim_start()))
    {
        return None;
    }
    let kind = if components == 1 { root } else { NumberingKind::Ranked(30 + components.min(5) * 10) };
    Some(Numbering { end: text.len() - tail.len(), kind })
}

fn starts_with_unit(text: &str) -> bool {
    if ["小时", "分钟", "天", "年", "℃", "%"].into_iter().any(|unit| text.starts_with(unit)) {
        return true;
    }
    let remainder = text.trim_start_matches(|ch: char| ch.is_ascii_alphabetic());
    matches!(&text[..text.len() - remainder.len()], "mm" | "cm" | "kg" | "km" | "MPa" | "kW" | "V" | "A")
}

fn normalize_spacing(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn format_title(text: &str, prefix: Option<&Numbering>) -> (String, String, Option<String>) {
    let Some(prefix) = prefix else {
        let clean = normalize_spacing(text);
        return (clean.clone(), clean, None);
    };
    let numbering = normalize_spacing(&text[..prefix.end]);
    let body = normalize_spacing(&text[prefix.end..]);
    if body.is_empty() {
        return (numbering.clone(), numbering.clone(), Some(numbering));
    }
    let separator = if numbering.ends_with(['、', '）', ')']) && body.starts_with(is_cjk) { "" } else { " " };
    (format!("{numbering}{separator}{body}"), body, Some(numbering))
}

fn is_cjk(ch: char) -> bool {
    matches!(ch, '\u{3000}'..='\u{30ff}' | '\u{3400}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '\u{20000}'..='\u{323af}')
}

fn infer_levels(items: &mut [TocParsedItemDto], levels: &[(usize, Option<NumberingKind>)]) {
    let appendix_rank = [NumberingKind::Chapter, NumberingKind::CnDun, NumberingKind::DecimalRoot]
        .into_iter().find(|kind| levels.iter().any(|&(_, level)| level == Some(*kind)))
        .map_or(20, |kind| kind.rank(20));
    let mut ranks: Vec<_> = levels.iter().filter_map(|&(_, kind)| kind.map(|kind| kind.rank(appendix_rank))).collect();
    ranks.sort_unstable();
    ranks.dedup();
    let mut columns: Vec<_> = levels.iter().map(|&(indent, _)| indent).collect();
    columns.sort_unstable();
    columns.dedup();

    let mut indent_history: Vec<(usize, i64)> = Vec::new();
    for (item, &(indent, kind)) in items.iter_mut().zip(levels) {
        let previous = indent_history.last().copied();
        while indent_history.last().is_some_and(|&(column, _)| column > indent) {
            indent_history.pop();
        }
        if let Some(kind) = kind {
            item.depth = (ranks.binary_search(&kind.rank(appendix_rank)).unwrap() as i64).min(MAX_DEPTH);
            item.inferred_by = "numbering".into();
        } else if ranks.is_empty() && columns.len() > 1 {
            item.depth = (columns.binary_search(&indent).unwrap() as i64).min(MAX_DEPTH);
            item.inferred_by = "indent".into();
        } else if indent > 0 && !ranks.is_empty() && columns.len() > 1 {
            item.depth = match previous {
                Some((column, depth)) if indent > column => (depth + 1).min(MAX_DEPTH),
                _ => indent_history.last().filter(|&&(column, _)| column == indent)
                    .map_or_else(|| (columns.binary_search(&indent).unwrap() as i64).min(MAX_DEPTH), |&(_, depth)| depth),
            };
            item.inferred_by = "indent".into();
        }
        if let Some((column, depth)) = indent_history.last_mut().filter(|(column, _)| *column == indent) {
            *column = indent;
            *depth = item.depth;
        } else {
            indent_history.push((indent, item.depth));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> TocParseResult {
        parse_toc_outline(text, TocParseOptions::default())
    }

    fn titles(result: &TocParseResult) -> Vec<&str> {
        result.items.iter().map(|item| item.title.as_str()).collect()
    }

    fn depths(result: &TocParseResult) -> Vec<i64> {
        result.items.iter().map(|item| item.depth).collect()
    }

    fn pages(result: &TocParseResult) -> Vec<Option<&str>> {
        result.items.iter().map(|item| item.page_number.as_deref()).collect()
    }

    #[test]
    fn parses_four_levels_of_manual_headings_with_clean_spacing() {
        let result = parse(concat!(
            "二、动力模块......12\n",
            "三、离合器模块……18\n",
            "十五、电气系统......120\n",
            "15.1\t 电气系统概述 ...... 121\n",
            "15.1.1　整车线束搭铁点……122\n",
            "15.1.2 电气系统-电器元件（按功能顺序）......123\n",
            "15.1.1.1   ***搭铁点 ...... 124\n",
            "15.2 原理图和接插件......125",
        ));
        assert_eq!(depths(&result), [0, 0, 0, 1, 2, 2, 3, 1]);
        assert_eq!(titles(&result), [
            "二、动力模块",
            "三、离合器模块",
            "十五、电气系统",
            "15.1 电气系统概述",
            "15.1.1 整车线束搭铁点",
            "15.1.2 电气系统-电器元件（按功能顺序）",
            "15.1.1.1 ***搭铁点",
            "15.2 原理图和接插件",
        ]);
        assert_eq!(pages(&result), [
            Some("12"), Some("18"), Some("120"), Some("121"),
            Some("122"), Some("123"), Some("124"), Some("125"),
        ]);
    }

    #[test]
    fn parses_lovol_manual_and_removes_repeated_running_headers() {
        let result = parse(concat!(
            "\u{FEFF}目 录：\r\n",
            "LOVOL\r\n",
            "M2000-TE4 系列轮式拖拉机使用说明书\r\n",
            "7.6.11 副变速档位操纵杆....................................43\r\n",
            "7.7 传动系统……44\r\n",
            "7.7.1 传动系统操作 …… 45\r\n",
            "八、动力输出 PTO......46\r\n",
            "8.1 PTO 的操作\t47\r\n",
            "8.1.1 PTO 操纵杆····48\r\n",
            "LOVOL\r\n",
            "M2000-TE4 系列轮式拖拉机使用说明书\r\n",
            "十一、轮胎、车轮和配重……54\r\n",
            "11.1 轮胎……55\r\n",
            "12.2 燃料、润滑油、冷却剂____56\r\n",
            "十三、定期服务——\t57\r\n",
            "13.2.1 每日或每 10 小时……58\r\n",
            "13.3 每 50 小时。。59\r\n",
        ));
        assert_eq!(titles(&result), [
            "7.6.11 副变速档位操纵杆", "7.7 传动系统", "7.7.1 传动系统操作",
            "八、动力输出 PTO", "8.1 PTO 的操作", "8.1.1 PTO 操纵杆",
            "十一、轮胎、车轮和配重", "11.1 轮胎", "12.2 燃料、润滑油、冷却剂",
            "十三、定期服务", "13.2.1 每日或每 10 小时", "13.3 每 50 小时",
        ]);
        assert_eq!(depths(&result), [2, 1, 2, 0, 1, 2, 0, 1, 1, 0, 2, 1]);
        assert_eq!(pages(&result), [
            Some("43"), Some("44"), Some("45"), Some("46"), Some("47"), Some("48"),
            Some("54"), Some("55"), Some("56"), Some("57"), Some("58"), Some("59"),
        ]);
        assert_eq!(result.items[0].line_number, 4);
        assert_eq!(result.items[0].raw_line, "7.6.11 副变速档位操纵杆....................................43");
        assert_eq!(result.items[3].title_without_numbering, "动力输出 PTO");
        assert_eq!(result.skipped.iter().map(|line| line.reason.as_str()).collect::<Vec<_>>(),
            ["目录标题行", "重复页眉/页脚", "重复页眉/页脚", "重复页眉/页脚", "重复页眉/页脚"]);
    }

    #[test]
    fn parses_wps_tabs_roman_front_matter_and_appendices() {
        let result = parse(concat!(
            "TABLE OF CONTENTS\r前言\tI\r安全须知\tii\r",
            "第一章 操作\t49\r第一节 使用\t50\r",
            "附录 A 电气图\tA-1\rA.1 线束\tA-2",
        ));
        assert_eq!(titles(&result), ["前言", "安全须知", "第一章 操作", "第一节 使用", "附录 A 电气图", "A.1 线束"]);
        assert_eq!(depths(&result), [0, 0, 0, 1, 0, 2]);
        assert_eq!(pages(&result), [Some("I"), Some("ii"), Some("49"), Some("50"), Some("A-1"), Some("A-2")]);
        assert_eq!(result.items[4].numbering.as_deref(), Some("附录 A"));
        for (chapter, appendix) in [("十三、服务", "附录一"), ("1. 操作", "Appendix A")] {
            let result = parse(&format!("{chapter}\n1.1 操作\n{appendix}"));
            assert_eq!(depths(&result), [0, 1, 0]);
        }
    }

    #[test]
    fn parses_pdf_single_space_pages_and_attaches_wrapped_page_lines() {
        let result = parse(concat!(
            "CONTENTS\n\n----\n1. 概述 7\n1.1 目录管理 12\n",
            "1.2 总览 15\n[16]\n1.3 设备\n第 17 页\n",
            "1.4 维护 19\n1.5 服务\n— 20 —\n",
        ));
        assert_eq!(titles(&result), ["1. 概述", "1.1 目录管理", "1.2 总览", "1.3 设备", "1.4 维护", "1.5 服务"]);
        assert_eq!(pages(&result), [Some("7"), Some("12"), Some("15"), Some("17"), Some("19"), Some("20")]);
        assert_eq!(result.skipped.iter().map(|line| line.reason.as_str()).collect::<Vec<_>>(),
            ["目录标题行", "空行", "分隔线/点线", "独立页码行", "独立页码行", "独立页码行"]);

        for (line, page) in [
            ("12", "12"), ("- 12 -", "12"), ("(12)", "12"), ("P.12", "12"),
            ("p. 12", "12"), ("Page 12", "12"), ("12/80", "12/80"),
            ("XXXIX", "XXXIX"), ("xxxix", "xxxix"), ("3-12", "3-12"), ("A-3", "A-3"),
        ] {
            let result = parse(&format!("总览\n{line}"));
            assert_eq!(pages(&result), [Some(page)], "{line}");
            assert_eq!(result.skipped[0].raw_line, line);
        }
    }

    #[test]
    fn compresses_official_decimal_chapter_and_section_ranks() {
        for (text, expected) in [
            ("一、 安全\n（一） 操作\n1. 准备\n(1) 说明\n① 检查", &[0, 1, 2, 3, 4][..]),
            ("第一章操作\n第一节安全\n1.1 目录管理", &[0, 1, 2]),
            ("1. Overview\n1.1 Operation\n1．1．1． Startup", &[0, 1, 2]),
            ("PART A Basics\nCh. I Operation\nSec. 1 Safety\nI. Notices\nB. Overview\nB.1 Details\nB.1.1 More", &[0, 1, 2, 3, 4, 5, 5]),
            ("第十部分 概述\nChapter 2 操作\n二、 目录\n2 概述\n2.1 配置", &[0, 1, 2, 3, 4]),
        ] {
            let result = parse(text);
            assert_eq!(depths(&result), expected, "{text}");
            assert!(result.items.iter().all(|item| item.inferred_by == "numbering"), "{text}");
        }
        let result = parse("一、 安全\n（一） 操作\n(1) 说明\n第一章操作");
        assert_eq!(titles(&result), ["一、安全", "（一）操作", "(1)说明", "第一章 操作"]);
    }

    #[test]
    fn preserves_model_emission_standard_and_unit_numbers() {
        let titles_to_keep = [
            "TE504", "8F+8R", "M2000-TE4", "每 50 小时", "每日或每 10 小时",
            "ISO 9001", "Stage V", "国 IV", "Tier 4", "Type II", "GB/T 1000",
            "图 3", "表 4", "1 小时", "1 mm", "1.1", "附录 A",
        ];
        let plain = parse(&titles_to_keep.join("\n"));
        assert_eq!(titles(&plain), titles_to_keep);
        assert_eq!(pages(&plain), vec![None; titles_to_keep.len()]);
        assert!(plain.items[13..15].iter().all(|item| item.numbering.is_none()));
        let mut with_pages = titles_to_keep.join("\n");
        with_pages.push('\n');
        for (index, title) in titles_to_keep.iter().enumerate() {
            with_pages.push_str(&format!("{title}……{}\n", index + 1));
        }
        let result = parse(&with_pages);
        assert_eq!(titles(&result), [titles_to_keep, titles_to_keep].concat());
        assert_eq!(result.items[5].page_number, None);
        assert_eq!(result.items[6].page_number, None);
        assert_eq!(result.items[8].page_number, None);
        assert_eq!(result.items[titles_to_keep.len() + 8].page_number.as_deref(), Some("9"));

        let single = parse("Front\tIII\nEnd\tIV\nSection end 12\nISO 9001\nStage V\nTier 4");
        assert_eq!(titles(&single), ["Front", "End", "Section end", "ISO 9001", "Stage V", "Tier 4"]);
        assert_eq!(pages(&single), [Some("III"), Some("IV"), Some("12"), None, None, None]);
    }

    #[test]
    fn supports_markdown_bullets_ascii_and_unicode_trees() {
        let result = parse("# Manual\n## Safety\n### Use\n## Service");
        assert_eq!(depths(&result), [0, 1, 2, 1]);
        assert_eq!(result.items[2].title_without_numbering, "Use");
        assert_eq!(result.items[2].numbering.as_deref(), Some("###"));

        let result = parse("- Manual\n  * Safety\n    + Use\n  • Service");
        assert_eq!(titles(&result), ["Manual", "Safety", "Use", "Service"]);
        assert_eq!(depths(&result), [0, 1, 2, 1]);
        assert!(result.items.iter().all(|item| item.inferred_by == "indent"));

        let result = parse("Manual\n├── Safety\n│   ├── Use\n|   |-- Checks\n+-- Service\n\\-- Notes");
        assert_eq!(titles(&result), ["Manual", "Safety", "Use", "Checks", "Service", "Notes"]);
        assert_eq!(depths(&result), [0, 1, 2, 2, 1, 1]);
    }

    #[test]
    fn honors_options_and_keeps_nonempty_numbering_only_titles() {
        let text = "目录\n1.  概述\t1\n  重点\u{200B}\n  说明\n1.1 明细……2\n  安全须知\n前言\n第一章";
        let normal = parse(text);
        assert_eq!(titles(&normal), ["1. 概述", "重点", "说明", "1.1 明细", "安全须知", "前言", "第一章"]);
        let stripped = parse_toc_outline(text, TocParseOptions { strip_numbering: true, ..Default::default() });
        assert_eq!(titles(&stripped), ["概述", "重点", "说明", "明细", "安全须知", "前言", "第一章"]);
        assert_eq!(depths(&stripped), [1, 2, 2, 2, 3, 0, 0]);
        assert_eq!(stripped.items[6].title_without_numbering, "第一章");
        let raw = parse_toc_outline(text, TocParseOptions { clean_artifacts: false, infer_hierarchy: false, ..Default::default() });
        assert_eq!(titles(&raw), ["目录", "1. 概述 1", "重点", "说明", "1.1 明细……2", "安全须知", "前言", "第一章"]);
        assert!(raw.skipped.is_empty());
        assert!(raw.items.iter().all(|item| item.depth == 0 && item.inferred_by == "flat" && item.page_number.is_none()));

        let defaults: TocParseOptions = serde_json::from_str("{}").unwrap();
        assert!(!defaults.strip_numbering && defaults.clean_artifacts && defaults.infer_hierarchy);
    }

    #[test]
    fn handles_page_labels_wrappers_and_ambiguous_suffixes() {
        let result = parse(concat!(
            "Setup\t49\nOptions -- Page 50\nExamples  (iv)\nMore - IV -\nChecks。。。第 51 页\n",
            "Parts  3-12\nDrawings A-3\nThreshold 2000\n1. 100\nStage V\nOperation~~~\n",
        ));
        assert_eq!(titles(&result), [
            "Setup", "Options", "Examples", "More", "Checks", "Parts", "Drawings A-3",
            "Threshold 2000", "1. 100", "Stage V", "Operation",
        ]);
        assert_eq!(pages(&result), [
            Some("49"), Some("50"), Some("iv"), Some("IV"), Some("51"), Some("3-12"),
            None, None, None, None, None,
        ]);
        let result = parse("Procedure 12\nSafety\nPreparation\nSafety");
        assert_eq!(titles(&result), ["Procedure 12", "Safety", "Preparation", "Safety"]);
        assert!(result.skipped.is_empty());

        let ranges = parse("1.1 工作电压 12~24\n1.2 档位范围 1—4\n1.3 换挡说明 — 18");
        assert_eq!(titles(&ranges), ["1.1 工作电压 12~24", "1.2 档位范围 1—4", "1.3 换挡说明"]);
        assert_eq!(pages(&ranges), [None, None, Some("18")]);
    }
}
