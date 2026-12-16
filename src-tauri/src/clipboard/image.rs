use crate::db::parallel_images::PARALLEL_IMAGE_LIMIT;
use crate::error::{AppError, Result};
use crate::rtf::pictures;
use std::fs;
use std::path::Path;

const PNG_SIGNATURE: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
const MAX_IMAGE_DIM: u32 = 16_384;
const MAX_IMAGE_PIXELS: u64 = 32_000_000;
const MAX_BATCH_IMAGES: usize = 30;
#[cfg(windows)]
const MAX_CLIPBOARD_RAW_BYTES: usize = 48 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct CapturedImage {
    pub mime: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub data: Vec<u8>,
}

fn validate_dimensions(width: Option<u32>, height: Option<u32>) -> Result<()> {
    if let (Some(w), Some(h)) = (width, height) {
        if w == 0 || h == 0 || w > MAX_IMAGE_DIM || h > MAX_IMAGE_DIM {
            return Err(AppError::invalid(format!(
                "图片尺寸 {w}×{h} 超出支持上限（最大 {MAX_IMAGE_DIM}×{MAX_IMAGE_DIM}）"
            )));
        }
        let pixels = u64::from(w).saturating_mul(u64::from(h));
        if pixels > MAX_IMAGE_PIXELS {
            return Err(AppError::invalid(format!(
                "图片总像素过高（{w}×{h}），请适当压缩后再导入（上限约 3200 万像素）"
            )));
        }
    }
    Ok(())
}

fn gif_dimensions(data: &[u8]) -> Option<(u32, u32)> {
    if data.len() < 10 || !(data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a")) {
        return None;
    }
    let width = u16::from_le_bytes([data[6], data[7]]) as u32;
    let height = u16::from_le_bytes([data[8], data[9]]) as u32;
    (width > 0 && height > 0).then_some((width, height))
}

fn webp_dimensions(data: &[u8]) -> Option<(u32, u32)> {
    if data.len() < 30 || &data[0..4] != b"RIFF" || &data[8..12] != b"WEBP" {
        return None;
    }
    match &data[12..16] {
        b"VP8X" if data.len() >= 30 => {
            let w = 1 + (u32::from(data[24]) | (u32::from(data[25]) << 8) | (u32::from(data[26]) << 16));
            let h = 1 + (u32::from(data[27]) | (u32::from(data[28]) << 8) | (u32::from(data[29]) << 16));
            Some((w, h))
        }
        b"VP8 " if data.len() >= 30 && data[23..26] == [0x9d, 0x01, 0x2a] => {
            let w = u16::from_le_bytes([data[26], data[27]]) & 0x3fff;
            let h = u16::from_le_bytes([data[28], data[29]]) & 0x3fff;
            (w > 0 && h > 0).then_some((u32::from(w), u32::from(h)))
        }
        b"VP8L" if data.len() >= 25 && data[20] == 0x2f => {
            let bits = u32::from_le_bytes([data[21], data[22], data[23], data[24]]);
            let w = (bits & 0x3fff) + 1;
            let h = ((bits >> 14) & 0x3fff) + 1;
            Some((w, h))
        }
        _ => None,
    }
}

pub fn normalize_image_bytes(bytes: Vec<u8>) -> Result<CapturedImage> {
    if bytes.is_empty() {
        return Err(AppError::invalid("图片内容为空"));
    }
    if bytes.len() > PARALLEL_IMAGE_LIMIT {
        return Err(AppError::invalid(format!(
            "单张图片不能超过 {} MB",
            PARALLEL_IMAGE_LIMIT / (1024 * 1024)
        )));
    }
    if bytes.starts_with(PNG_SIGNATURE) {
        let (width, height) = pictures::png_dimensions(&bytes).unzip();
        validate_dimensions(width, height)?;
        return Ok(CapturedImage {
            mime: "image/png".into(),
            width,
            height,
            data: bytes,
        });
    }
    if bytes.starts_with(b"\xff\xd8") {
        let (width, height) = pictures::jpeg_dimensions(&bytes).unzip();
        validate_dimensions(width, height)?;
        return Ok(CapturedImage {
            mime: "image/jpeg".into(),
            width,
            height,
            data: bytes,
        });
    }
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        let (width, height) = gif_dimensions(&bytes).unzip();
        validate_dimensions(width, height)?;
        return Ok(CapturedImage {
            mime: "image/gif".into(),
            width,
            height,
            data: bytes,
        });
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        let (width, height) = webp_dimensions(&bytes).unzip();
        validate_dimensions(width, height)?;
        return Ok(CapturedImage {
            mime: "image/webp".into(),
            width,
            height,
            data: bytes,
        });
    }
    #[cfg(windows)]
    if bytes.starts_with(b"BM") {
        let (width, height, bgra) = windows_img::decode_to_bgra(&bytes)?;
        let png = pictures::encode_bgra_png(width, height, &bgra, true)
            .ok_or_else(|| AppError::invalid("无法将 BMP 图片转换为 PNG"))?;
        if png.len() > PARALLEL_IMAGE_LIMIT {
            return Err(AppError::invalid(format!(
                "转换后的图片超过 {} MB 限制",
                PARALLEL_IMAGE_LIMIT / (1024 * 1024)
            )));
        }
        return Ok(CapturedImage {
            mime: "image/png".into(),
            width: Some(width),
            height: Some(height),
            data: png,
        });
    }
    Err(AppError::invalid("仅支持 PNG、JPEG、GIF、WebP 或 BMP 格式的图片"))
}

