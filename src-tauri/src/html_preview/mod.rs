use crate::rtf::ExtractedPicture;
use ammonia::{Builder, UrlRelative};
use base64::{engine::general_purpose::STANDARD, Engine};
use sha2::{Digest, Sha256};
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};

pub(crate) const IMAGE_LIMIT: usize = 5 * 1024 * 1024;
const TOTAL_LIMIT: usize = 20 * 1024 * 1024;
const ASSET_SCHEME: &str = "tmanual-asset";
const ASSET_PREFIX: &str = "tmanual-asset://";
const CSP: &str = r#"<!doctype html><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src data:; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'">"#;

pub struct PreviewAsset {
    pub hash: String,
    pub mime: String,
    pub data: Vec<u8>,
}

pub struct HtmlPreview {
    pub html: String,
    pub assets: Vec<PreviewAsset>,
}

fn fragment(bytes: &[u8]) -> Option<&str> {
    const FIELDS: [&[u8]; 4] = [b"StartHTML", b"EndHTML", b"StartFragment", b"EndFragment"];
    let mut offsets = [None; 4];
    let mut header_len = 0;
    for line in bytes.split_inclusive(|&byte| byte == b'\n') {
        header_len += line.len();
        if let Some(colon) = line.iter().position(|&byte| byte == b':') {
            if let Some(index) = FIELDS.iter().position(|&field| field == &line[..colon]) {
                let value = std::str::from_utf8(&line[colon + 1..]).ok()?.trim();
                if offsets[index].is_some() || value.is_empty() || !value.bytes().all(|b| b.is_ascii_digit()) {
                    return None;
                }
                offsets[index] = Some(value.parse::<usize>().ok()?);
            }
        }
        if offsets.iter().all(Option::is_some) {
            break;
        }
        if offsets[0].is_some_and(|start| header_len >= start) {
            return None;
        }
    }
    let [Some(html_start), Some(html_end), Some(start), Some(end)] = offsets else { return None };
    if header_len <= html_start && html_start <= start && start <= end && end <= html_end &&
        html_end <= bytes.len()
    {
        std::str::from_utf8(&bytes[start..end]).ok()
    } else {
        None
    }
}

fn local_path(url: &str) -> Option<PathBuf> {
    let (scheme, rest) = url.split_once(':')?;
    if !scheme.eq_ignore_ascii_case("file") {
        return None;
    }
    let path = rest.strip_prefix("///")?;
    if path.starts_with('/') || path.contains(['?', '#', '\\']) {
        return None;
    }
    let mut unescaped = Vec::with_capacity(path.len());
    let mut bytes = path.bytes();
    while let Some(byte) = bytes.next() {
        if byte == b'%' {
            let high = (bytes.next()? as char).to_digit(16)?;
            let low = (bytes.next()? as char).to_digit(16)?;
            unescaped.push((high * 16 + low) as u8);
        } else {
            unescaped.push(byte);
        }
    }
    let path = std::str::from_utf8(&unescaped).ok()?;
    if path.starts_with('/') || path.contains('\\') || path.chars().any(char::is_control) ||
        path.split('/').any(|part| matches!(part, "." | ".."))
    {
        return None;
    }
    #[cfg(windows)]
    let path = {
        let (drive, tail) = path.split_once(":/")?;
        if drive.len() != 1 || !drive.as_bytes()[0].is_ascii_alphabetic() || tail.contains(':') ||
            tail.split('/').any(|part| part.ends_with([' ', '.']))
        {
            return None;
        }
        PathBuf::from(path)
    };
    #[cfg(not(windows))]
    let path = Path::new("/").join(path);
    Some(path)
}

fn is_local(path: &Path) -> bool {
    #[cfg(windows)]
    {
        use std::path::Prefix;
        matches!(path.components().next(), Some(Component::Prefix(prefix))
            if matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))) && path.is_absolute()
    }
    #[cfg(not(windows))]
    {
        path.is_absolute() && !path.to_string_lossy().starts_with("//")
    }
}

