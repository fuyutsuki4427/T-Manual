use crate::models::{LayoutBlockDto, RtfMeta, RtfSegmentDto, SegmentKind, TableCellDto, TableRowDto};
use encoding_rs::{Encoding, BIG5, EUC_KR, GB18030, GBK, IBM866, MACINTOSH, SHIFT_JIS, UTF_8};
use std::collections::{hash_map::DefaultHasher, BTreeMap};
use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::sync::Arc;

#[derive(Debug)]
pub struct RtfAtom {
    pub ch: char,
    pub byte_start: usize,
    pub byte_end: usize,
    pub group_depth: usize,
    pub style_sig: u64,
    pub protected: bool,
    pub barrier_before: bool,
    // Contiguous characters (including adjacent DBCS escapes) use the two
    // offsets above. Allocate only for spans separated by formatting or CR/LF.
    split_spans: Vec<Range<usize>>,
}

impl RtfAtom {
    fn new(ch: char, span: Range<usize>, group_depth: usize, style_sig: u64) -> Self {
        Self {
            ch, byte_start: span.start, byte_end: span.end, group_depth, style_sig,
            protected: false,
            barrier_before: false,
            split_spans: Vec::new(),
        }
    }

    fn add_span(&mut self, span: Range<usize>) {
        if self.byte_end == span.start {
            if let Some(last) = self.split_spans.last_mut() {
                last.end = span.end;
            }
        } else {
            if self.split_spans.is_empty() {
                self.split_spans.push(self.byte_start..self.byte_end);
            }
            self.split_spans.push(span.clone());
        }
        self.byte_end = span.end;
    }

    pub fn spans(&self) -> impl Iterator<Item = Range<usize>> + '_ {
        let contiguous = self.split_spans.is_empty().then_some(self.byte_start..self.byte_end);
        contiguous.into_iter().chain(self.split_spans.iter().cloned())
    }
}

#[derive(Debug)]
pub struct Segment {
    pub segment_id: i64,
    pub kind: SegmentKind,
    pub label: String,
    pub text: String,
    pub byte_start: usize,
    pub byte_end: usize,
    pub atoms: Vec<RtfAtom>,
}

impl Segment {
    pub fn dto(&self) -> RtfSegmentDto {
        RtfSegmentDto {
            segment_id: self.segment_id, kind: self.kind, label: self.label.clone(),
            text: self.text.clone(), byte_start: self.byte_start, byte_end: self.byte_end,
        }
    }
}

#[derive(Debug)]
pub struct ParsedRtf {
    pub meta: RtfMeta,
    pub segments: Vec<Segment>,
    pub layout_blocks: Vec<LayoutBlockDto>,
    pub undelimited_word_ends: Vec<usize>,
}

impl ParsedRtf {
    pub fn plain_text(&self) -> String {
        self.segments.iter().map(|segment| segment.text.as_str()).collect::<Vec<_>>().join("\n")
    }

    pub fn segment(&self, id: i64) -> Option<&Segment> {
        self.segments.get(usize::try_from(id).ok()?)
    }
}

#[derive(Clone)]
struct Group<'a> {
    excluded: bool,
    shape_metadata: bool,
    shape: Option<usize>,
    starred: bool,
    uc: usize,
    encoding: &'static Encoding,
    table_depth: usize,
    styles: Arc<BTreeMap<&'a [u8], i64>>,
    style_sig: u64,
}

impl Default for Group<'_> {
    fn default() -> Self {
        Self {
            excluded: false, shape_metadata: false, shape: None, starred: false,
            uc: 1, encoding: GBK, table_depth: 0, styles: Arc::default(), style_sig: 0,
        }
    }
}

impl Group<'_> {
    fn kind(&self) -> Option<(SegmentKind, usize)> {
        if self.excluded || self.shape_metadata {
            None
        } else if let Some(shape) = self.shape {
            Some((SegmentKind::ShapeText, shape))
        } else if self.table_depth > 0 {
            Some((SegmentKind::TableCell, self.table_depth))
        } else {
            Some((SegmentKind::Body, 0))
        }
    }
}

pub(super) enum Token<'a> {
    Open,
    Close,
    Word(&'a [u8], Option<i64>, bool),
    Symbol(u8),
    HexByte(u8),
    RawByte(u8),
    Ignored,
}

