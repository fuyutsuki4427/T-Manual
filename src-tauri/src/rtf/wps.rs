use super::parser::{token, Token};
use std::ops::Range;

#[derive(Default)]
struct Shape {
    textbox: bool,
    transparent: bool,
    borderless: bool,
    rotation: Option<Range<usize>>,
    flow: Option<usize>,
    top_anchor: Option<usize>,
    has_insets: bool,
}

impl Shape {
    fn property(&mut self, raw: &[u8], start: usize, end: usize) {
        let Some(pair) = raw[start..end].strip_prefix(br"{\sn ") else {
            return;
        };
        match pair {
            br"shapeType}{\sv 202}}" => self.textbox = true,
            br"fFilled}{\sv 0}}" => self.transparent = true,
            br"fLine}{\sv 0}}" => self.borderless = true,
            br"Rotation}{\sv -5898240}}" | br"Rotation}{\sv 17694720}}" => {
                self.rotation = Some(end - 10..end - 2);
            }
            br"txflTextFlow}{\sv 0}}" => self.flow = Some(end - 3),
            br"anchorText}{\sv 0}}" => self.top_anchor = Some(end - 3),
            p if p.starts_with(b"dxTextLeft}")
                || p.starts_with(b"dxTextRight}")
                || p.starts_with(b"dyTextTop}")
                || p.starts_with(b"dyTextBottom}") =>
            {
                self.has_insets = true;
            }
            _ => {}
        }
    }
}

enum Group {
    Open(usize),
    Drawing,
    Shape,
    Instructions(Shape),
    Property(usize),
}

// WPS clips text when importing grouped text boxes with a -90° shape rotation
// (16.16 fixed point). WPS already exported the rotated bounds. Use bottom-to-top
// text inside those bounds, leaving the stored RTF and binding offsets untouched.
pub fn prepare_clipboard(raw: &mut Vec<u8>) {
    let mut groups = Vec::new();
    let mut edits = Vec::new();
    let mut pos = 0;
    while pos < raw.len() {
        // Skip long hexadecimal picture runs. The tokenizer consumes \bin payloads.
        if !matches!(raw[pos], b'{' | b'}' | b'\\') {
            pos += 1;
            continue;
        }
        let Ok((item, end)) = token(raw, pos) else {
            return;
        };
        match item {
            Token::Open => groups.push(Group::Open(pos)),
            Token::Close => {
                let Some(group) = groups.pop() else { return };
                if let (Group::Property(start), Some(Group::Instructions(shape))) =
                    (group, groups.last_mut())
                {
                    shape.property(raw, start, end);
                }
            }
            Token::Word(word, _, _) => {
                let Some((current, parents)) = groups.split_last_mut() else {
                    return;
                };
                match word {
                    b"shpgrp" => *current = Group::Drawing,
                    b"shp" if parents.iter().any(|g| matches!(g, Group::Drawing)) => {
                        *current = Group::Shape;
                    }
                    b"shpinst" if matches!(parents.last(), Some(Group::Shape)) => {
                        *current = Group::Instructions(Shape::default());
                    }
                    b"sp" => *current = Group::Property(end),
                    b"shptxt" => {
                        if let (
                            Group::Open(start),
                            Some(Group::Instructions(Shape {
                                textbox: true,
                                transparent: true,
                                borderless: true,
                                rotation: Some(rotation),
                                flow: Some(flow),
                                top_anchor,
                                has_insets,
                            })),
                        ) = (current, parents.last())
                        {
                            edits.push((
                                rotation.clone(),
                                *flow,
                                end,
                                *top_anchor,
                                (!*has_insets).then_some(*start),
                            ));
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        pos = end;
    }
    if !groups.is_empty() {
        return;
    }
    // WPS applies default insets even when the RTF omits them. In narrow
    // callouts this clips the glyph despite the correct text direction.
    const INSETS: &[u8] = br"{\sp {\sn dxTextLeft}{\sv 0}}{\sp {\sn dyTextTop}{\sv 0}}{\sp {\sn dxTextRight}{\sv 0}}{\sp {\sn dyTextBottom}{\sv 0}}";
    let mut insertions = Vec::new();
    for (rotation, flow, text, anchor, insert_at) in edits {
        raw[rotation].fill(b'0');
        raw[flow] = b'2';
        // Center WPS's default left-aligned label along the new vertical axis.
        if raw[text..].starts_with(br"\pard \plain \ql ") {
            raw[text + br"\pard \plain \q".len()] = b'c';
        }
        if let Some(start) = insert_at {
            if let Some(anchor) = anchor {
                raw[anchor] = b'1';
            }
            insertions.push(start);
        }
    }
    // Expand once and move each intervening picture at most once.
    let mut end = raw.len();
    raw.resize(end + insertions.len() * INSETS.len(), 0);
    for (index, start) in insertions.into_iter().enumerate().rev() {
        let dest = start + index * INSETS.len();
        raw.copy_within(start..end, dest + INSETS.len());
        raw[dest..dest + INSETS.len()].copy_from_slice(INSETS);
        end = start;
    }
}