fn approved_roots(roots: &[PathBuf]) -> Vec<PathBuf> {
    roots.iter().filter_map(|root| {
        if !is_local(root) || root.components().any(|part| part == Component::ParentDir) {
            return None;
        }
        let canonical = root.canonicalize().ok()?;
        if !is_local(&canonical) || !canonical.is_dir() {
            return None;
        }
        // A redirected temp root must not grant access to a different directory.
        #[cfg(windows)]
        {
            let normalize = |path: &Path| {
                let path = path.to_string_lossy().replace('/', "\\");
                path.strip_prefix(r"\\?\").unwrap_or(&path).trim_end_matches('\\').to_lowercase()
            };
            if normalize(root) != normalize(&canonical) {
                return None;
            }
        }
        #[cfg(not(windows))]
        if root != &canonical {
            return None;
        }
        Some(canonical)
    }).collect()
}

#[cfg(windows)]
fn opened_path(file: &File) -> Option<PathBuf> {
    use std::ffi::{c_void, OsString};
    use std::os::windows::{ffi::OsStringExt, io::AsRawHandle};

    // The manifest enables the clipboard APIs. This path API comes from the same OS runtime.
    #[link(name = "kernel32")]
    extern "system" {
        fn GetFinalPathNameByHandleW(file: *mut c_void, path: *mut u16, len: u32, flags: u32) -> u32;
    }
    let length = unsafe { GetFinalPathNameByHandleW(file.as_raw_handle(), std::ptr::null_mut(), 0, 0) };
    if length == 0 {
        return None;
    }
    let mut wide = vec![0; length as usize];
    let written = unsafe { GetFinalPathNameByHandleW(file.as_raw_handle(), wide.as_mut_ptr(), length, 0) };
    if written == 0 || written >= length {
        return None;
    }
    Some(PathBuf::from(OsString::from_wide(&wide[..written as usize])))
}

fn mime_type(data: &[u8]) -> Option<&'static str> {
    if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if data.starts_with(b"\xff\xd8\xff") {
        Some("image/jpeg")
    } else if data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WEBP") {
        Some("image/webp")
    } else if data.starts_with(b"BM") {
        Some("image/bmp")
    } else {
        None
    }
}

fn in_roots(path: &Path, roots: &[PathBuf]) -> bool {
    is_local(path) && roots.iter().any(|root| path.starts_with(root))
}

fn read_asset(url: &str, roots: &[PathBuf]) -> Option<PreviewAsset> {
    let canonical = local_path(url)?.canonicalize().ok()?;
    if !in_roots(&canonical, roots) {
        return None;
    }
    let file = File::open(canonical).ok()?;
    #[cfg(windows)]
    if !in_roots(&opened_path(&file)?, roots) {
        return None;
    }
    let metadata = file.metadata().ok()?;
    if !metadata.is_file() || metadata.len() > IMAGE_LIMIT as u64 {
        return None;
    }
    let mut data = Vec::new();
    file.take(IMAGE_LIMIT as u64 + 1).read_to_end(&mut data).ok()?;
    if data.len() > IMAGE_LIMIT {
        return None;
    }
    Some(PreviewAsset {
        hash: hex::encode(Sha256::digest(&data)),
        mime: mime_type(&data)?.into(),
        data,
    })
}

