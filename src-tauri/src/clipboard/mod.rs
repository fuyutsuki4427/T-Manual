pub mod image;

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

static SELF_WRITE_SEQUENCE: AtomicU32 = AtomicU32::new(0);
static HAS_SELF_WRITE: AtomicBool = AtomicBool::new(false);

#[cfg(windows)]
pub fn clipboard_sequence_number() -> u32 {
    unsafe { windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber() }
}

#[cfg(not(windows))]
pub fn clipboard_sequence_number() -> u32 {
    0
}

pub fn mark_self_write() {
    SELF_WRITE_SEQUENCE.store(clipboard_sequence_number(), Ordering::Release);
    HAS_SELF_WRITE.store(true, Ordering::Release);
}

pub fn is_self_write(seq: u32) -> bool {
    HAS_SELF_WRITE.load(Ordering::Acquire) && SELF_WRITE_SEQUENCE.load(Ordering::Acquire) == seq
}

pub const RTF_FORMAT: &str = "Rich Text Format";
pub const HTML_FORMAT: &str = "HTML Format";

pub struct ClipboardCapture {
    pub rtf: Vec<u8>,
    pub html: Option<Vec<u8>>,
    pub warnings: Vec<String>,
}

#[cfg(windows)]
mod windows {
    use super::{ClipboardCapture, HTML_FORMAT, RTF_FORMAT};
    use crate::error::{AppError, Result};
    use crate::rtf::trim_clipboard_padding;
    use std::ptr;
    use std::time::Duration;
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
        // GlobalUnlock returns zero both on success at lock count zero and on error.
        unsafe {
            SetLastError(0);
            if GlobalUnlock(handle) == 0 && GetLastError() != 0 {
                return Err(win_error("CLIPBOARD_ERROR", "GlobalUnlock"));
            }
        }
        Ok(())
    }

    fn read(format: u32) -> Result<Vec<u8>> {
        let handle = unsafe { GetClipboardData(format) };
        if handle.is_null() {
            return Err(win_error("CLIPBOARD_ERROR", "GetClipboardData"));
        }
        let size = unsafe { GlobalSize(handle) };
        if size == 0 {
            return Err(win_error("CLIPBOARD_ERROR", "GlobalSize"));
        }
        if size > isize::MAX as usize {
            return Err(AppError::new("CLIPBOARD_ERROR", "Clipboard block exceeds the addressable size"));
        }
        let source = unsafe { GlobalLock(handle) };
        if source.is_null() {
            return Err(win_error("CLIPBOARD_ERROR", "GlobalLock"));
        }
        let mut bytes = Vec::new();
        let result = bytes.try_reserve_exact(size).map_err(|error| {
            AppError::new("CLIPBOARD_ERROR", format!("Cannot allocate clipboard buffer: {error}"))
        }).map(|()| {
            // The clipboard remains open and the memory handle stays locked during the copy.
            unsafe { bytes.extend_from_slice(std::slice::from_raw_parts(source.cast(), size)) };
            bytes
        });
        finish(result, unlock(handle))
    }

    pub fn read_plain_text() -> Result<String> {
        const CF_UNICODETEXT: u32 = 13;
        with_clipboard(ptr::null_mut(), || {
            if unsafe { IsClipboardFormatAvailable(CF_UNICODETEXT) } == 0 {
                return Err(AppError::new("CLIPBOARD_NO_TEXT", "剪贴板中没有可读取的文本内容"));
            }
            let bytes = read(CF_UNICODETEXT)?;
            let wide: Vec<u16> = bytes.chunks_exact(2)
                .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
                .take_while(|&unit| unit != 0)
                .collect();
            let decoded = String::from_utf16_lossy(&wide);
            let text = decoded.strip_prefix('\u{FEFF}').unwrap_or(&decoded);
            if text.trim().is_empty() {
                return Err(AppError::new("CLIPBOARD_NO_TEXT", "剪贴板文本为空"));
            }
            Ok(text.to_owned())
        })
    }

    pub fn capture() -> Result<ClipboardCapture> {
        let rtf_format = register(RTF_FORMAT)?;
        let html_format = register(HTML_FORMAT);
        with_clipboard(ptr::null_mut(), || {
            if unsafe { IsClipboardFormatAvailable(rtf_format) } == 0 {
                return Err(AppError::new("CLIPBOARD_NO_RTF", "The clipboard has no Rich Text Format"));
            }
            let mut rtf = read(rtf_format)?;
            trim_clipboard_padding(&mut rtf);
            let mut warnings = Vec::new();
            let html = match html_format {
                Ok(id) if unsafe { IsClipboardFormatAvailable(id) } == 0 => None,
                Ok(id) => match read(id) {
                    Ok(bytes) => Some(bytes),
                    Err(error) => {
                        warnings.push(format!("Could not read HTML Format: {}", error.message));
                        None
                    }
                },
                Err(error) => {
                    warnings.push(format!("Could not register HTML Format: {}", error.message));
                    None
                }
            };
            Ok(ClipboardCapture { rtf, html, warnings })
        })
    }

    pub fn publish(owner: HWND, rtf: &[u8]) -> Result<()> {
        if owner.is_null() {
            return Err(AppError::new("CLIPBOARD_ERROR", "Publishing RTF requires a window handle"));
        }
        let format = register(RTF_FORMAT)?;
        let size = rtf.len().checked_add(1)
            .ok_or_else(|| AppError::new("CLIPBOARD_ERROR", "RTF clipboard buffer is too large"))?;
        let handle = unsafe { GlobalAlloc(GMEM_MOVEABLE, size) };
        if handle.is_null() {
            return Err(win_error("CLIPBOARD_ERROR", "GlobalAlloc"));
        }
        let mut transferred = false;
        let result = (|| {
            let target = unsafe { GlobalLock(handle) }.cast::<u8>();
            if target.is_null() {
                return Err(win_error("CLIPBOARD_ERROR", "GlobalLock"));
            }
            unsafe {
                ptr::copy_nonoverlapping(rtf.as_ptr(), target, rtf.len());
                target.add(rtf.len()).write(0);
            }
            unlock(handle)?;
            with_clipboard(owner, || {
                if unsafe { EmptyClipboard() } == 0 {
                    return Err(win_error("CLIPBOARD_ERROR", "EmptyClipboard"));
                }
                if unsafe { SetClipboardData(format, handle) }.is_null() {
                    return Err(win_error("CLIPBOARD_ERROR", "SetClipboardData"));
                }
                transferred = true;
                Ok(())
            })
        })();
        if !transferred && !unsafe { GlobalFree(handle) }.is_null() {
            return finish(result, Err(win_error("CLIPBOARD_ERROR", "GlobalFree")));
        }
        if result.is_ok() {
            super::mark_self_write();
        }
        result
    }
}

#[cfg(windows)]
pub use windows::{capture, publish, read_plain_text};

#[cfg(not(windows))]
mod unsupported {
    use super::ClipboardCapture;
    use crate::error::{AppError, Result};

    fn unavailable() -> AppError {
        AppError::new("CLIPBOARD_UNAVAILABLE", "The RTF clipboard is available on Windows")
    }

    pub fn read_plain_text() -> Result<String> {
        Err(AppError::new("UNSUPPORTED_PLATFORM", "Plain-text clipboard read is only supported on Windows"))
    }

    pub fn capture() -> Result<ClipboardCapture> {
        Err(unavailable())
    }

    pub fn publish(_: *mut std::ffi::c_void, _: &[u8]) -> Result<()> {
        Err(unavailable())
    }
}

#[cfg(not(windows))]
pub use unsupported::{capture, publish, read_plain_text};
