use super::parser::{token, Token};
use crate::models::FragmentImageDto;
use base64::{engine::general_purpose::STANDARD, Engine};
use sha2::{Digest, Sha256};

const PNG_SIGNATURE: &[u8; 8] = b"\x89PNG\r\n\x1a\n";

#[derive(Debug, Clone)]
pub struct ExtractedPicture {
    pub hash: String,
    pub mime: String,
    pub original_format: &'static str,
    pub source_kind: &'static str,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub data: Vec<u8>,
    pub in_shptxt: bool,
    #[allow(dead_code)]
    pub in_shpgrp: bool,
}

#[derive(Default)]
struct Group<'a> {
    destination: Option<&'a [u8]>,
    content_start: usize,
    has_pib: bool,
}

struct Picture {
    format: &'static str,
    width_goal: Option<i64>,
    height_goal: Option<i64>,
    scale_x: Option<i64>,
    scale_y: Option<i64>,
    data: Vec<u8>,
    high_nibble: Option<u8>,
    invalid: bool,
    in_shptxt: bool,
    in_shpgrp: bool,
    in_shape_base: bool,
}

impl Picture {
    fn new(ancestors: &[Group<'_>]) -> Option<Self> {
        let contains = |name: &[u8]| ancestors.iter().any(|g| g.destination == Some(name));
        let in_shpinst = contains(b"shpinst");
        if contains(b"nonshppict") || contains(b"shprslt") || contains(b"objdata")
            || (in_shpinst && contains(b"object"))
        {
            return None;
        }
        let in_pib = ancestors.iter().rposition(|g| g.destination == Some(b"sp"))
            .is_some_and(|i| ancestors[i].has_pib
                && ancestors[i + 1..].iter().any(|g| g.destination == Some(b"sv")));
        Some(Self {
            format: "",
            width_goal: None,
            height_goal: None,
            scale_x: None,
            scale_y: None,
            data: Vec::new(),
            high_nibble: None,
            invalid: false,
            in_shptxt: contains(b"shptxt"),
            in_shpgrp: contains(b"shpgrp"),
            in_shape_base: in_shpinst || in_pib,
        })
    }

    fn consume(&mut self, item: Token<'_>, raw: &[u8], end: usize) {
        match item {
            Token::Word(b"pngblip", ..) => self.format = "png",
            Token::Word(b"jpegblip", ..) => self.format = "jpeg",
            Token::Word(b"emfblip", ..) => self.format = "emf",
            Token::Word(b"picwgoal", value, _) => self.width_goal = value,
            Token::Word(b"pichgoal", value, _) => self.height_goal = value,
            Token::Word(b"picscalex", value, _) => self.scale_x = value,
            Token::Word(b"picscaley", value, _) => self.scale_y = value,
            Token::Word(b"bin", Some(length), _) => {
                // The tokenizer has already validated the length and advanced past the run.
                self.invalid |= self.high_nibble.is_some();
                self.data.extend_from_slice(&raw[end - length as usize..end]);
            }
            Token::RawByte(byte) if !byte.is_ascii_whitespace() => {
                if let Some(nibble) = (byte as char).to_digit(16) {
                    if let Some(high) = self.high_nibble.take() {
                        self.data.push(high * 16 + nibble as u8);
                    } else {
                        self.high_nibble = Some(nibble as u8);
                    }
                } else {
                    self.invalid = true;
                }
            }
            _ => {}
        }
    }

    fn finish(self) -> Option<ExtractedPicture> {
        if self.invalid || self.high_nibble.is_some() {
            return None;
        }
        let fallback = (
            goal_pixels(self.width_goal, self.scale_x),
            goal_pixels(self.height_goal, self.scale_y),
        );
        let (mime, width, height, data) = match self.format {
            "png" if self.data.starts_with(PNG_SIGNATURE) => {
                let (width, height) = png_dimensions(&self.data).unzip();
                ("image/png", width.or(fallback.0), height.or(fallback.1), self.data)
            }
            "jpeg" if self.data.starts_with(b"\xff\xd8") => {
                let (width, height) = jpeg_dimensions(&self.data).unzip();
                ("image/jpeg", width.or(fallback.0), height.or(fallback.1), self.data)
            }
            #[cfg(windows)]
            "emf" => {
                let (width, height, data) = emf::rasterize(&self.data, fallback.0.zip(fallback.1))?;
                ("image/png", Some(width), Some(height), data)
            }
            _ => return None,
        };
        let source_kind = if self.in_shptxt {
            "shape_inline"
        } else if self.in_shape_base {
            "shape_base"
        } else {
            "inline"
        };
        Some(ExtractedPicture {
            hash: hex::encode(Sha256::digest(&data)),
            mime: mime.into(),
            original_format: self.format,
            source_kind,
            width,
            height,
            data,
            in_shptxt: self.in_shptxt,
            in_shpgrp: self.in_shpgrp,
        })
    }
}

fn goal_pixels(goal: Option<i64>, scale: Option<i64>) -> Option<u32> {
    let goal = goal.filter(|&value| value > 0)?;
    let scale = scale.unwrap_or(100);
    let pixels = i128::from(goal) * i128::from(scale) / 1500;
    u32::try_from(pixels).ok().filter(|&value| value > 0)
}

pub(crate) fn png_dimensions(data: &[u8]) -> Option<(u32, u32)> {
    if data.get(12..16)? != b"IHDR" {
        return None;
    }
    let width = u32::from_be_bytes(data.get(16..20)?.try_into().ok()?);
    let height = u32::from_be_bytes(data.get(20..24)?.try_into().ok()?);
    (width > 0 && height > 0).then_some((width, height))
}

pub(crate) fn jpeg_dimensions(data: &[u8]) -> Option<(u32, u32)> {
    let mut remaining = data.get(2..)?;
    while remaining.first() == Some(&0xff) {
        let (&marker, tail) = remaining.iter().position(|&b| b != 0xff)
            .and_then(|i| remaining[i..].split_first())?;
        remaining = tail;
        match marker {
            0x00 | 0xd9 | 0xda => return None,
            0x01 | 0xd0..=0xd7 => continue,
            _ => {}
        }
        let length = u16::from_be_bytes(remaining.get(..2)?.try_into().ok()?) as usize;
        if length < 2 {
            return None;
        }
        let segment = remaining.get(..length)?;
        if matches!(marker, 0xc0..=0xc3) {
            let height = u16::from_be_bytes(segment.get(3..5)?.try_into().ok()?);
            let width = u16::from_be_bytes(segment.get(5..7)?.try_into().ok()?);
            return (width > 0 && height > 0).then_some((u32::from(width), u32::from(height)));
        }
        remaining = &remaining[length..];
    }
    None
}

pub fn extract_pictures(raw: &[u8]) -> Vec<ExtractedPicture> {
    let mut groups: Vec<Group<'_>> = Vec::new();
    let mut active: Option<(usize, Option<Picture>)> = None;
    let mut pictures = Vec::new();
    let mut cursor = 0;
    while cursor < raw.len() {
        let start = cursor;
        let Ok((item, end)) = token(raw, start) else { break };
        cursor = end;
        match item {
            Token::Open => groups.push(Group::default()),
            Token::Close => {
                if active.as_ref().is_some_and(|(depth, _)| *depth == groups.len()) {
                    if let Some(picture) = active.take().and_then(|(_, picture)| picture)
                        .and_then(Picture::finish)
                    {
                        pictures.push(picture);
                    }
                }
                let Some(group) = groups.pop() else { break };
                if group.destination == Some(b"sn") && raw[group.content_start..start].trim_ascii() == b"pib" {
                    if let Some(parent) = groups.last_mut().filter(|g| g.destination == Some(b"sp")) {
                        parent.has_pib = true;
                    }
                }
            }
            item => {
                if let Some((depth, picture)) = &mut active {
                    if let Some(picture) = picture.as_mut().filter(|_| *depth == groups.len()) {
                        picture.consume(item, raw, end);
                    }
                } else if let Token::Word(word, ..) = item {
                    if let Some(group) = groups.last_mut().filter(|g| g.destination.is_none()) {
                        group.destination = Some(word);
                        group.content_start = end;
                        if word == b"pict" {
                            let depth = groups.len();
                            active = Some((depth, Picture::new(&groups[..depth - 1])));
                        }
                    }
                }
            }
        }
    }
    pictures
}

pub fn to_dto(pictures: &[ExtractedPicture]) -> Vec<FragmentImageDto> {
    pictures.iter().enumerate().map(|(index, p)| FragmentImageDto {
        index: index + 1,
        hash: p.hash.clone(),
        mime: p.mime.clone(),
        original_format: p.original_format.into(),
        source_kind: p.source_kind.into(),
        width: p.width,
        height: p.height,
        bytes_len: p.data.len(),
        data_url: format!("data:{};base64,{}", p.mime, STANDARD.encode(&p.data)),
    }).collect()
}

#[cfg(windows)]
pub(crate) fn rasterize_emf_bytes(data: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    emf::rasterize(data, None)
}

pub(crate) fn encode_bgra_png(width: u32, height: u32, bgra: &[u8], preserve_alpha: bool) -> Option<Vec<u8>> {
    use flate2::{write::ZlibEncoder, Compression, Crc};
    use std::io::Write;

    let expected = (width as usize).checked_mul(height as usize)?.checked_mul(4)?;
    if width == 0 || height == 0 || bgra.len() < expected {
        return None;
    }
    let has_alpha = preserve_alpha && bgra[..expected].chunks_exact(4).any(|p| p[3] != 255);
    let bpp = if has_alpha { 4 } else { 3 };
    let mut zip = ZlibEncoder::new(Vec::new(), Compression::default());
    let mut scanline = Vec::with_capacity(1 + width as usize * bpp);
    for row in bgra[..expected].chunks_exact(width as usize * 4) {
        scanline.clear();
        scanline.push(0);
        if has_alpha {
            for pixel in row.chunks_exact(4) {
                scanline.extend_from_slice(&[pixel[2], pixel[1], pixel[0], pixel[3]]);
            }
        } else {
            for pixel in row.chunks_exact(4) {
                scanline.extend_from_slice(&[pixel[2], pixel[1], pixel[0]]);
            }
        }
        zip.write_all(&scanline).ok()?;
    }
    let compressed = zip.finish().ok()?;
    let mut png = PNG_SIGNATURE.to_vec();
    let mut header = [0; 13];
    header[..4].copy_from_slice(&width.to_be_bytes());
    header[4..8].copy_from_slice(&height.to_be_bytes());
    header[8] = 8;
    header[9] = if has_alpha { 6 } else { 2 };
    let write_chunk = |png: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]| {
        png.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let start = png.len();
        png.extend_from_slice(kind);
        png.extend_from_slice(data);
        let mut crc = Crc::new();
        crc.update(&png[start..]);
        png.extend_from_slice(&crc.sum().to_be_bytes());
    };
    write_chunk(&mut png, b"IHDR", &header);
    write_chunk(&mut png, b"IDAT", &compressed);
    write_chunk(&mut png, b"IEND", &[]);
    Some(png)
}