fn sanitizer(scheme: &'static str) -> Builder<'static> {
    let mut builder = Builder::default();
    builder
        .tags(HashSet::from([
            "div", "span", "p", "br", "hr", "b", "strong", "i", "em", "u", "s", "strike",
            "sub", "sup", "pre", "blockquote", "font", "h1", "h2", "h3", "h4", "h5", "h6",
            "ol", "ul", "li", "table", "thead", "tbody", "tfoot", "tr", "td", "th",
            "caption", "col", "colgroup", "img",
        ]))
        .tag_attributes(HashMap::from([
            ("img", HashSet::from(["src", "alt", "width", "height"])),
            ("td", HashSet::from(["colspan", "rowspan", "width", "height", "valign", "bgcolor"])),
            ("th", HashSet::from(["colspan", "rowspan", "width", "height", "valign", "bgcolor"])),
            ("table", HashSet::from(["width", "border", "cellpadding", "cellspacing", "bgcolor"])),
            ("font", HashSet::from(["color", "face", "size"])),
            ("col", HashSet::from(["span", "width"])),
        ]))
        .generic_attributes(HashSet::from(["align", "title", "style"]))
        .clean_content_tags(HashSet::from(["script", "style", "iframe", "object", "template"]))
        .filter_style_properties(HashSet::from([
            "color", "background-color", "font-family", "font-size", "font-weight", "font-style",
            "text-align", "text-decoration", "text-indent", "vertical-align", "line-height",
            "white-space", "width", "height", "max-width", "border", "border-top", "border-right",
            "border-left", "border-bottom", "border-width", "border-style", "border-color",
            "border-collapse", "border-spacing", "margin", "margin-left", "margin-right",
            "margin-top", "margin-bottom", "padding", "padding-left", "padding-right",
            "padding-top", "padding-bottom",
        ]))
        .url_schemes(HashSet::from([scheme]))
        .url_relative(UrlRelative::Deny)
        .link_rel(None);
    builder
}

fn safe_style(value: &str) -> bool {
    !value.contains(['(', ')', '\\', '@'])
}

#[derive(Default)]
struct Assets {
    images: HashMap<String, PreviewAsset>,
    paths: HashMap<String, String>,
    size: usize,
}

fn capture_with_roots(bytes: &[u8], roots: &[PathBuf]) -> Option<HtmlPreview> {
    let html = fragment(bytes)?;
    let roots = approved_roots(roots);
    let assets = Arc::new(Mutex::new(Assets::default()));
    let captured = Arc::clone(&assets);
    let cache = sanitizer("file").attribute_filter(move |tag, attr, value| {
        if attr == "style" && !safe_style(value) {
            return None;
        }
        if tag != "img" || attr != "src" {
            return Some(Cow::Borrowed(value));
        }
        let mut captured = captured.lock().ok()?;
        if let Some(hash) = captured.paths.get(value) {
            return Some(Cow::Owned(format!("{ASSET_PREFIX}{hash}")));
        }
        let asset = read_asset(value, &roots)?;
        let hash = asset.hash.clone();
        if !captured.images.contains_key(&hash) {
            if captured.size + asset.data.len() > TOTAL_LIMIT {
                return None;
            }
            captured.size += asset.data.len();
            captured.images.insert(hash.clone(), asset);
        }
        captured.paths.insert(value.into(), hash.clone());
        Some(Cow::Owned(format!("{ASSET_PREFIX}{hash}")))
    }).clean(html).to_string();
    let assets = Arc::try_unwrap(assets).ok()?.into_inner().ok()?.images.into_values().collect();
    Some(HtmlPreview { html: cache, assets })
}

pub fn capture(bytes: &[u8]) -> Option<HtmlPreview> {
    let mut roots = Vec::new();
    if let Some(temp) = std::env::var_os("TEMP") {
        roots.push(temp.into());
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let local = PathBuf::from(local);
        roots.push(local.join("Temp"));
        roots.push(local.join("Kingsoft"));
    }
    capture_with_roots(bytes, &roots)
}

pub fn resolve(html: &str, assets: Vec<PreviewAsset>) -> String {
    let images: HashMap<_, _> = assets.into_iter().filter_map(|asset| {
        let mime = mime_type(&asset.data)?;
        if mime != asset.mime || asset.data.len() > IMAGE_LIMIT {
            return None;
        }
        Some((asset.hash, format!("data:{mime};base64,{}", STANDARD.encode(asset.data))))
    }).collect();
    let clean = sanitizer(ASSET_SCHEME).attribute_filter(move |tag, attr, value| {
        if attr == "style" && !safe_style(value) {
            return None;
        }
        if tag == "img" && attr == "src" {
            return images.get(value.strip_prefix(ASSET_PREFIX)?).cloned().map(Cow::Owned);
        }
        Some(Cow::Borrowed(value))
    }).clean(html).to_string();
    format!("{CSP}{clean}")
}

struct ImageSlot {
    insert_at: usize,
    width: Option<u32>,
    height: Option<u32>,
}

fn image_slot(mut attributes: &[u8], insert_at: usize) -> Option<ImageSlot> {
    let mut slot = ImageSlot { insert_at, width: None, height: None };
    loop {
        attributes = attributes.trim_ascii_start();
        if attributes.is_empty() {
            return Some(slot);
        }
        let name_end = attributes.iter().position(|b| b.is_ascii_whitespace() || matches!(b, b'=' | b'/'))
            .unwrap_or(attributes.len());
        let name = &attributes[..name_end];
        if name.is_empty() {
            attributes = &attributes[1..];
            continue;
        }
        attributes = attributes[name_end..].trim_ascii_start();
        let Some(value) = attributes.strip_prefix(b"=") else { continue };
        if name.eq_ignore_ascii_case(b"src") {
            return None;
        }
        let value = value.trim_ascii_start();
        let (start, end, next) = match value.first() {
            Some(&quote @ (b'\'' | b'"')) => {
                let end = value[1..].iter().position(|&b| b == quote)? + 1;
                (1, end, end + 1)
            }
            _ => {
                let end = value.iter().position(u8::is_ascii_whitespace).unwrap_or(value.len());
                (0, end, end)
            }
        };
        let dimension = || std::str::from_utf8(value[start..end].trim_ascii()).ok()?.parse().ok();
        if name.eq_ignore_ascii_case(b"width") {
            slot.width = dimension();
        } else if name.eq_ignore_ascii_case(b"height") {
            slot.height = dimension();
        }
        attributes = &value[next..];
    }
}

fn missing_image_tags(html: &str) -> impl Iterator<Item = ImageSlot> + '_ {
    let mut rest = html;
    std::iter::from_fn(move || loop {
        let open = rest.find('<')?;
        rest = &rest[open + 1..];
        if let Some(comment) = rest.strip_prefix("!--") {
            rest = &comment[comment.find("-->")? + 3..];
            continue;
        }
        if !rest.as_bytes().first().is_some_and(|b| b.is_ascii_alphabetic() || matches!(b, b'/' | b'!')) {
            continue;
        }
        let mut quote = None;
        let end = rest.bytes().position(|b| match quote {
            Some(delimiter) => {
                if b == delimiter {
                    quote = None;
                }
                false
            }
            None if matches!(b, b'\'' | b'"') => {
                quote = Some(b);
                false
            }
            None => b == b'>',
        })?;
        let tag = &rest.as_bytes()[..end];
        let insert_at = html.len() - rest.len() + 3;
        rest = &rest[end + 1..];
        if tag.get(..3).is_some_and(|name| name.eq_ignore_ascii_case(b"img"))
            && tag.get(3).is_none_or(|b| b.is_ascii_whitespace() || *b == b'/')
        {
            if let Some(slot) = image_slot(&tag[3..], insert_at) {
                return Some(slot);
            }
        }
    })
}