pub fn load_image_file(path: &Path) -> Result<CapturedImage> {
    let meta = fs::metadata(path)?;
    if !meta.is_file() {
        return Err(AppError::invalid("所选路径不是有效文件"));
    }
    if meta.len() > PARALLEL_IMAGE_LIMIT as u64 {
        return Err(AppError::invalid(format!(
            "单张图片不能超过 {} MB",
            PARALLEL_IMAGE_LIMIT / (1024 * 1024)
        )));
    }
    let bytes = fs::read(path)?;
    normalize_image_bytes(bytes)
}

#[cfg(windows)]
mod windows_img {
    use super::{
        load_image_file, normalize_image_bytes, validate_dimensions, CapturedImage,
        MAX_BATCH_IMAGES, MAX_CLIPBOARD_RAW_BYTES,
    };
    use crate::clipboard::RTF_FORMAT;
    use crate::db::parallel_images::PARALLEL_IMAGE_LIMIT;
    use crate::error::{AppError, Result};
    use crate::rtf::{self, pictures};
    use std::ffi::c_void;
    use std::path::PathBuf;
    use std::ptr;
    use std::time::Duration;
    use windows::Win32::Foundation::GlobalFree as WinGlobalFree;
    use windows::Win32::Graphics::Gdi::{
        GetEnhMetaFileBits, BITMAPINFOHEADER, BI_RGB, HENHMETAFILE,
    };
    use windows::Win32::Graphics::GdiPlus::{
        BitmapData, GdipBitmapLockBits, GdipBitmapUnlockBits, GdipCreateBitmapFromStream,
        GdipDisposeImage, GdipGetImageHeight, GdipGetImageWidth, GdiplusShutdown, GdiplusStartup,
        GdiplusStartupInput, GpBitmap, ImageLockModeRead, Ok as GpOk, Rect,
    };
    use windows::Win32::System::Com::StructuredStorage::CreateStreamOnHGlobal;
    use windows::Win32::System::Memory::{
        GlobalAlloc as WinGlobalAlloc, GlobalLock as WinGlobalLock,
        GlobalUnlock as WinGlobalUnlock, GMEM_MOVEABLE as WIN_GMEM_MOVEABLE,
    };
    use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};
    use windows_sys::Win32::Foundation::{
        GetLastError, GlobalFree, SetLastError, HGLOBAL, HWND,
    };
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, GetClipboardData, IsClipboardFormatAvailable,
        OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
    };
    use windows_sys::Win32::System::Memory::{
        GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE,
    };
    use windows_sys::Win32::System::Ole::{CF_DIB, CF_DIBV5, CF_ENHMETAFILE, CF_HDROP};

    const PIXEL_FORMAT_32BPP_ARGB: i32 = 0x0026_200A;

    fn win_error(code: &str, action: &str) -> AppError {
        AppError::new(code, format!("{action}: {}", std::io::Error::last_os_error()))
    }

    fn register(name: &str) -> Result<u32> {
        let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
        let id = unsafe { RegisterClipboardFormatW(wide.as_ptr()) };
        if id == 0 {
            Err(win_error("CLIPBOARD_ERROR", "RegisterClipboardFormatW"))
        } else {
            Ok(id)
        }
    }

    fn finish<T>(operation: Result<T>, cleanup: Result<()>) -> Result<T> {
        match (operation, cleanup) {
            (operation, Ok(())) => operation,
            (Ok(_), Err(error)) => Err(error),
            (Err(mut error), Err(cleanup)) => {
                error.message.push_str(&format!(" ({cleanup})"));
                Err(error)
            }
        }
    }

    fn with_clipboard<T>(owner: HWND, operation: impl FnOnce() -> Result<T>) -> Result<T> {
        for attempt in 0..5 {
            if unsafe { OpenClipboard(owner) } != 0 {
                let result = operation();
                let close = if unsafe { CloseClipboard() } == 0 {
                    Err(win_error("CLIPBOARD_ERROR", "CloseClipboard"))
                } else {
                    Ok(())
                };
                return finish(result, close);
            }
            if attempt < 4 {
                std::thread::sleep(Duration::from_millis(30));
            }
        }
        Err(win_error("CLIPBOARD_BUSY", "OpenClipboard"))
    }

    fn unlock(handle: HGLOBAL) -> Result<()> {
        unsafe {
            SetLastError(0);
            if GlobalUnlock(handle) == 0 && GetLastError() != 0 {
                return Err(win_error("CLIPBOARD_ERROR", "GlobalUnlock"));
            }
        }
        Ok(())
    }

    /// RAII owner for a Win32 HGLOBAL that frees memory unless ownership is transferred to clipboard.
    struct OwnedGlobal(HGLOBAL);

    impl OwnedGlobal {
        fn from_bytes(bytes: &[u8]) -> Result<Self> {
            let handle = unsafe { GlobalAlloc(GMEM_MOVEABLE, bytes.len()) };
            if handle.is_null() {
                return Err(win_error("CLIPBOARD_ERROR", "GlobalAlloc"));
            }
            let owned = Self(handle);
            let target = unsafe { GlobalLock(owned.0) }.cast::<u8>();
            if target.is_null() {
                return Err(win_error("CLIPBOARD_ERROR", "GlobalLock"));
            }
            unsafe {
                ptr::copy_nonoverlapping(bytes.as_ptr(), target, bytes.len());
            }
            unlock(owned.0)?;
            Ok(owned)
        }

        fn as_raw(&self) -> HGLOBAL {
            self.0
        }

        fn release_ownership(mut self) {
            self.0 = ptr::null_mut();
        }
    }

    impl Drop for OwnedGlobal {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    GlobalFree(self.0);
                }
            }
        }
    }

    fn read_clipboard_bytes(format: u32, max_bytes: usize) -> Result<Vec<u8>> {
        let handle = unsafe { GetClipboardData(format) };
        if handle.is_null() {
            return Err(win_error("CLIPBOARD_ERROR", "GetClipboardData"));
        }
        let size = unsafe { GlobalSize(handle) };
        if size == 0 {
            return Err(win_error("CLIPBOARD_ERROR", "GlobalSize"));
        }
        if size > max_bytes {
            return Err(AppError::invalid(format!(
                "剪贴板图片数据过大（{} MB），超过支持上限",
                size / (1024 * 1024)
            )));
        }
        let source = unsafe { GlobalLock(handle) };
        if source.is_null() {
            return Err(win_error("CLIPBOARD_ERROR", "GlobalLock"));
        }
        let mut bytes = Vec::new();
        let res = bytes
            .try_reserve_exact(size)
            .map_err(|e| AppError::new("CLIPBOARD_ERROR", format!("分配剪贴板缓冲失败: {e}")))
            .map(|()| {
                unsafe { bytes.extend_from_slice(std::slice::from_raw_parts(source.cast(), size)) };
                bytes
            });
        finish(res, unlock(handle))
    }

    struct GdiPlusGuard {
        token: usize,
    }

    impl GdiPlusGuard {
        fn start() -> Result<Self> {
            let input = GdiplusStartupInput {
                GdiplusVersion: 1,
                ..Default::default()
            };
            let mut token = 0usize;
            let status = unsafe { GdiplusStartup(&mut token, &input, ptr::null_mut()) };
            if status != GpOk {
                return Err(AppError::new(
                    "IMAGE_ERROR",
                    format!("初始化 GDI+ 失败 (status={})", status.0),
                ));
            }
            Ok(Self { token })
        }
    }

    impl Drop for GdiPlusGuard {
        fn drop(&mut self) {
            unsafe { GdiplusShutdown(self.token) };
        }
    }

    struct GpBitmapGuard(*mut GpBitmap);

    impl Drop for GpBitmapGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    let _ = GdipDisposeImage(self.0.cast());
                }
            }
        }
    }

    struct BitmapLockGuard<'a> {
        bitmap: &'a GpBitmapGuard,
        data: BitmapData,
    }

    impl Drop for BitmapLockGuard<'_> {
        fn drop(&mut self) {
            unsafe {
                let _ = GdipBitmapUnlockBits(self.bitmap.0, &mut self.data);
            }
        }
    }

    pub(super) fn decode_to_bgra(bytes: &[u8]) -> Result<(u32, u32, Vec<u8>)> {
        let _gdi = GdiPlusGuard::start()?;
        let hglobal = unsafe { WinGlobalAlloc(WIN_GMEM_MOVEABLE, bytes.len()) }
            .map_err(|e| AppError::new("IMAGE_ERROR", format!("GlobalAlloc 失败: {e}")))?;
        let locked = unsafe { WinGlobalLock(hglobal) };
        if locked.is_null() {
            let _ = unsafe { WinGlobalFree(Some(hglobal)) };
            return Err(AppError::new("IMAGE_ERROR", "GlobalLock 失败"));
        }
        unsafe {
            ptr::copy_nonoverlapping(bytes.as_ptr(), locked.cast::<u8>(), bytes.len());
            let _ = WinGlobalUnlock(hglobal);
        }
        let stream = match unsafe { CreateStreamOnHGlobal(hglobal, true) } {
            Ok(s) => s,
            Err(e) => {
                let _ = unsafe { WinGlobalFree(Some(hglobal)) };
                return Err(AppError::new("IMAGE_ERROR", format!("CreateStreamOnHGlobal 失败: {e}")));
            }
        };

        let mut raw_bitmap: *mut GpBitmap = ptr::null_mut();
        let status = unsafe { GdipCreateBitmapFromStream(&stream, &mut raw_bitmap) };
        if status != GpOk || raw_bitmap.is_null() {
            return Err(AppError::new(
                "IMAGE_ERROR",
                format!("GDI+ 无法解码图片数据 (status={})", status.0),
            ));
        }
        let bitmap = GpBitmapGuard(raw_bitmap);

        let mut width = 0u32;
        let mut height = 0u32;
        if unsafe { GdipGetImageWidth(bitmap.0.cast(), &mut width) } != GpOk
            || unsafe { GdipGetImageHeight(bitmap.0.cast(), &mut height) } != GpOk
            || width == 0
            || height == 0
        {
            return Err(AppError::new("IMAGE_ERROR", "无法读取图片宽高"));
        }
        validate_dimensions(Some(width), Some(height))?;

        let rect = Rect {
            X: 0,
            Y: 0,
            Width: i32::try_from(width)
                .map_err(|_| AppError::invalid("图片宽度超出支持范围"))?,
            Height: i32::try_from(height)
                .map_err(|_| AppError::invalid("图片高度超出支持范围"))?,
        };
        let mut data = BitmapData::default();
        let lock_status = unsafe {
            GdipBitmapLockBits(
                bitmap.0,
                &rect,
                ImageLockModeRead.0 as u32,
                PIXEL_FORMAT_32BPP_ARGB,
                &mut data,
            )
        };
        if lock_status != GpOk || data.Scan0.is_null() {
            return Err(AppError::new(
                "IMAGE_ERROR",
                format!("锁定图片像素失败 (status={})", lock_status.0),
            ));
        }
        let lock_guard = BitmapLockGuard {
            bitmap: &bitmap,
            data,
        };

        let row_bytes = (width as usize)
            .checked_mul(4)
            .ok_or_else(|| AppError::invalid("图片尺寸过大"))?;
        let total_bytes = row_bytes
            .checked_mul(height as usize)
            .ok_or_else(|| AppError::invalid("图片尺寸过大"))?;
        let mut out = Vec::new();
        out.try_reserve_exact(total_bytes)
            .map_err(|e| AppError::new("IMAGE_ERROR", format!("分配图片像素内存失败: {e}")))?;
        out.resize(total_bytes, 0);

        let stride = lock_guard.data.Stride as isize;
        let base = lock_guard.data.Scan0.cast::<u8>();
        unsafe {
            for y in 0..height as usize {
                let src = base.offset(y as isize * stride);
                let dst = out.as_mut_ptr().add(y * row_bytes);
                ptr::copy_nonoverlapping(src, dst, row_bytes);
            }
        }
        drop(lock_guard);
        Ok((width, height, out))
    }

    fn dib_to_bmp_file(dib: &[u8]) -> Result<Vec<u8>> {
        if dib.len() < 40 {
            return Err(AppError::invalid("剪贴板 DIB 数据不完整"));
        }
        let header_size = u32::from_le_bytes(dib[0..4].try_into().unwrap()) as usize;
        if header_size < 40 || header_size > dib.len() {
            return Err(AppError::invalid("剪贴板 DIB 头部大小无效"));
        }
        let raw_w = i32::from_le_bytes(dib[4..8].try_into().unwrap()).unsigned_abs();
        let raw_h = i32::from_le_bytes(dib[8..12].try_into().unwrap()).unsigned_abs();
        validate_dimensions(Some(raw_w), Some(raw_h))?;

        let bit_count = u16::from_le_bytes(dib[14..16].try_into().unwrap());
        let compression = u32::from_le_bytes(dib[16..20].try_into().unwrap());
        let clr_used = u32::from_le_bytes(dib[32..36].try_into().unwrap()) as usize;
        let palette_entries = if clr_used > 0 {
            clr_used
        } else if bit_count <= 8 {
            1usize << bit_count
        } else {
            0
        };
        let extra_masks = if header_size == 40 && compression == 3 {
            12usize
        } else if header_size == 40 && compression == 6 {
            16usize
        } else {
            0
        };
        let pixel_offset = 14usize
            .checked_add(header_size)
            .and_then(|v| v.checked_add(extra_masks))
            .and_then(|v| v.checked_add(palette_entries.saturating_mul(4)))
            .ok_or_else(|| AppError::invalid("DIB 偏移计算溢出"))?;
        let file_size = 14usize
            .checked_add(dib.len())
            .ok_or_else(|| AppError::invalid("DIB 数据过大"))?;
        let mut bmp = Vec::new();
        bmp.try_reserve_exact(file_size)
            .map_err(|e| AppError::new("IMAGE_ERROR", format!("分配 BMP 缓冲失败: {e}")))?;
        bmp.extend_from_slice(b"BM");
        bmp.extend_from_slice(&(file_size.min(u32::MAX as usize) as u32).to_le_bytes());
        bmp.extend_from_slice(&0u32.to_le_bytes());
        bmp.extend_from_slice(&(pixel_offset.min(file_size) as u32).to_le_bytes());
        bmp.extend_from_slice(dib);
        Ok(bmp)
    }

    fn build_dib_24bpp(width: u32, height: u32, bgra: &[u8]) -> Result<Vec<u8>> {
        validate_dimensions(Some(width), Some(height))?;
        let row_unpadded = (width as usize)
            .checked_mul(3)
            .ok_or_else(|| AppError::invalid("图片宽度过大"))?;
        let row_stride = (row_unpadded + 3) & !3;
        let image_bytes = row_stride
            .checked_mul(height as usize)
            .ok_or_else(|| AppError::invalid("图片尺寸过大"))?;
        let header_size = std::mem::size_of::<BITMAPINFOHEADER>();
        let total = header_size
            .checked_add(image_bytes)
            .ok_or_else(|| AppError::invalid("图片 DIB 体积过大"))?;
        let mut dib = Vec::new();
        dib.try_reserve_exact(total)
            .map_err(|e| AppError::new("IMAGE_ERROR", format!("分配剪贴板 DIB 内存失败: {e}")))?;
        dib.resize(total, 0);

        let header = BITMAPINFOHEADER {
            biSize: header_size as u32,
            biWidth: i32::try_from(width).map_err(|_| AppError::invalid("图片宽度超出范围"))?,
            biHeight: i32::try_from(height).map_err(|_| AppError::invalid("图片高度超出范围"))?,
            biPlanes: 1,
            biBitCount: 24,
            biCompression: BI_RGB.0,
            biSizeImage: u32::try_from(image_bytes)
                .map_err(|_| AppError::invalid("图片 DIB 体积超出范围"))?,
            ..Default::default()
        };
        unsafe {
            ptr::copy_nonoverlapping(
                (&header as *const BITMAPINFOHEADER).cast::<u8>(),
                dib.as_mut_ptr(),
                header_size,
            );
        }
        let src_row_bytes = width as usize * 4;
        for y in 0..height as usize {
            let src_row = &bgra[y * src_row_bytes..(y + 1) * src_row_bytes];
            let dst_y = (height as usize - 1) - y;
            let dst_row = &mut dib[header_size + dst_y * row_stride..header_size + (dst_y + 1) * row_stride];
            for x in 0..width as usize {
                let b = u16::from(src_row[x * 4]);
                let g = u16::from(src_row[x * 4 + 1]);
                let r = u16::from(src_row[x * 4 + 2]);
                let a = u16::from(src_row[x * 4 + 3]);
                let inv = 255 - a;
                dst_row[x * 3] = ((b * a + 255 * inv) / 255) as u8;
                dst_row[x * 3 + 1] = ((g * a + 255 * inv) / 255) as u8;
                dst_row[x * 3 + 2] = ((r * a + 255 * inv) / 255) as u8;
            }
        }
        Ok(dib)
    }

    fn read_hdrop_paths() -> Result<Vec<PathBuf>> {
        let handle = unsafe { GetClipboardData(u32::from(CF_HDROP)) };
        if handle.is_null() {
            return Err(win_error("CLIPBOARD_ERROR", "GetClipboardData(CF_HDROP)"));
        }
        let hdrop = HDROP(handle as *mut c_void);
        let count = unsafe { DragQueryFileW(hdrop, u32::MAX, None) };
        let mut paths = Vec::new();
        for i in 0..count {
            let len = unsafe { DragQueryFileW(hdrop, i, None) };
            if len == 0 {
                continue;
            }
            let mut buf = vec![0u16; len as usize + 1];
            let written = unsafe { DragQueryFileW(hdrop, i, Some(&mut buf)) };
            if written > 0 {
                let s = String::from_utf16_lossy(&buf[..written as usize]);
                paths.push(PathBuf::from(s));
            }
        }
        Ok(paths)
    }

    fn read_emf_bytes() -> Result<Vec<u8>> {
        let handle = unsafe { GetClipboardData(u32::from(CF_ENHMETAFILE)) };
        if handle.is_null() {
            return Err(win_error("CLIPBOARD_ERROR", "GetClipboardData(CF_ENHMETAFILE)"));
        }
        let hemf = HENHMETAFILE(handle as *mut c_void);
        let size = unsafe { GetEnhMetaFileBits(hemf, None) } as usize;
        if size == 0 {
            return Err(AppError::new("CLIPBOARD_ERROR", "剪贴板 EMF 元文件为空"));
        }
        if size > MAX_CLIPBOARD_RAW_BYTES {
            return Err(AppError::invalid("剪贴板 EMF 矢量图体积超出上限"));
        }
        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(size)
            .map_err(|e| AppError::new("CLIPBOARD_ERROR", format!("分配 EMF 缓冲失败: {e}")))?;
        bytes.resize(size, 0);
        let copied = unsafe { GetEnhMetaFileBits(hemf, Some(&mut bytes)) } as usize;
        if copied == 0 {
            return Err(AppError::new("CLIPBOARD_ERROR", "读取剪贴板 EMF 数据失败"));
        }
        bytes.truncate(copied);
        Ok(bytes)
    }

    pub fn capture_images() -> Result<Vec<CapturedImage>> {
        capture_images_with_rtf(true)
    }

    pub fn capture_pure_images() -> Result<Vec<CapturedImage>> {
        capture_images_with_rtf(false)
    }

    fn capture_images_with_rtf(allow_rtf: bool) -> Result<Vec<CapturedImage>> {
        let png_fmt = register("PNG").ok();
        let jfif_fmt = register("JFIF").ok();
        let jpeg_fmt = register("image/jpeg").ok();
        let rtf_fmt = allow_rtf.then(|| register(RTF_FORMAT).ok()).flatten();

        enum RawClipboardPayload {
            Encoded(Vec<u8>),
            Dib(Vec<u8>),
            Emf(Vec<u8>),
            Files(Vec<PathBuf>),
            Rtf(Vec<u8>),
        }

        let payload = with_clipboard(ptr::null_mut(), || {
            if let Some(fmt) = png_fmt {
                if unsafe { IsClipboardFormatAvailable(fmt) } != 0 {
                    if let Ok(bytes) = read_clipboard_bytes(fmt, PARALLEL_IMAGE_LIMIT) {
                        return Ok(RawClipboardPayload::Encoded(bytes));
                    }
                }
            }
            for fmt in [jfif_fmt, jpeg_fmt].into_iter().flatten() {
                if unsafe { IsClipboardFormatAvailable(fmt) } != 0 {
                    if let Ok(bytes) = read_clipboard_bytes(fmt, PARALLEL_IMAGE_LIMIT) {
                        return Ok(RawClipboardPayload::Encoded(bytes));
                    }
                }
            }
            if unsafe { IsClipboardFormatAvailable(u32::from(CF_HDROP)) } != 0 {
                if let Ok(paths) = read_hdrop_paths() {
                    let image_paths: Vec<PathBuf> = paths
                        .into_iter()
                        .filter(|p| {
                            p.extension()
                                .and_then(|s| s.to_str())
                                .map(|s| {
                                    matches!(
                                        s.to_ascii_lowercase().as_str(),
                                        "png" | "jpg" | "jpeg" | "bmp" | "webp" | "gif"
                                    )
                                })
                                .unwrap_or(false)
                        })
                        .collect();
                    if !image_paths.is_empty() {
                        if image_paths.len() > MAX_BATCH_IMAGES {
                            return Err(AppError::invalid(format!(
                                "单次最多粘贴 {MAX_BATCH_IMAGES} 张图片，请分批粘贴"
                            )));
                        }
                        return Ok(RawClipboardPayload::Files(image_paths));
                    }
                }
            }
            if unsafe { IsClipboardFormatAvailable(u32::from(CF_DIBV5)) } != 0 {
                if let Ok(bytes) = read_clipboard_bytes(u32::from(CF_DIBV5), MAX_CLIPBOARD_RAW_BYTES) {
                    return Ok(RawClipboardPayload::Dib(bytes));
                }
            }
            if unsafe { IsClipboardFormatAvailable(u32::from(CF_DIB)) } != 0 {
                if let Ok(bytes) = read_clipboard_bytes(u32::from(CF_DIB), MAX_CLIPBOARD_RAW_BYTES) {
                    return Ok(RawClipboardPayload::Dib(bytes));
                }
            }
            if unsafe { IsClipboardFormatAvailable(u32::from(CF_ENHMETAFILE)) } != 0 {
                if let Ok(bytes) = read_emf_bytes() {
                    return Ok(RawClipboardPayload::Emf(bytes));
                }
            }
            if let Some(fmt) = rtf_fmt {
                if unsafe { IsClipboardFormatAvailable(fmt) } != 0 {
                    if let Ok(mut bytes) = read_clipboard_bytes(fmt, MAX_CLIPBOARD_RAW_BYTES) {
                        rtf::trim_clipboard_padding(&mut bytes);
                        return Ok(RawClipboardPayload::Rtf(bytes));
                    }
                }
            }
            Err(AppError::new(
                "CLIPBOARD_NO_IMAGE",
                "剪贴板中没有可用的图片（请先截图、在 WPS/画图复制图片，或在资源管理器复制图片文件）",
            ))
        })?;

        match payload {
            RawClipboardPayload::Encoded(bytes) => Ok(vec![normalize_image_bytes(bytes)?]),
            RawClipboardPayload::Dib(dib) => {
                let bmp = dib_to_bmp_file(&dib)?;
                let (width, height, bgra) = decode_to_bgra(&bmp)?;
                let png = pictures::encode_bgra_png(width, height, &bgra, true)
                    .ok_or_else(|| AppError::new("IMAGE_ERROR", "编码剪贴板图片为 PNG 失败"))?;
                if png.len() > PARALLEL_IMAGE_LIMIT {
                    return Err(AppError::invalid(format!(
                        "剪贴板图片编码后超过 {} MB 上限",
                        PARALLEL_IMAGE_LIMIT / (1024 * 1024)
                    )));
                }
                Ok(vec![CapturedImage {
                    mime: "image/png".into(),
                    width: Some(width),
                    height: Some(height),
                    data: png,
                }])
            }
            RawClipboardPayload::Emf(emf) => {
                let (width, height, png) = pictures::rasterize_emf_bytes(&emf)
                    .ok_or_else(|| AppError::new("IMAGE_ERROR", "无法栅格化剪贴板 EMF 矢量图"))?;
                if png.len() > PARALLEL_IMAGE_LIMIT {
                    return Err(AppError::invalid("EMF 栅格化后超出单图大小上限"));
                }
                Ok(vec![CapturedImage {
                    mime: "image/png".into(),
                    width: Some(width),
                    height: Some(height),
                    data: png,
                }])
            }
            RawClipboardPayload::Files(paths) => {
                let mut out = Vec::with_capacity(paths.len());
                for path in paths {
                    out.push(load_image_file(&path)?);
                }
                Ok(out)
            }
            RawClipboardPayload::Rtf(rtf_bytes) => {
                let extracted = rtf::extract_pictures(&rtf_bytes);
                if extracted.is_empty() {
                    return Err(AppError::new(
                        "CLIPBOARD_NO_IMAGE",
                        "剪贴板中的 RTF 内容未包含可提取的图片",
                    ));
                }
                let mut out = Vec::with_capacity(extracted.len().min(MAX_BATCH_IMAGES));
                for pic in extracted.into_iter().take(MAX_BATCH_IMAGES) {
                    validate_dimensions(pic.width, pic.height)?;
                    if pic.data.len() > PARALLEL_IMAGE_LIMIT {
                        return Err(AppError::invalid(format!(
                            "提取的图片超过 {} MB 上限",
                            PARALLEL_IMAGE_LIMIT / (1024 * 1024)
                        )));
                    }
                    out.push(CapturedImage {
                        mime: pic.mime,
                        width: pic.width,
                        height: pic.height,
                        data: pic.data,
                    });
                }
                Ok(out)
            }
        }
    }

    pub fn publish_image(owner: HWND, mime: &str, bytes: &[u8]) -> Result<()> {
        if owner.is_null() {
            return Err(AppError::new("CLIPBOARD_ERROR", "复制图片需要有效窗口句柄"));
        }
        let png_fmt = register("PNG")?;
        let decoded = decode_to_bgra(bytes).ok();
        let png_bytes: Option<Vec<u8>> = if mime == "image/png" {
            Some(bytes.to_vec())
        } else if let Some((w, h, ref bgra)) = decoded {
            pictures::encode_bgra_png(w, h, bgra, true)
        } else {
            None
        };
        let dib_bytes: Option<Vec<u8>> = if let Some((w, h, ref bgra)) = decoded {
            build_dib_24bpp(w, h, bgra).ok()
        } else {
            None
        };

        if png_bytes.is_none() && dib_bytes.is_none() {
            return Err(AppError::new(
                "CLIPBOARD_ERROR",
                "当前图片格式无法解码写入 Windows 剪贴板",
            ));
        }

        // OwnedGlobal automatically calls GlobalFree on drop if any later step fails before transfer.
        let mut png_handle = png_bytes.as_deref().map(OwnedGlobal::from_bytes).transpose()?;
        let mut dib_handle = dib_bytes.as_deref().map(OwnedGlobal::from_bytes).transpose()?;

        with_clipboard(owner, || {
            if unsafe { EmptyClipboard() } == 0 {
                return Err(win_error("CLIPBOARD_ERROR", "EmptyClipboard"));
            }
            if let Some(owned) = png_handle.take() {
                if unsafe { SetClipboardData(png_fmt, owned.as_raw()) }.is_null() {
                    png_handle = Some(owned);
                    return Err(win_error("CLIPBOARD_ERROR", "SetClipboardData(PNG)"));
                }
                owned.release_ownership();
            }
            if let Some(owned) = dib_handle.take() {
                if unsafe { SetClipboardData(u32::from(CF_DIB), owned.as_raw()) }.is_null() {
                    dib_handle = Some(owned);
                    return Err(win_error("CLIPBOARD_ERROR", "SetClipboardData(CF_DIB)"));
                }
                owned.release_ownership();
            }
            Ok(())
        })?;
        super::super::mark_self_write();
        Ok(())
    }
}

#[cfg(windows)]
pub use windows_img::{capture_images, capture_pure_images, publish_image};

#[cfg(not(windows))]
pub fn capture_pure_images() -> Result<Vec<CapturedImage>> {
    capture_images()
}

#[cfg(not(windows))]
pub fn capture_images() -> Result<Vec<CapturedImage>> {
    Err(AppError::new(
        "CLIPBOARD_UNAVAILABLE",
        "Native image clipboard is available on Windows",
    ))
}

#[cfg(not(windows))]
pub fn publish_image(_owner: *mut std::ffi::c_void, _mime: &str, _bytes: &[u8]) -> Result<()> {
    Err(AppError::new(
        "CLIPBOARD_UNAVAILABLE",
        "Native image clipboard is available on Windows",
    ))
}