pub(super) fn token(bytes: &[u8], start: usize) -> Result<(Token<'_>, usize), &'static str> {
    let next = start + 1;
    let symbol = match bytes[start] {
        b'{' => return Ok((Token::Open, next)),
        b'}' => return Ok((Token::Close, next)),
        b'\r' | b'\n' => return Ok((Token::Ignored, next)),
        b'\\' => *bytes.get(next).ok_or("Incomplete control sequence")?,
        byte => return Ok((Token::RawByte(byte), next)),
    };
    if symbol == b'\'' {
        let digits = bytes.get(next + 1..next + 3).ok_or("Incomplete hexadecimal escape")?;
        let high = (digits[0] as char).to_digit(16).ok_or("Invalid hexadecimal escape")?;
        let low = (digits[1] as char).to_digit(16).ok_or("Invalid hexadecimal escape")?;
        return Ok((Token::HexByte((high * 16 + low) as u8), next + 3));
    }
    if !symbol.is_ascii_alphabetic() {
        let mut end = next + 1;
        if symbol == b'\r' && bytes.get(end) == Some(&b'\n') {
            end += 1;
        }
        return Ok((Token::Symbol(symbol), end));
    }
    let mut end = next + 1;
    while bytes.get(end).is_some_and(u8::is_ascii_alphabetic) {
        end += 1;
    }
    let word = &bytes[next..end];
    let number_start = end;
    if bytes.get(end) == Some(&b'-') && bytes.get(end + 1).is_some_and(u8::is_ascii_digit) {
        end += 1;
    }
    while bytes.get(end).is_some_and(u8::is_ascii_digit) {
        end += 1;
    }
    let number = (number_start != end)
        .then(|| {
            std::str::from_utf8(&bytes[number_start..end]).expect("ASCII control parameter")
                .parse::<i64>().map_err(|_| "Control word parameter is out of range")
        })
        .transpose()?;
    let space = bytes.get(end) == Some(&b' ');
    end += usize::from(space);
    if word == b"bin" {
        let length = number.and_then(|n| usize::try_from(n).ok()).ok_or("Invalid binary length")?;
        end = end.checked_add(length).filter(|end| *end <= bytes.len())
            .ok_or("Binary length exceeds the RTF payload")?;
    }
    Ok((Token::Word(word, number, space), end))
}

fn encoding(code_page: u32) -> Option<&'static Encoding> {
    match code_page {
        936 | 20936 | 51936 => Some(GBK),
        54936 => Some(GB18030),
        950 => Some(BIG5),
        932 => Some(SHIFT_JIS),
        949 | 51949 => Some(EUC_KR),
        866 => Some(IBM866),
        10000 => Some(MACINTOSH),
        65001 => Some(UTF_8),
        874 | 1250..=1258 => Encoding::for_label(format!("windows-{code_page}").as_bytes()),
        28591..=28598 | 28603 | 28605 => {
            Encoding::for_label(format!("iso-8859-{}", code_page - 28590).as_bytes())
        }
        _ => None,
    }
}

fn excluded_destination(word: &[u8]) -> bool {
    matches!(word, b"shprslt" | b"nonshppict" | b"pict" | b"object" | b"fonttbl" |
        b"colortbl" | b"stylesheet" | b"info" | b"listtable" | b"listoverridetable" |
        b"themedata" | b"datastore" | b"colorschememapping" | b"filetbl" | b"revtbl" |
        b"rsidtbl" | b"generator" | b"xmlnstbl" | b"latentstyles" | b"pntext" |
        b"listtext" | b"fldinst" | b"objdata" | b"header" | b"headerl" | b"headerr" |
        b"headerf" | b"footer" | b"footerl" | b"footerr" | b"footerf" | b"footnote" |
        b"annotation" | b"atnauthor" | b"atnid" | b"private" | b"docvar" |
        b"nesttableprops" | b"nonesttables" | b"falt" | b"fname" | b"datafield" |
        b"xe" | b"tc" | b"bkmkstart" | b"bkmkend" | b"background" | b"sp" | b"sn" | b"sv")
}