#[cfg(windows)]
mod emf {
    use super::PNG_SIGNATURE;
    use flate2::{write::ZlibEncoder, Compression, Crc};
    use std::{io::Write, mem::size_of, ptr, slice};
    use windows::Win32::Foundation::{RECT, RECTL};
    use windows::Win32::Graphics::Gdi::*;

    struct Metafile(HENHMETAFILE);

    impl Drop for Metafile {
        fn drop(&mut self) {
            let _ = unsafe { DeleteEnhMetaFile(Some(self.0)) };
        }
    }

    struct MemoryDc(HDC);

    impl Drop for MemoryDc {
        fn drop(&mut self) {
            let _ = unsafe { DeleteDC(self.0) };
        }
    }

    struct Bitmap(HBITMAP);

    impl Drop for Bitmap {
        fn drop(&mut self) {
            let _ = unsafe { DeleteObject(self.0.into()) };
        }
    }

    struct Selection<'a> {
        dc: &'a MemoryDc,
        previous: HGDIOBJ,
    }

    impl Drop for Selection<'_> {
        fn drop(&mut self) {
            unsafe { SelectObject(self.dc.0, self.previous) };
        }
    }

    fn dimensions(rect: RECTL) -> Option<(u32, u32)> {
        let width = i64::from(rect.right) - i64::from(rect.left);
        let height = i64::from(rect.bottom) - i64::from(rect.top);
        (width > 0 && height > 0).then_some((width as u32, height as u32))
    }

    pub(super) fn rasterize(data: &[u8], fallback: Option<(u32, u32)>) -> Option<(u32, u32, Vec<u8>)> {
        u32::try_from(data.len()).ok()?;
        // Own each handle as soon as GDI creates it. The selection guard is dropped
        // before the bitmap and restores the DC's previous bitmap.
        unsafe {
            let handle = SetEnhMetaFileBits(data);
            if handle.is_invalid() {
                return None;
            }
            let emf = Metafile(handle);
            let mut header = ENHMETAHEADER::default();
            if GetEnhMetaFileHeader(emf.0, size_of::<ENHMETAHEADER>() as u32, Some(&mut header)) == 0 {
                return None;
            }
            let (width, height) = dimensions(header.rclBounds)
                .or(fallback)
                .or_else(|| dimensions(header.rclFrame).map(|(w, h)| {
                    // The frame uses hundredths of a millimeter. Convert at 96 DPI.
                    ((u64::from(w) * 96 / 2540).max(1) as u32,
                     (u64::from(h) * 96 / 2540).max(1) as u32)
                }))?;
            let largest = f64::from(width.max(height));
            let scale = largest.clamp(64.0, 1600.0) / largest;
            let draw_width = (f64::from(width) * scale).round().max(1.0) as i32;
            let draw_height = (f64::from(height) * scale).round().max(1.0) as i32;
            // Keep a minimum canvas size even when a very narrow EMF cannot satisfy
            // both size limits at its original aspect ratio.
            let width = draw_width.max(64);
            let height = draw_height.max(64);
            let left = (width - draw_width) / 2;
            let top = (height - draw_height) / 2;
            let rect = RECT { left, top, right: left + draw_width, bottom: top + draw_height };

            let handle = CreateCompatibleDC(None);
            if handle.is_invalid() {
                return None;
            }
            let dc = MemoryDc(handle);
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width,
                    biHeight: -height,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = ptr::null_mut();
            let bitmap = Bitmap(CreateDIBSection(Some(dc.0), &info, DIB_RGB_COLORS, &mut bits, None, 0).ok()?);
            let bits = bits.cast::<u8>();
            if bits.is_null() {
                return None;
            }
            let byte_len = width as usize * height as usize * 4;
            ptr::write_bytes(bits, 0xff, byte_len);
            let previous = SelectObject(dc.0, bitmap.0.into());
            if previous.is_invalid() {
                return None;
            }
            let _selection = Selection { dc: &dc, previous };
            let played = PlayEnhMetaFile(dc.0, emf.0, &rect).as_bool();
            let flushed = GdiFlush().as_bool();
            if !played || !flushed {
                return None;
            }
            let pixels = slice::from_raw_parts(bits, byte_len);
            let png = encode_png(width as u32, height as u32, pixels)?;
            Some((width as u32, height as u32, png))
        }
    }

    fn encode_png(width: u32, height: u32, bgra: &[u8]) -> Option<Vec<u8>> {
        let mut zip = ZlibEncoder::new(Vec::new(), Compression::default());
        let mut scanline = Vec::with_capacity(1 + width as usize * 3);
        for row in bgra.chunks_exact(width as usize * 4) {
            scanline.clear();
            scanline.push(0);
            for pixel in row.chunks_exact(4) {
                scanline.extend_from_slice(&[pixel[2], pixel[1], pixel[0]]);
            }
            zip.write_all(&scanline).ok()?;
        }
        let compressed = zip.finish().ok()?;
        let mut png = PNG_SIGNATURE.to_vec();
        let mut header = [0; 13];
        header[..4].copy_from_slice(&width.to_be_bytes());
        header[4..8].copy_from_slice(&height.to_be_bytes());
        header[8] = 8;
        header[9] = 2;
        write_chunk(&mut png, b"IHDR", &header);
        write_chunk(&mut png, b"IDAT", &compressed);
        write_chunk(&mut png, b"IEND", &[]);
        Some(png)
    }

    fn write_chunk(png: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
        png.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let start = png.len();
        png.extend_from_slice(kind);
        png.extend_from_slice(data);
        let mut crc = Crc::new();
        crc.update(&png[start..]);
        png.extend_from_slice(&crc.sum().to_be_bytes());
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use crate::rtf::extract_pictures;
        use flate2::read::ZlibDecoder;
        use std::io::Read;
        use windows::core::PCWSTR;

        #[test]
        fn extracts_real_emf_as_png() {
            let bytes = unsafe {
                let dc = CreateEnhMetaFileW(None, PCWSTR::null(), None, PCWSTR::null());
                assert!(!dc.is_invalid());
                let drew = Rectangle(dc, 0, 0, 180, 120).as_bool();
                let handle = CloseEnhMetaFile(dc);
                assert!(!handle.is_invalid());
                let emf = Metafile(handle);
                assert!(drew);
                let mut bytes = vec![0; GetEnhMetaFileBits(emf.0, None) as usize];
                assert!(!bytes.is_empty());
                assert_eq!(GetEnhMetaFileBits(emf.0, Some(&mut bytes)) as usize, bytes.len());
                bytes
            };
            let encoded = hex::encode(bytes);
            let rtf = format!(r"{{\rtf1{{\pict\emfblip {encoded}}}}}");
            let pictures = extract_pictures(rtf.as_bytes());
            let [picture] = pictures.as_slice() else { panic!("expected one EMF picture") };
            assert_eq!(picture.original_format, "emf");
            assert_eq!(picture.mime, "image/png");
            assert!(picture.data.starts_with(PNG_SIGNATURE));
            let (width, height) = picture.width.zip(picture.height).unwrap();
            assert!((64..=1600).contains(&width) && (64..=1600).contains(&height));
            assert_eq!(super::super::png_dimensions(&picture.data), Some((width, height)));

            let idat_len = u32::from_be_bytes(picture.data[33..37].try_into().unwrap()) as usize;
            assert_eq!(&picture.data[37..41], b"IDAT");
            let mut scanlines = Vec::new();
            ZlibDecoder::new(&picture.data[41..41 + idat_len]).read_to_end(&mut scanlines).unwrap();
            assert_eq!(scanlines.len(), (1 + width as usize * 3) * height as usize);
            assert!(scanlines.chunks_exact(1 + width as usize * 3)
                .any(|row| row[1..].iter().any(|&pixel| pixel < 255)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_hex_and_binary_and_skips_wps_duplicate_pictures() {
        let png = STANDARD.decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jq2kAAAAASUVORK5CYII=").unwrap();
        let jpeg = b"\xff\xd8\xff\xe0\x00\x05{\\}\xff\xc2\x00\x0b\x08\x00\x20\x00\x40\x01\x01\x11\x00\xff\xd9";
        let hex = hex::encode(&png);
        let (first, last) = hex.split_at(31);
        let png_group = format!("{{\\pict\\pngblip\\picwgoal9999 {{\\*\\picprop {{\\sp {{\\sn test}}}}}}{{\\*\\blipuid 123456}}{first}\r\n {last}}}");
        let mut raw = format!(r"{{\rtf1{{\*\shppict{png_group}}}{{\nonshppict{png_group}}}{{\shprslt{png_group}}}{{\objdata{png_group}}}").into_bytes();
        raw.extend_from_slice(br"{\shpgrp{\shp{\*\shpinst{\object{\result{\shppict");
        raw.extend_from_slice(png_group.as_bytes());
        raw.extend_from_slice(br"}}}{\sp{\sn pib}{\sv{\pict\jpegblip\bin");
        raw.extend_from_slice(format!("{} ", jpeg.len()).as_bytes());
        raw.extend_from_slice(jpeg);
        raw.extend_from_slice(br"}}}{\shptxt");
        raw.extend_from_slice(png_group.as_bytes());
        raw.extend_from_slice(br"}}}}");
        // The property alone also identifies a shape base picture outside shpinst.
        raw.extend_from_slice(format!(r"{{\sp {{\sn pib}}{{\sv {png_group}}}}}}}").as_bytes());

        let pictures = extract_pictures(&raw);
        let [inline, base, shape_inline, property] = pictures.as_slice() else {
            panic!("expected four primary pictures, got {}", pictures.len());
        };
        assert_eq!(inline.data, png);
        assert_eq!(inline.hash, hex::encode(Sha256::digest(&png)));
        assert_eq!((inline.mime.as_str(), inline.original_format, inline.source_kind), ("image/png", "png", "inline"));
        assert_eq!(inline.width.zip(inline.height), Some((1, 1)));
        assert_eq!(base.data, jpeg);
        assert_eq!(base.hash, hex::encode(Sha256::digest(jpeg)));
        assert_eq!((base.mime.as_str(), base.original_format, base.source_kind), ("image/jpeg", "jpeg", "shape_base"));
        assert_eq!(base.width.zip(base.height), Some((64, 32)));
        assert!(base.in_shpgrp && !base.in_shptxt);
        assert_eq!(shape_inline.source_kind, "shape_inline");
        assert!(shape_inline.in_shpgrp && shape_inline.in_shptxt);
        assert_eq!(property.source_kind, "shape_base");
        assert!(!property.in_shpgrp && !property.in_shptxt);
    }

    #[test]
    fn uses_scaled_goal_dimensions_and_skips_unsupported_or_invalid_payloads() {
        let rtf = br"{\rtf1{\pict\jpegblip\picwgoal6000\picscalex50\pichgoal4500\picscaley200 ffd8ffd9}
            {\pict\wmetafile8 ffd8ffd9}{\pict\jpegblip 0011}{\pict\pngblip 89504e470d0a1a0}
            {\pict\emfblip 0011}{\pict\jpegblip\bin99 broken}}";
        let pictures = extract_pictures(rtf);
        let [jpeg] = pictures.as_slice() else { panic!("expected only the valid JPEG") };
        assert_eq!(jpeg.width.zip(jpeg.height), Some((200, 600)));
        assert_eq!(jpeg.data, b"\xff\xd8\xff\xd9");
    }
}