pub(crate) fn has_missing_images(html: &str) -> bool {
    missing_image_tags(html).next().is_some()
}

pub fn backfill_missing_images(html: &str, pictures: &[ExtractedPicture]) -> String {
    if pictures.is_empty() {
        return html.to_owned();
    }
    let slots: Vec<_> = missing_image_tags(html).collect();
    if slots.is_empty() {
        return html.to_owned();
    }

    let mut candidates: Vec<_> = pictures.iter().collect();
    if candidates.len() != slots.len() {
        let top_level: Vec<_> = pictures.iter().filter(|p| !p.in_shptxt).collect();
        if top_level.len() >= slots.len() {
            candidates = top_level;
            if candidates.len() > slots.len()
                && slots.iter().all(|slot| slot.width.max(slot.height) >= Some(100))
            {
                let large: Vec<_> = candidates.iter().copied().filter(|p| {
                    p.width.max(p.height).map_or(p.data.len() >= 16_384, |size| size >= 100)
                }).collect();
                if large.len() >= slots.len() {
                    candidates = large;
                }
            }
        }
    }

    let mut filled = String::with_capacity(html.len());
    let mut copied = 0;
    for (slot, picture) in slots.iter().zip(candidates) {
        filled.push_str(&html[copied..slot.insert_at]);
        filled.push_str(" src=\"data:");
        filled.push_str(&picture.mime);
        filled.push_str(";base64,");
        STANDARD.encode_string(&picture.data, &mut filled);
        filled.push('"');
        copied = slot.insert_at;
    }
    filled.push_str(&html[copied..]);
    filled
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::TestDir;
    use std::fs;

    fn picture(data: &[u8], width: u32, in_shptxt: bool) -> ExtractedPicture {
        ExtractedPicture {
            hash: hex::encode(Sha256::digest(data)),
            mime: "image/png".into(),
            original_format: "png",
            source_kind: if in_shptxt { "shape_inline" } else { "inline" },
            width: Some(width),
            height: None,
            data: data.to_vec(),
            in_shptxt,
            in_shpgrp: false,
        }
    }

    #[test]
    fn backfill_preserves_existing_sources_and_aligns_top_level_pictures() {
        let html = concat!(
            r#"<img width="456" height="325">"#,
            r#"<img SRC = "data:image/png;base64,existing">"#,
            r#"<span title="<img>"><IMG title='src="fake"> text' width=120 align=left></span>"#,
            "<!-- <img> -->",
        );
        let pictures = [picture(b"a", 456, false), picture(b"b", 120, true), picture(b"c", 120, false)];
        assert_eq!(backfill_missing_images(html, &pictures), concat!(
            r#"<img src="data:image/png;base64,YQ==" width="456" height="325">"#,
            r#"<img SRC = "data:image/png;base64,existing">"#,
            r#"<span title="<img>"><IMG src="data:image/png;base64,Yw==" title='src="fake"> text' width=120 align=left></span>"#,
            "<!-- <img> -->",
        ));
    }

    #[test]
    fn backfill_matches_exact_counts_prefers_large_pictures_and_leaves_excess_slots() {
        let pictures = [picture(b"a", 24, false), picture(b"b", 120, false), picture(b"c", 120, true)];
        let large_slot = r#"<img width="24" height="100" />"#;
        assert_eq!(
            backfill_missing_images(large_slot, &pictures),
            r#"<img src="data:image/png;base64,Yg==" width="24" height="100" />"#,
        );
        let imgs = |n| "<img>".repeat(n);
        let filled = backfill_missing_images(&imgs(3), &pictures);
        assert!(filled.ends_with(r#"<img src="data:image/png;base64,Yw==">"#));
        assert_eq!(backfill_missing_images(&imgs(4), &pictures), format!("{filled}<img>"));
        assert_eq!(backfill_missing_images(large_slot, &[]), large_slot);
        let existing = r#"<img src=data:image/png;base64,YQ==>"#;
        assert_eq!(backfill_missing_images(existing, &pictures), existing);
    }

    fn cf_html(html: &str) -> Vec<u8> {
        fn header(a: usize, b: usize, c: usize, d: usize) -> String {
            format!("Version:1.0\r\nStartHTML:{a:010}\r\nEndHTML:{b:010}\r\nStartFragment:{c:010}\r\nEndFragment:{d:010}\r\n")
        }
        let prefix = "<html><body>中文<!--StartFragment-->";
        let suffix = "<!--EndFragment--></body></html>";
        let offset = header(0, 0, 0, 0).len();
        let start = offset + prefix.len();
        let end = start + html.len();
        format!("{}{prefix}{html}{suffix}", header(offset, end + suffix.len(), start, end)).into_bytes()
    }

    fn file_url(path: &Path) -> String {
        let path = path.to_string_lossy();
        #[cfg(windows)]
        let path = path.strip_prefix(r"\\?\").unwrap_or(&path).replace('\\', "/");
        #[cfg(not(windows))]
        let path = path.trim_start_matches('/');
        format!("file:///{path}")
    }

    #[test]
    fn cf_html_uses_byte_offsets_and_only_retains_approved_images() {
        let directory = TestDir::new();
        let canonical = directory.path().canonicalize().unwrap();
        let allowed = canonical.join("allowed");
        fs::create_dir(&allowed).unwrap();
        let png = b"\x89PNG\r\n\x1a\nfixture";
        let image = allowed.join("a.png");
        let copy = allowed.join("b.png");
        let outside = canonical.join("outside.png");
        for path in [&image, &copy, &outside] {
            fs::write(path, png).unwrap();
        }
        let html = format!(r#"<p style="color:red;background-color:url(http://example.test)">机型</p>
            <script>alert(1)</script><img src="{}" onerror="bad()"><img src="{}">
            <img src="{}"><img src="{}/%2e%2e/outside.png">
            <img src="file://server/share/image.png"><img src="file:////server/share/image.png">
            <img src="https://example.test/image.png">
            <iframe src="http://example.test">bad</iframe><object>bad</object>"#,
            file_url(&image), file_url(&copy), file_url(&outside), file_url(&allowed));
        let bytes = cf_html(&html);
        assert_eq!(fragment(&bytes), Some(html.as_str()));
        let preview = capture_with_roots(&bytes, &[allowed]).unwrap();
        assert_eq!(preview.assets.len(), 1);
        assert_eq!(preview.html.matches(ASSET_PREFIX).count(), 2);
        for banned in ["onerror", "script", "alert(1)", "http:", "https:", "file:", "iframe", "object", "url("] {
            assert!(!preview.html.contains(banned), "{} still contains {banned}", preview.html);
        }
        let resolved = resolve(&preview.html, preview.assets);
        assert!(resolved.contains("机型"));
        assert!(resolved.contains("Content-Security-Policy"));
        assert_eq!(resolved.matches("data:image/png;base64,").count(), 2);
        assert!(!resolved.contains(ASSET_PREFIX));
        assert!(fragment(&bytes[..bytes.len() - 1]).is_none());
    }
}