fn style_key(word: &[u8]) -> Option<&[u8]> {
    match word {
        b"b" | b"i" | b"f" | b"fs" | b"cf" | b"highlight" | b"cb" | b"chcbpat" |
        b"strike" | b"striked" | b"outl" | b"shad" | b"embo" | b"impr" | b"scaps" |
        b"caps" | b"v" | b"lang" | b"langfe" | b"expnd" | b"expndtw" | b"kerning" |
        b"rtlch" | b"ltrch" | b"loch" | b"hich" | b"dbch" | b"cs" | b"afs" |
        b"af" | b"ab" | b"ai" | b"up" | b"dn" => Some(word),
        b"ul" | b"ulnone" | b"uld" | b"uldash" | b"uldb" | b"ulwave" | b"ulw" => Some(b"ul"),
        b"super" | b"sub" | b"nosupersub" => Some(b"super"),
        _ => None,
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Merge {
    #[default]
    None,
    Start,
    Continue,
}

#[derive(Clone, Copy, Default)]
struct CellDef {
    right_x: i64,
    horizontal: Merge,
    vertical: Merge,
}

#[derive(Clone, Default)]
struct RowDef {
    left_x: i64,
    cells: Vec<CellDef>,
}

struct RawCell {
    segment_ids: Vec<i64>,
}

struct RawRow {
    def: RowDef,
    cells: Vec<RawCell>,
}

#[derive(Default)]
struct TableLayout {
    row_def: Option<RowDef>,
    committed_row_def: Option<RowDef>,
    previous_def: RowDef,
    pending_cell_def: CellDef,
    active_cell_segments: Vec<i64>,
    current_row_cells: Vec<RawCell>,
    current_table_rows: Vec<RawRow>,
}

impl TableLayout {
    fn row_definition(&mut self, word: &[u8], number: Option<i64>) {
        match (word, number) {
            (b"trowd", _) => {
                // Preserve any populated row definition so dummy WPS `\trowd\trleft0`
                // resets emitted before `\cell` cannot wipe out real `\cellx` geometry.
                if self.row_def.as_ref().is_some_and(|def| !def.cells.is_empty()) {
                    self.committed_row_def = self.row_def.take();
                }
                self.row_def = Some(RowDef::default());
                self.pending_cell_def = CellDef::default();
            }
            (b"trleft", Some(left_x)) => self.row_def.get_or_insert_with(RowDef::default).left_x = left_x,
            (b"cellx", Some(right_x)) => {
                let cell = std::mem::take(&mut self.pending_cell_def);
                self.row_def.get_or_insert_with(RowDef::default).cells.push(CellDef { right_x, ..cell });
            }
            (b"clmgf", _) => self.pending_cell_def.horizontal = Merge::Start,
            (b"clmrg", _) => self.pending_cell_def.horizontal = Merge::Continue,
            (b"clvmgf", _) => self.pending_cell_def.vertical = Merge::Start,
            (b"clvmrg", _) => self.pending_cell_def.vertical = Merge::Continue,
            _ => {}
        }
    }

    fn end_cell(&mut self) {
        self.current_row_cells.push(RawCell {
            segment_ids: std::mem::take(&mut self.active_cell_segments),
        });
    }

    fn end_row(&mut self) {
        if !self.active_cell_segments.is_empty() {
            self.end_cell();
        }
        // Resolve the definition here because Word/WPS can repeat it after the last cell,
        // while skipping empty `\trowd\trleft0` resets emitted inside cells.
        let latest = self.row_def.take().filter(|def| !def.cells.is_empty());
        let committed = self.committed_row_def.take().filter(|def| !def.cells.is_empty());
        if let Some(def) = latest.or(committed) {
            self.previous_def = def;
        }
        self.current_table_rows.push(RawRow {
            def: self.previous_def.clone(),
            cells: std::mem::take(&mut self.current_row_cells),
        });
        self.pending_cell_def = CellDef::default();
    }

    fn finish(&mut self) -> Option<LayoutBlockDto> {
        if !self.active_cell_segments.is_empty()
            || !self.current_row_cells.is_empty()
            || self.row_def.as_ref().is_some_and(|def| !def.cells.is_empty())
            || self.committed_row_def.as_ref().is_some_and(|def| !def.cells.is_empty())
        {
            self.end_row();
        }
        let rows = std::mem::take(&mut self.current_table_rows);
        *self = Self::default();
        if rows.is_empty() {
            return None;
        }
        Some(table_block(rows))
    }
}

const TABLE_SNAP_TWIPS: u64 = 60;

fn table_stops(rows: &[RawRow]) -> Vec<i64> {
    let mut stops: Vec<_> = rows.iter().flat_map(|row| {
        row.def.cells.iter().filter_map(|cell| {
            (cell.right_x > row.def.left_x).then_some(cell.right_x)
        })
    }).collect();
    if let Some(left_x) = rows.iter().filter(|row| !row.def.cells.is_empty())
        .map(|row| row.def.left_x).min()
    {
        stops.push(left_x);
    }
    stops.sort_unstable();
    let mut snapped = Vec::<i64>::new();
    for stop in stops {
        if snapped.last().is_none_or(|&left| left.abs_diff(stop) > TABLE_SNAP_TWIPS) {
            snapped.push(stop);
        }
    }
    snapped
}

fn snapped_stop(stops: &[i64], x: i64) -> usize {
    let after = stops.partition_point(|&stop| stop <= x);
    if after == 0 {
        after
    } else {
        let before = after - 1;
        let distance = stops[before].abs_diff(x);
        // Keep a stop with the cluster selected during the sorted scan.
        if distance > TABLE_SNAP_TWIPS && after < stops.len() && stops[after].abs_diff(x) < distance {
            after
        } else {
            before
        }
    }
}

fn row_cells(row: RawRow, stops: &[i64]) -> Vec<(TableCellDto, Merge)> {
    let cell_count = row.cells.len().max(row.def.cells.len());
    let boundaries = if stops.len() > 1 && row.def.cells.len() == cell_count {
        std::iter::once(row.def.left_x).chain(row.def.cells.iter().map(|cell| cell.right_x))
            .map(|x| snapped_stop(stops, x)).collect::<Vec<_>>()
    } else {
        Vec::new()
    };
    let use_grid = !boundaries.is_empty() && boundaries.windows(2).all(|pair| pair[0] < pair[1]);
    let mut cells: Vec<(TableCellDto, Merge)> = Vec::new();
    let mut raw_cells = row.cells.into_iter();
    let mut horizontal_merge = false;
    for index in 0..cell_count {
        let (start, end) = if use_grid {
            (boundaries[index], boundaries[index + 1])
        } else {
            (index, index + 1)
        };
        let def = row.def.cells.get(index).copied().unwrap_or_default();
        let segment_ids = raw_cells.next().map_or_else(Vec::new, |cell| cell.segment_ids);
        if def.horizontal == Merge::Continue && horizontal_merge {
            if let Some((anchor, _)) = cells.last_mut() {
                anchor.col_span = end - anchor.col_index;
                anchor.segment_ids.extend(segment_ids);
                continue;
            }
        }
        horizontal_merge = def.horizontal == Merge::Start;
        cells.push((TableCellDto {
            col_index: start,
            col_span: end - start,
            row_span: 1,
            segment_ids,
        }, def.vertical));
    }
    cells
}

fn table_block(raw_rows: Vec<RawRow>) -> LayoutBlockDto {
    let stops = table_stops(&raw_rows);
    let grid_columns = stops.len().saturating_sub(1);
    let mut rows = Vec::<TableRowDto>::with_capacity(raw_rows.len());
    let mut anchors = BTreeMap::<(usize, usize), (usize, usize)>::new();
    let mut columns = grid_columns.max(1);
    for raw_row in raw_rows {
        let mut cells = Vec::new();
        let mut next_anchors = BTreeMap::new();
        for (cell, vertical) in row_cells(raw_row, &stops) {
            let end = cell.col_index + cell.col_span;
            columns = columns.max(end);
            let range = (cell.col_index, end);
            if vertical == Merge::Continue {
                if let Some((row_index, cell_index)) = anchors.remove(&range) {
                    let anchor = &mut rows[row_index].cells[cell_index];
                    anchor.row_span += 1;
                    anchor.segment_ids.extend(cell.segment_ids);
                    next_anchors.insert(range, (row_index, cell_index));
                    continue;
                }
            }
            if vertical == Merge::Start {
                next_anchors.insert(range, (rows.len(), cells.len()));
            }
            cells.push(cell);
        }
        anchors = next_anchors;
        rows.push(TableRowDto { cells });
    }
    let column_widths_pct = if grid_columns > 0 {
        let total_width = stops[0].abs_diff(stops[grid_columns]) as f64;
        // Estimate the width of extra columns in rows with missing cell definitions.
        let average_width = total_width / grid_columns as f64;
        let scale = 100.0 / (average_width * columns as f64);
        let mut widths: Vec<_> = stops.windows(2).map(|pair| {
            (pair[0].abs_diff(pair[1]) as f64 * scale) as f32
        }).collect();
        widths.resize(columns, (average_width * scale) as f32);
        widths
    } else {
        vec![100.0 / columns as f32; columns]
    };
    LayoutBlockDto::Table { column_widths_pct, rows }
}

struct Parser<'a> {
    raw: &'a [u8],
    group: Group<'a>,
    parents: Vec<Group<'a>>,
    parsed: ParsedRtf,
    table_layout: TableLayout,
    active: Option<((SegmentKind, usize), usize)>,
    counts: [usize; 3],
    ansi: Vec<(u8, Range<usize>)>,
    parsed_unit: Option<(u16, RtfAtom)>,
    high_surrogate: Option<(u16, RtfAtom)>,
    fallback: usize,
    barrier_pending: bool,
}

impl<'a> Parser<'a> {
    fn new(raw: &'a [u8]) -> Self {
        Self {
            raw, group: Group::default(), parents: Vec::new(), active: None, counts: [0; 3],
            ansi: Vec::new(), parsed_unit: None, high_surrogate: None, fallback: 0,
            table_layout: TableLayout::default(),
            barrier_pending: false,
            parsed: ParsedRtf {
                meta: RtfMeta {
                    ansi_code_page: 936, has_tables: false, has_floating_tables: false,
                    has_group_shapes: false, has_shape_text: false, has_pictures: false,
                    parse_warnings: Vec::new(), editable: true,
                },
                segments: Vec::new(), layout_blocks: Vec::new(), undelimited_word_ends: Vec::new(),
            },
        }
    }

    fn warn(&mut self, message: &str) {
        if !self.parsed.meta.parse_warnings.iter().any(|warning| warning == message) {
            self.parsed.meta.parse_warnings.push(message.into());
        }
    }

    fn malformed(&mut self, message: &str) {
        self.parsed.meta.editable = false;
        self.warn(message);
    }

    fn segment_index(&mut self, key: (SegmentKind, usize), start: usize) -> usize {
        if let Some((_, index)) = self.active.filter(|(active, _)| *active == key) {
            return index;
        }
        let (counter, label) = match key.0 {
            SegmentKind::Body => (0, "正文"),
            SegmentKind::TableCell => (1, "表格单元格"),
            SegmentKind::ShapeText => (2, "组合图标注"),
        };
        self.counts[counter] += 1;
        let index = self.parsed.segments.len();
        self.parsed.segments.push(Segment {
            segment_id: index as i64, kind: key.0,
            label: format!("{label} #{}", self.counts[counter]),
            text: String::new(), byte_start: start, byte_end: start, atoms: Vec::new(),
        });
        self.active = Some((key, index));
        // Record IDs only at creation, including any segments started by nested cell boundaries.
        let segment_id = index as i64;
        match key.0 {
            SegmentKind::Body => {
                self.parsed.layout_blocks.extend(self.table_layout.finish());
                self.parsed.layout_blocks.push(LayoutBlockDto::Paragraph { segment_id });
            }
            SegmentKind::TableCell => self.table_layout.active_cell_segments.push(segment_id),
            SegmentKind::ShapeText => {}
        }
        index
    }

    fn emit(&mut self, mut atom: RtfAtom) {
        if let Some(key) = self.group.kind() {
            atom.barrier_before = std::mem::take(&mut self.barrier_pending);
            atom.protected = matches!(atom.ch, '\r' | '\n' | char::REPLACEMENT_CHARACTER)
                || self.group.styles.contains_key(b"v".as_slice());
            let index = self.segment_index(key, atom.byte_start);
            let segment = &mut self.parsed.segments[index];
            if segment.atoms.is_empty() {
                segment.byte_start = atom.byte_start;
            }
            segment.byte_end = atom.byte_end;
            segment.text.push(atom.ch);
            segment.atoms.push(atom);
        }
    }

    fn atom(&self, ch: char, span: Range<usize>) -> RtfAtom {
        RtfAtom::new(ch, span, self.parents.len(), self.group.style_sig)
    }

    fn finish_high_surrogate(&mut self) {
        if let Some((_, atom)) = self.high_surrogate.take() {
            self.malformed("Unpaired UTF-16 surrogate");
            self.emit(atom);
        }
    }

    fn finish_unit(&mut self) {
        let Some((unit, mut atom)) = self.parsed_unit.take() else { return };
        if (0xdc00..=0xdfff).contains(&unit) {
            if let Some((high, mut first)) = self.high_surrogate.take() {
                let scalar = 0x10000 + ((u32::from(high) - 0xd800) << 10) + u32::from(unit) - 0xdc00;
                first.ch = char::from_u32(scalar).expect("valid surrogate pair");
                for span in atom.spans() {
                    first.add_span(span);
                }
                self.emit(first);
            } else {
                self.malformed("Unpaired UTF-16 surrogate");
                self.emit(atom);
            }
        } else {
            self.finish_high_surrogate();
            if (0xd800..=0xdbff).contains(&unit) {
                self.high_surrogate = Some((unit, atom));
            } else {
                atom.ch = char::from_u32(u32::from(unit)).expect("non-surrogate UTF-16 unit");
                self.emit(atom);
            }
        }
    }

    fn flush_ansi(&mut self) {
        if self.ansi.is_empty() {
            return;
        }
        self.finish_high_surrogate();
        let ansi = std::mem::take(&mut self.ansi);
        let mut offset = 0;
        while offset < ansi.len() {
            let span = &ansi[offset].1;
            let byte = ansi[offset].0;
            if byte.is_ascii() {
                self.emit(self.atom(char::from(byte), span.clone()));
                offset += 1;
                continue;
            }
            let mut bytes = [0; 4];
            let matched = ansi[offset..].iter().take(bytes.len()).enumerate().find_map(
                |(index, &(byte, _))| {
                    bytes[index] = byte;
                    self.group.encoding.decode_without_bom_handling_and_without_replacement(
                        &bytes[..=index],
                    ).map(|text| (index + 1, text.into_owned()))
                },
            );
            if let Some((length, text)) = matched {
                for ch in text.chars() {
                    let mut atom = self.atom(ch, span.clone());
                    for (_, span) in &ansi[offset + 1..offset + length] {
                        atom.add_span(span.clone());
                    }
                    self.emit(atom);
                }
                offset += length;
            } else {
                self.warn("Invalid character sequence for the RTF ANSI code page");
                self.emit(self.atom(char::REPLACEMENT_CHARACTER, span.clone()));
                offset += 1;
            }
        }
    }

    fn boundary(&mut self) {
        self.finish_high_surrogate();
        self.active = None;
    }

    fn change_style(&mut self, word: &'a [u8], number: Option<i64>) {
        if word == b"plain" {
            self.group.styles = Arc::default();
        } else if let Some(key) = style_key(word) {
            let styles = Arc::make_mut(&mut self.group.styles);
            if matches!(word, b"ulnone" | b"nosupersub") || number == Some(0) && word == key &&
                matches!(word, b"b" | b"i" | b"ul" | b"strike" | b"v" | b"caps" | b"scaps")
            {
                styles.remove(key);
            } else {
                let value = number.unwrap_or_else(|| {
                    word.iter().fold(0i64, |value, &byte| (value << 8) | i64::from(byte))
                });
                styles.insert(key, value);
            }
        } else {
            return;
        }
        let mut hasher = DefaultHasher::new();
        self.group.styles.hash(&mut hasher);
        self.group.style_sig = if self.group.styles.is_empty() { 0 } else { hasher.finish() };
    }

    fn word(&mut self, word: &'a [u8], number: Option<i64>, span: Range<usize>) {
        match word {
            b"pict" => self.parsed.meta.has_pictures = true,
            b"shpgrp" => self.parsed.meta.has_group_shapes = true,
            _ => {}
        }
        if matches!(word, b"pict" | b"object" | b"bin" | b"fldinst") {
            self.barrier_pending = true;
        }
        let starred = std::mem::take(&mut self.group.starred);
        if self.group.excluded {
            return;
        }
        if excluded_destination(word) || starred &&
            !matches!(word, b"shp" | b"shpgrp" | b"shpinst" | b"shptxt" | b"fldrslt")
        {
            self.finish_high_surrogate();
            self.group.excluded = true;
            return;
        }
        match word {
            b"shp" | b"shpgrp" | b"shpinst" => {
                if self.group.kind().is_some() {
                    self.boundary();
                }
                self.group.shape_metadata = true;
            }
            b"shptxt" => {
                self.boundary();
                self.group.shape = Some(span.start);
                self.group.shape_metadata = false;
                self.parsed.meta.has_shape_text = true;
                self.segment_index((SegmentKind::ShapeText, span.start), span.end);
            }
            b"ansicpg" => match number.and_then(|n| u32::try_from(n).ok()) {
                Some(0) => {}
                Some(page) => {
                    self.parsed.meta.ansi_code_page = page;
                    if let Some(encoding) = encoding(page) {
                        self.group.encoding = encoding;
                    } else {
                        self.malformed("Unsupported RTF ANSI code page");
                    }
                }
                None => self.malformed("Invalid RTF ANSI code page"),
            },
            b"mac" | b"pc" | b"pca" => {
                let page = match word { b"mac" => 10000, _ => 866 };
                self.parsed.meta.ansi_code_page = page;
                self.group.encoding = encoding(page).expect("supported code page");
            }
            b"uc" => match number.and_then(|n| usize::try_from(n).ok()) {
                Some(n) => self.group.uc = n,
                None => self.malformed("Invalid Unicode fallback length"),
            },
            _ if self.group.shape_metadata => {},
            b"u" => match number.and_then(|n| {
                i16::try_from(n).map(|v| v as u16).or_else(|_| u16::try_from(n)).ok()
            }) {
                Some(unit) => {
                    self.parsed_unit = Some((unit, self.atom(char::REPLACEMENT_CHARACTER, span)));
                    self.fallback = self.group.uc;
                    if self.fallback == 0 {
                        self.finish_unit();
                    }
                }
                None => self.malformed("Invalid UTF-16 code unit"),
            },
            b"trowd" => {
                self.parsed.meta.has_tables = true;
                if self.group.shape.is_none() {
                    self.boundary();
                    self.group.table_depth = self.group.table_depth.max(1);
                    self.table_layout.row_definition(word, number);
                }
            }
            b"trleft" | b"cellx" | b"clmgf" | b"clmrg" | b"clvmgf" | b"clvmrg"
                if self.group.shape.is_none() =>
            {
                self.table_layout.row_definition(word, number);
            }
            b"intbl" => {
                self.parsed.meta.has_tables = true;
                self.group.table_depth = self.group.table_depth.max(1);
            }
            b"itap" => {
                if let Some(depth) = number.and_then(|n| usize::try_from(n).ok()) {
                    self.group.table_depth = depth;
                    self.parsed.meta.has_tables |= depth > 0;
                }
            }
            b"pard" => self.group.table_depth = 0,
            b"cell" | b"nestcell" | b"row" | b"nestrow" if self.group.shape.is_none() => {
                self.boundary();
                if word == b"row" {
                    self.table_layout.end_row();
                    self.group.table_depth = 0;
                } else if word == b"nestrow" {
                    self.group.table_depth = self.group.table_depth.saturating_sub(1);
                } else if word == b"cell" {
                    self.table_layout.end_cell();
                }
            }
            b"tphmrg" | b"tphpg" | b"tphcol" | b"tpvmrg" | b"tpvpg" | b"tpvpara" |
            b"tposx" | b"tposy" | b"tposnegx" | b"tposnegy" | b"tposxc" |
            b"tposxl" | b"tposxr" | b"tposyt" | b"tposyb" | b"tabsnoovrlp" => {
                self.parsed.meta.has_tables = true;
                self.parsed.meta.has_floating_tables = true;
            }
            _ => {
                let ch = match word {
                    b"par" | b"line" | b"page" | b"sect" => Some('\n'),
                    b"tab" => Some('\t'),
                    b"emdash" => Some('—'),
                    b"endash" => Some('–'),
                    b"emspace" => Some('\u{2003}'),
                    b"enspace" => Some('\u{2002}'),
                    b"qmspace" => Some('\u{2005}'),
                    b"bullet" => Some('•'),
                    b"lquote" => Some('‘'),
                    b"rquote" => Some('’'),
                    b"ldblquote" => Some('“'),
                    b"rdblquote" => Some('”'),
                    b"ltrmark" => Some('\u{200e}'),
                    b"rtlmark" => Some('\u{200f}'),
                    b"zwj" => Some('\u{200d}'),
                    b"zwnj" => Some('\u{200c}'),
                    _ => None,
                };
                if let Some(ch) = ch {
                    self.finish_high_surrogate();
                    self.emit(self.atom(ch, span));
                } else {
                    self.change_style(word, number);
                }
            }
        }
    }

    fn parse(mut self) -> ParsedRtf {
        let mut offset = self.raw.iter().position(|byte| !byte.is_ascii_whitespace())
            .unwrap_or(self.raw.len());
        if self.raw.get(offset) != Some(&b'{') ||
            !matches!(token(self.raw, offset.saturating_add(1).min(self.raw.len().saturating_sub(1))),
                Ok((Token::Word(b"rtf", Some(1), _), _)))
        {
            self.malformed("Missing RTF document header");
            return self.parsed;
        }
        let mut closed = false;
        while offset < self.raw.len() {
            if closed {
                if self.raw[offset..].iter().any(|&byte| byte != 0 && !byte.is_ascii_whitespace()) {
                    self.malformed("Unexpected bytes after the RTF root group");
                }
                break;
            }
            let (token, end) = match token(self.raw, offset) {
                Ok(token) => token,
                Err(reason) => {
                    self.malformed(reason);
                    break;
                }
            };
            let span = offset..end;
            offset = end;
            if matches!(token, Token::Ignored) {
                continue;
            }
            if self.fallback > 0 {
                if matches!(token, Token::Open | Token::Close) {
                    self.fallback = 0;
                } else {
                    self.fallback -= 1;
                    if let Some((_, atom)) = &mut self.parsed_unit {
                        atom.add_span(span);
                    }
                    if self.fallback == 0 {
                        self.finish_unit();
                    }
                    continue;
                }
                self.finish_unit();
            }
            if !matches!(token, Token::HexByte(_) | Token::RawByte(_)) {
                self.flush_ansi();
            }
            match token {
                Token::Open => {
                    self.parents.push(self.group.clone());
                    self.group.starred = false;
                }
                Token::Close => {
                    let Some(parent) = self.parents.pop() else {
                        self.malformed("Unmatched closing brace");
                        break;
                    };
                    if self.group.kind() != parent.kind() && self.group.kind().is_some() {
                        self.finish_high_surrogate();
                        if self.group.shape != parent.shape {
                            self.active = None;
                        }
                    }
                    if self.parents.is_empty() {
                        self.finish_high_surrogate();
                        closed = true;
                    }
                    self.group = parent;
                }
                Token::Word(word, number, space) => {
                    if !space && word != b"bin" {
                        self.parsed.undelimited_word_ends.push(end);
                    }
                    self.word(word, number, span);
                }
                Token::Symbol(b'*') => self.group.starred = true,
                Token::Symbol(symbol) if self.group.kind().is_some() => {
                    self.group.starred = false;
                    let ch = match symbol {
                        b'\\' | b'{' | b'}' => Some(char::from(symbol)),
                        b'~' => Some('\u{00a0}'),
                        b'-' => Some('\u{00ad}'),
                        b'_' => Some('\u{2011}'),
                        b'\r' | b'\n' => Some('\n'),
                        _ => None,
                    };
                    if let Some(ch) = ch {
                        self.finish_high_surrogate();
                        self.emit(self.atom(ch, span));
                    }
                }
                Token::HexByte(0) | Token::RawByte(0) => {
                    self.flush_ansi();
                    if self.group.starred {
                        self.group.excluded = true;
                    }
                }
                Token::HexByte(byte) | Token::RawByte(byte) if self.group.kind().is_some() => {
                    if self.group.starred {
                        self.group.excluded = true;
                    } else {
                        self.ansi.push((byte, span));
                    }
                }
                _ => {}
            }
        }
        self.flush_ansi();
        self.finish_unit();
        self.finish_high_surrogate();
        if !closed {
            self.malformed("Unclosed RTF root or nested group");
        }
        self.parsed.layout_blocks.extend(self.table_layout.finish());
        self.parsed
    }
}

pub fn parse(raw: &[u8]) -> ParsedRtf {
    Parser::new(raw).parse()
}

#[cfg(any(windows, test))]
pub fn trim_clipboard_padding(bytes: &mut Vec<u8>) {
    let mut offset = bytes.iter().position(|byte| !byte.is_ascii_whitespace()).unwrap_or(0);
    if bytes.get(offset) != Some(&b'{') {
        return;
    }
    let mut depth = 0usize;
    while offset < bytes.len() {
        let Ok((token, next)) = token(bytes, offset) else { return };
        match token {
            Token::Open => depth += 1,
            Token::Close => {
                depth -= 1;
                if depth == 0 {
                    let after_ws = next + bytes[next..].iter()
                        .take_while(|byte| byte.is_ascii_whitespace()).count();
                    if bytes.get(after_ws) == Some(&0) {
                        bytes.truncate(after_ws);
                    }
                    return;
                }
            }
            _ => {}
        }
        offset = next;
    }
}
