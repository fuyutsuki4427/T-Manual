use crate::error::{AppError, Result};
use crate::models::{validate_layout_columns, WordPageLayout};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum ExportFormat {
    Docx,
    Doc,
    Rtf,
}

impl ExportFormat {
    pub fn from_path(path: &Path) -> Result<Self> {
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .map(|s| s.to_ascii_lowercase());
        match ext.as_deref() {
            Some("docx") => Ok(Self::Docx),
            Some("doc") => Ok(Self::Doc),
            Some("rtf") => Ok(Self::Rtf),
            _ => Err(AppError::invalid("仅支持导出为 .docx、.doc 或 .rtf 格式")),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Docx => "docx",
            Self::Doc => "doc",
            Self::Rtf => "rtf",
        }
    }
}

#[derive(Debug, Clone)]
pub struct WordExportOutcome {
    pub path: String,
    pub format: &'static str,
    pub bytes_len: u64,
    pub engine: Option<&'static str>,
}

#[derive(Debug, Clone)]
pub struct QuickOpenOutcome {
    pub path: String,
    pub format: &'static str,
    pub bytes_len: u64,
    pub engine: Option<&'static str>,
    pub cleaned_temp_count: usize,
    pub kept_open_temp_count: usize,
    pub extra_warnings: Vec<String>,
}

fn normalize_target_path(target_path: &Path) -> Result<PathBuf> {
    if target_path.as_os_str().is_empty() {
        return Err(AppError::invalid("导出路径不能为空"));
    }
    let abs = if target_path.is_absolute() {
        target_path.to_path_buf()
    } else {
        std::env::current_dir()?.join(target_path)
    };
    let s = abs.to_string_lossy();
    let cleaned = if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{rest}"))
    } else if let Some(rest) = s.strip_prefix(r"\\?\") {
        PathBuf::from(rest)
    } else {
        abs
    };
    if let Some(parent) = cleaned.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }
    Ok(cleaned)
}

#[derive(Clone, Copy)]
pub struct ExportChapter<'a> {
    pub rtf: &'a [u8],
    pub layout_columns: u8,
}

pub fn export_rtf_with_layout(
    chapter: ExportChapter<'_>,
    target_path: &Path,
    layout: &WordPageLayout,
) -> Result<WordExportOutcome> {
    export_merged_rtfs(&[chapter], target_path, layout)
}

pub fn export_merged_rtfs(
    chapters: &[ExportChapter<'_>],
    target_path: &Path,
    layout: &WordPageLayout,
) -> Result<WordExportOutcome> {
    let [first, ..] = chapters else {
        return Err(AppError::invalid("没有可导出的章节内容"));
    };
    let format = ExportFormat::from_path(target_path)?;
    validate_assembly_format(format, chapters.len())?;
    layout.validate()?;
    for chapter in chapters {
        validate_layout_columns(i64::from(chapter.layout_columns))?;
    }
    let normalized = normalize_target_path(target_path)?;

    let mut outcome = crate::files::publish(&normalized, |temp| {
        if format == ExportFormat::Rtf {
            fs::write(temp, first.rtf)?;
            return Ok(WordExportOutcome {
                path: normalized.to_string_lossy().into_owned(),
                format: format.as_str(),
                bytes_len: first.rtf.len() as u64,
                engine: None,
            });
        }
        let outcome = export_via_office_com(chapters, temp, format, layout)?;
        if format == ExportFormat::Docx {
            verify_docx(temp)?;
        }
        Ok(outcome)
    })?;
    outcome.path = normalized.to_string_lossy().into_owned();
    Ok(outcome)
}

fn verify_docx(path: &Path) -> Result<()> {
    let mut archive = zip::ZipArchive::new(fs::File::open(path)?)
        .map_err(|_| AppError::new("WORD_EXPORT_ERROR", "生成的 DOCX 结构无效。"))?;
    let mut document = archive.by_name("word/document.xml")
        .map_err(|_| AppError::new("WORD_EXPORT_ERROR", "生成的 DOCX 缺少正文。"))?;
    if std::io::copy(&mut document, &mut std::io::sink())? == 0 {
        return Err(AppError::new("WORD_EXPORT_ERROR", "生成的 DOCX 正文为空。"));
    }
    Ok(())
}

pub(crate) fn validate_assembly_format(format: ExportFormat, chapter_count: usize) -> Result<()> {
    if format == ExportFormat::Rtf && chapter_count > 1 {
        return Err(AppError::invalid(
            "多章节组装导出请选择 .docx 或 .doc 格式，以便由本机 WPS/Word 融合各章字体与排版样式",
        ));
    }
    Ok(())
}

static QUICK_OPEN_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static QUICK_OPEN_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
const QUICK_OPEN_LAUNCH_GRACE: std::time::Duration = std::time::Duration::from_secs(10);

fn quick_open_temp_dir() -> PathBuf {
    std::env::temp_dir().join("t-manual-quick-open")
}

fn sanitize_quick_open_title(title: &str) -> String {
    let mut out = String::new();
    for ch in title.trim().chars() {
        if matches!(ch, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || ch.is_control() {
            out.push('_');
        } else {
            out.push(ch);
        }
        if out.chars().count() >= 40 {
            break;
        }
    }
    let cleaned = out
        .trim()
        .trim_start_matches(['~', '$', '.'])
        .trim_end_matches(['.', ' '])
        .to_string();
    if cleaned.is_empty() {
        "章节预览".to_string()
    } else {
        cleaned
    }
}

/// Strictly matches only app-generated preview stems ending with `[tm<pid>-<seq>-<hex8>]`,
/// so user-saved copies like `章节A [tm100-1-a1b2c3d4] - 副本.docx` are never deleted.
fn extract_quick_open_token_from_stem(stem: &str) -> Option<&str> {
    if !stem.ends_with(']') {
        return None;
    }
    let start = stem.rfind("[tm")?;
    let token = &stem[start..];
    let inner = &token[3..token.len() - 1];
    let mut parts = inner.split('-');
    let pid = parts.next()?;
    let seq = parts.next()?;
    let nonce = parts.next()?;
    if parts.next().is_some() {
        return None;
    }
    if !pid.is_empty()
        && !seq.is_empty()
        && nonce.len() == 8
        && pid.bytes().all(|b| b.is_ascii_digit())
        && seq.bytes().all(|b| b.is_ascii_digit())
        && nonce.bytes().all(|b| b.is_ascii_hexdigit())
    {
        Some(token)
    } else {
        None
    }
}

fn is_office_lock_file_name(name: &str) -> bool {
    name.starts_with("~$") || name.starts_with(".~")
}

fn is_within_launch_grace(path: &Path, grace: std::time::Duration) -> bool {
    if grace.is_zero() {
        return false;
    }
    let Ok(meta) = fs::metadata(path) else {
        return false;
    };
    let Ok(modified) = meta.modified() else {
        return false;
    };
    match std::time::SystemTime::now().duration_since(modified) {
        Ok(elapsed) => elapsed < grace,
        Err(_) => true,
    }
}

#[cfg(windows)]
fn is_file_handle_locked(path: &Path) -> bool {
    use std::os::windows::fs::OpenOptionsExt;
    match fs::OpenOptions::new()
        .read(true)
        .write(true)
        .share_mode(0)
        .open(path)
    {
        Ok(_file) => false,
        Err(err) => {
            matches!(err.kind(), std::io::ErrorKind::PermissionDenied)
                || matches!(err.raw_os_error(), Some(5 | 32 | 33))
        }
    }
}

#[cfg(not(windows))]
fn is_file_handle_locked(_path: &Path) -> bool {
    false
}

pub(crate) fn cleanup_closed_quick_open_files_with_grace(
    dir: &Path,
    exclude_path: Option<&Path>,
    grace: std::time::Duration,
) -> (usize, usize) {
    let Ok(entries) = fs::read_dir(dir) else {
        return (0, 0);
    };
    let mut lock_names = Vec::new();
    let mut candidates: Vec<(PathBuf, String)> = Vec::new();

    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|s| s.to_str()).map(str::to_owned) else {
            continue;
        };
        if is_office_lock_file_name(&name) {
            lock_names.push(name);
            continue;
        }
        if exclude_path.is_some_and(|ex| ex == path) {
            continue;
        }
        let ext_ok = path
            .extension()
            .and_then(|s| s.to_str())
            .map(|s| matches!(s.to_ascii_lowercase().as_str(), "docx" | "doc" | "rtf"))
            .unwrap_or(false);
        if !ext_ok {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        if let Some(token) = extract_quick_open_token_from_stem(stem).map(str::to_owned) {
            candidates.push((path, token));
        }
    }

    let mut cleaned = 0usize;
    let mut kept_open = 0usize;

    for (path, token) in candidates {
        let has_lock_sidecar = lock_names.iter().any(|lock| lock.contains(&token));
        if has_lock_sidecar || is_within_launch_grace(&path, grace) || is_file_handle_locked(&path) {
            kept_open += 1;
            continue;
        }
        match fs::remove_file(&path) {
            Ok(()) => cleaned += 1,
            Err(err)
                if matches!(err.kind(), std::io::ErrorKind::PermissionDenied)
                    || matches!(err.raw_os_error(), Some(5 | 32 | 33)) =>
            {
                kept_open += 1;
            }
            Err(_) => {
                // Leave untouched on unexpected I/O error without misreporting as open in Word.
            }
        }
    }

    (cleaned, kept_open)
}

#[cfg(windows)]
fn open_file_in_shell(path: &Path) -> Result<()> {
    use windows::core::{w, HSTRING, PCWSTR};
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let wide = HSTRING::from(path.as_os_str());
    let ret = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(wide.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    if (ret.0 as isize) <= 32 {
        return Err(AppError::new(
            "WORD_OPEN_ERROR",
            format!("无法调用系统关联程序打开 Word 临时文件（ShellExecute 错误码 {}）", ret.0 as isize),
        ));
    }
    Ok(())
}

#[cfg(not(windows))]
fn open_file_in_shell(_path: &Path) -> Result<()> {
    Err(AppError::new(
        "WORD_OPEN_UNAVAILABLE",
        "快速以 Word 打开仅支持 Windows 环境",
    ))
}

fn quick_open_nonce() -> u32 {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    ((nanos ^ (nanos >> 32)) as u32) ^ (std::process::id().wrapping_mul(0x9e37_79b9))
}

pub fn quick_open_rtf_with_layout(
    chapter: ExportChapter<'_>,
    title_hint: &str,
    workspace_prefix: &str,
    layout: &WordPageLayout,
) -> Result<QuickOpenOutcome> {
    let _guard = QUICK_OPEN_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let dir = quick_open_temp_dir();
    fs::create_dir_all(&dir)?;

    let (cleaned_temp_count, kept_open_temp_count) =
        cleanup_closed_quick_open_files_with_grace(&dir, None, QUICK_OPEN_LAUNCH_GRACE);

    let safe_title = sanitize_quick_open_title(title_hint);
    let pid = std::process::id();
    let seq = QUICK_OPEN_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
    let nonce = quick_open_nonce();
    let base_name = format!("{workspace_prefix}_{safe_title} [tm{pid}-{seq}-{nonce:08x}]");
    let docx_path = dir.join(format!("{base_name}.docx"));

    let mut extra_warnings = Vec::new();
    let outcome = match export_rtf_with_layout(chapter, &docx_path, layout) {
        Ok(outcome) => outcome,
        Err(err) if err.code == "WORD_EXPORT_UNAVAILABLE" => {
            let rtf_path = dir.join(format!("{base_name}.rtf"));
            extra_warnings.push("未检测到本机 WPS/Word COM 服务，已改用临时 RTF 文件调用默认程序打开".into());
            export_rtf_with_layout(chapter, &rtf_path, layout)?
        }
        Err(err) => return Err(err),
    };

    let open_path = PathBuf::from(&outcome.path);
    if let Err(err) = open_file_in_shell(&open_path) {
        let _ = fs::remove_file(&open_path);
        return Err(err);
    }

    Ok(QuickOpenOutcome {
        path: outcome.path,
        format: outcome.format,
        bytes_len: outcome.bytes_len,
        engine: outcome.engine,
        cleaned_temp_count,
        kept_open_temp_count,
        extra_warnings,
    })
}

#[cfg(windows)]
fn export_via_office_com(
    chapters: &[ExportChapter<'_>],
    target_path: &Path,
    format: ExportFormat,
    layout: &WordPageLayout,
) -> Result<WordExportOutcome> {
    windows_com::convert_rtfs_to_word(chapters, target_path, format, layout)
}

#[cfg(not(windows))]
fn export_via_office_com(
    _chapters: &[ExportChapter<'_>],
    _target_path: &Path,
    _format: ExportFormat,
    _layout: &WordPageLayout,
) -> Result<WordExportOutcome> {
    Err(AppError::new(
        "WORD_EXPORT_UNAVAILABLE",
        "当前系统不支持调用 WPS/Word COM 转换 .docx，请选择导出为 .rtf 格式",
    ))
}

#[cfg(windows)]
mod windows_com {
    use super::{ExportChapter, ExportFormat, WordPageLayout, WordExportOutcome};
    use crate::error::{AppError, Result};
    use crate::models::{WordPageOrientation, WordSectionBreakMode};
    use std::fs;
    use std::io::{ErrorKind, Write};
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU64, Ordering};
    use windows::core::{BSTR, GUID, HSTRING, PCWSTR};
    use windows::Win32::Foundation::{DISP_E_EXCEPTION, DISP_E_UNKNOWNNAME, RPC_E_CHANGED_MODE};
    use windows::Win32::System::Com::{
        CLSIDFromProgID, CLSCTX_LOCAL_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance,
        CoInitializeEx, CoUninitialize, DISPATCH_FLAGS, DISPATCH_METHOD, DISPATCH_PROPERTYGET,
        DISPATCH_PROPERTYPUT, DISPPARAMS, EXCEPINFO, IDispatch,
    };
    use windows::Win32::System::Ole::DISPID_PROPERTYPUT;
    use windows::Win32::System::Variant::VARIANT;

    static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

    const WD_ALERTS_NONE: i32 = 0;
    const WD_DO_NOT_SAVE_CHANGES: i32 = 0;
    const WD_COLLAPSE_END: i32 = 0;
    const WD_SECTION_BREAK_CONTINUOUS: i32 = 3;
    const WD_SECTION_BREAK_NEXT_PAGE: i32 = 2;
    const WD_ORIENT_PORTRAIT: i32 = 0;
    const WD_ORIENT_LANDSCAPE: i32 = 1;
    const WD_GUTTER_POS_LEFT: i32 = 0;
    const WD_FORMAT_DOCUMENT_97: i32 = 0;
    const WD_FORMAT_XML_DOCUMENT: i32 = 12;

    struct TempRtfFile(PathBuf);

    impl TempRtfFile {
        fn create(rtf: &[u8]) -> Result<Self> {
            let dir = std::env::temp_dir();
            let pid = std::process::id();
            for _ in 0..32 {
                let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
                let path = dir.join(format!("tmanual-word-export-{pid}-{seq}.rtf"));
                let mut file = match fs::File::create_new(&path) {
                    Ok(file) => file,
                    Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
                    Err(error) => return Err(error.into()),
                };
                let temp = Self(path);
                let written = file.write_all(rtf);
                drop(file);
                written?;
                return Ok(temp);
            }
            Err(AppError::new("IO_ERROR", "无法创建临时 RTF 文件用于 Word 转换"))
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempRtfFile {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }

    struct ComGuard {
        should_uninit: bool,
    }

    impl ComGuard {
        fn init_sta() -> Result<Self> {
            let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
            if hr.is_ok() {
                Ok(Self { should_uninit: true })
            } else if hr == RPC_E_CHANGED_MODE {
                Ok(Self { should_uninit: false })
            } else {
                Err(AppError::new(
                    "WORD_EXPORT_ERROR",
                    format!("初始化 COM 环境失败: {hr:?}"),
                ))
            }
        }
    }

    impl Drop for ComGuard {
        fn drop(&mut self) {
            if self.should_uninit {
                unsafe { CoUninitialize() };
            }
        }
    }

    fn get_dispid(dispatch: &IDispatch, name: &str) -> std::result::Result<i32, windows::core::Error> {
        let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
        let ptr = PCWSTR(wide.as_ptr());
        let mut dispid = 0i32;
        unsafe {
            dispatch.GetIDsOfNames(&GUID::zeroed(), &ptr, 1, 0, &mut dispid)?;
        }
        Ok(dispid)
    }

    fn format_excep(action: &str, excep: &EXCEPINFO, err: &windows::core::Error) -> AppError {
        let desc = excep.bstrDescription.to_string();
        let source = excep.bstrSource.to_string();
        if !desc.is_empty() {
            let prefix = if source.is_empty() {
                action.to_string()
            } else {
                format!("{action} ({source})")
            };
            AppError::new("WORD_EXPORT_ERROR", format!("{prefix}: {desc}"))
        } else {
            AppError::new("WORD_EXPORT_ERROR", format!("{action}: {err}"))
        }
    }

    fn invoke_raw(
        dispatch: &IDispatch,
        dispid: i32,
        action: &str,
        flags: DISPATCH_FLAGS,
        args_forward: &[VARIANT],
    ) -> Result<VARIANT> {
        // IDispatch::Invoke expects positional arguments in reverse order.
        let mut reversed: Vec<VARIANT> = args_forward.iter().rev().cloned().collect();
        let mut prop_put_id = DISPID_PROPERTYPUT;
        let params = DISPPARAMS {
            rgvarg: if reversed.is_empty() {
                std::ptr::null_mut()
            } else {
                reversed.as_mut_ptr()
            },
            rgdispidNamedArgs: if flags == DISPATCH_PROPERTYPUT {
                &mut prop_put_id
            } else {
                std::ptr::null_mut()
            },
            cArgs: reversed.len() as u32,
            cNamedArgs: if flags == DISPATCH_PROPERTYPUT { 1 } else { 0 },
        };
        let mut result = VARIANT::default();
        let mut excep = EXCEPINFO::default();
        let mut arg_err = 0u32;
        let call = unsafe {
            dispatch.Invoke(
                dispid,
                &GUID::zeroed(),
                0,
                flags,
                &params,
                Some(&mut result),
                Some(&mut excep),
                Some(&mut arg_err),
            )
        };
        match call {
            Ok(()) => Ok(result),
            Err(err) => {
                if err.code() == DISP_E_EXCEPTION {
                    Err(format_excep(action, &excep, &err))
                } else {
                    Err(AppError::new("WORD_EXPORT_ERROR", format!("{action}: {err}")))
                }
            }
        }
    }

    fn get_prop(dispatch: &IDispatch, name: &str) -> Result<VARIANT> {
        let dispid = get_dispid(dispatch, name)
            .map_err(|e| AppError::new("WORD_EXPORT_ERROR", format!("读取属性 {name} 失败: {e}")))?;
        invoke_raw(dispatch, dispid, name, DISPATCH_PROPERTYGET, &[])
    }

    fn put_prop(dispatch: &IDispatch, name: &str, value: VARIANT) -> Result<()> {
        let dispid = get_dispid(dispatch, name)
            .map_err(|e| AppError::new("WORD_EXPORT_ERROR", format!("设置属性 {name} 失败: {e}")))?;
        let _ = invoke_raw(dispatch, dispid, name, DISPATCH_PROPERTYPUT, &[value])?;
        Ok(())
    }

    fn call_method(dispatch: &IDispatch, name: &str, args: &[VARIANT]) -> Result<VARIANT> {
        let dispid = get_dispid(dispatch, name)
            .map_err(|e| AppError::new("WORD_EXPORT_ERROR", format!("调用方法 {name} 失败: {e}")))?;
        invoke_raw(dispatch, dispid, name, DISPATCH_METHOD, args)
    }

    fn variant_as_dispatch(variant: &VARIANT, context: &str) -> Result<IDispatch> {
        IDispatch::try_from(variant).map_err(|e| {
            AppError::new("WORD_EXPORT_ERROR", format!("{context} 未返回有效的 COM 对象: {e}"))
        })
    }

    fn variant_as_bool(variant: &VARIANT) -> Option<bool> {
        bool::try_from(variant).ok()
    }

    fn variant_as_i32(variant: &VARIANT) -> Option<i32> {
        i32::try_from(variant).ok()
    }

    fn bstr_variant(text: &str) -> VARIANT {
        VARIANT::from(BSTR::from(text))
    }

    fn create_word_app() -> Result<(IDispatch, &'static str)> {
        const PROG_IDS: [(&str, &str); 3] = [
            ("Kwps.Application", "WPS"),
            ("KWPS.Application", "WPS"),
            ("Word.Application", "Word"),
        ];
        let mut tried_clsids: Vec<GUID> = Vec::new();
        let mut failures: Vec<String> = Vec::new();

        for (prog_id, engine) in PROG_IDS {
            let hstr = HSTRING::from(prog_id);
            let clsid = match unsafe { CLSIDFromProgID(PCWSTR(hstr.as_ptr())) } {
                Ok(id) => id,
                Err(_) => continue,
            };
            if tried_clsids.contains(&clsid) {
                continue;
            }
            tried_clsids.push(clsid);
            match unsafe { CoCreateInstance::<_, IDispatch>(&clsid, None, CLSCTX_LOCAL_SERVER) } {
                Ok(app) => return Ok((app, engine)),
                Err(err) => failures.push(format!("{prog_id}: {err}")),
            }
        }

        let detail = if failures.is_empty() {
            String::new()
        } else {
            format!("（{}）", failures.join("; "))
        };
        Err(AppError::new(
            "WORD_EXPORT_UNAVAILABLE",
            format!(
                "未能调用本机 WPS 或 Word 进行 .docx 转换{detail}，请确认已安装 WPS/Word，或在保存类型中选择「RTF 富文本文档 (*.rtf)」直接无损导出"
            ),
        ))
    }

    struct DocGuard {
        doc: Option<IDispatch>,
    }

    impl DocGuard {
        fn new(doc: IDispatch) -> Self {
            Self { doc: Some(doc) }
        }

        fn dispatch(&self) -> &IDispatch {
            self.doc.as_ref().expect("document still open")
        }

        fn close(&mut self) {
            if let Some(doc) = self.doc.take() {
                let _ = call_method(&doc, "Close", &[VARIANT::from(WD_DO_NOT_SAVE_CHANGES)]);
            }
        }
    }

    impl Drop for DocGuard {
        fn drop(&mut self) {
            self.close();
        }
    }

    struct AppSession {
        app: IDispatch,
        docs: IDispatch,
        was_visible: bool,
        initial_doc_count: i32,
        prev_alerts: Option<i32>,
    }

    impl AppSession {
        fn start(app: IDispatch) -> Result<Self> {
            let was_visible = get_prop(&app, "Visible")
                .ok()
                .and_then(|v| variant_as_bool(&v))
                .unwrap_or(true);
            let prev_alerts = get_prop(&app, "DisplayAlerts")
                .ok()
                .and_then(|v| variant_as_i32(&v));
            let docs_var = get_prop(&app, "Documents")?;
            let docs = variant_as_dispatch(&docs_var, "Application.Documents")?;
            let initial_doc_count = get_prop(&docs, "Count")
                .ok()
                .and_then(|v| variant_as_i32(&v))
                .unwrap_or(1);

            if !was_visible {
                let _ = put_prop(&app, "Visible", VARIANT::from(false));
            }
            if prev_alerts.is_some() {
                let _ = put_prop(&app, "DisplayAlerts", VARIANT::from(WD_ALERTS_NONE));
            }

            Ok(Self {
                app,
                docs,
                was_visible,
                initial_doc_count,
                prev_alerts,
            })
        }

        fn open_rtf(&self, rtf_path: &Path) -> Result<DocGuard> {
            let path_str = rtf_path.to_string_lossy();
            // Documents.Open(FileName, ConfirmConversions, ReadOnly, AddToRecentFiles)
            let doc_var = call_method(
                &self.docs,
                "Open",
                &[
                    bstr_variant(&path_str),
                    VARIANT::from(false),
                    VARIANT::from(false),
                    VARIANT::from(false),
                ],
            )?;
            let doc = variant_as_dispatch(&doc_var, "Documents.Open")?;
            Ok(DocGuard::new(doc))
        }
    }

    impl Drop for AppSession {
        fn drop(&mut self) {
            let remaining = get_prop(&self.docs, "Count")
                .ok()
                .and_then(|v| variant_as_i32(&v))
                .unwrap_or(1);
            let hidden = get_prop(&self.app, "Visible").ok()
                .and_then(|value| variant_as_bool(&value)) == Some(false);
            if hidden && !self.was_visible && self.initial_doc_count == 0 && remaining == 0 {
                let _ = call_method(&self.app, "Quit", &[VARIANT::from(WD_DO_NOT_SAVE_CHANGES)]);
            } else if let Some(alerts) = self.prev_alerts {
                let _ = put_prop(&self.app, "DisplayAlerts", VARIANT::from(alerts));
            }
        }
    }

    fn save_document(doc: &IDispatch, target_path: &Path, wd_format: i32) -> Result<()> {
        let target_str = target_path.to_string_lossy();
        let args = [bstr_variant(&target_str), VARIANT::from(wd_format)];
        match get_dispid(doc, "SaveAs2") {
            Ok(dispid) => {
                let _ = invoke_raw(doc, dispid, "SaveAs2", DISPATCH_METHOD, &args)?;
                Ok(())
            }
            Err(err) if err.code() == DISP_E_UNKNOWNNAME => {
                let _ = call_method(doc, "SaveAs", &args)?;
                Ok(())
            }
            Err(err) => Err(AppError::new(
                "WORD_EXPORT_ERROR",
                format!("获取 SaveAs2 方法失败: {err}"),
            )),
        }
    }

    fn document_end(doc: &IDispatch) -> Result<IDispatch> {
        let content = variant_as_dispatch(&get_prop(doc, "Content")?, "Document.Content")?;
        call_method(&content, "Collapse", &[VARIANT::from(WD_COLLAPSE_END)])?;
        Ok(content)
    }

    fn section_count(sections: &IDispatch) -> Result<usize> {
        variant_as_i32(&get_prop(sections, "Count")?)
            .filter(|&count| count >= 1)
            .map(|count| count as usize)
            .ok_or_else(|| AppError::new("WORD_EXPORT_ERROR", "无法读取 Word 文档的节数"))
    }

    fn cm_to_pt(cm: f64) -> VARIANT {
        VARIANT::from((cm * 72.0 / 2.54) as f32)
    }

    fn apply_page_layout(
        sections: &IDispatch,
        section_columns: &[u8],
        layout: &WordPageLayout,
    ) -> Result<()> {
        let (width, height) = layout.dimensions_cm();
        let orientation = match layout.orientation {
            WordPageOrientation::Portrait => WD_ORIENT_PORTRAIT,
            WordPageOrientation::Landscape => WD_ORIENT_LANDSCAPE,
        };
        for (index, &target_columns) in section_columns.iter().enumerate() {
            let section = variant_as_dispatch(
                &call_method(sections, "Item", &[VARIANT::from((index + 1) as i32)])?,
                "Sections.Item",
            )?;
            let setup = variant_as_dispatch(&get_prop(&section, "PageSetup")?, "Section.PageSetup")?;
            put_prop(&setup, "Orientation", VARIANT::from(orientation))?;
            put_prop(&setup, "PageWidth", cm_to_pt(width))?;
            put_prop(&setup, "PageHeight", cm_to_pt(height))?;
            put_prop(&setup, "TopMargin", cm_to_pt(layout.margin_top_cm))?;
            put_prop(&setup, "BottomMargin", cm_to_pt(layout.margin_bottom_cm))?;
            put_prop(&setup, "LeftMargin", cm_to_pt(layout.margin_left_cm))?;
            put_prop(&setup, "RightMargin", cm_to_pt(layout.margin_right_cm))?;
            put_prop(&setup, "Gutter", cm_to_pt(layout.gutter_cm))?;
            put_prop(&setup, "GutterPos", VARIANT::from(WD_GUTTER_POS_LEFT))?;
            let columns = variant_as_dispatch(&get_prop(&setup, "TextColumns")?, "PageSetup.TextColumns")?;
            call_method(&columns, "SetCount", &[VARIANT::from(i32::from(target_columns))])?;
            if target_columns == 2 {
                put_prop(&columns, "EvenlySpaced", VARIANT::from(-1i32))?;
                put_prop(&columns, "Spacing", cm_to_pt(layout.column_spacing_cm))?;
                let line_between = if layout.column_line_between { -1i32 } else { 0i32 };
                put_prop(&columns, "LineBetween", VARIANT::from(line_between))?;
            }
        }
        Ok(())
    }

    pub fn convert_rtfs_to_word(
        chapters: &[ExportChapter<'_>],
        target_path: &Path,
        format: ExportFormat,
        layout: &WordPageLayout,
    ) -> Result<WordExportOutcome> {
        let temp_files = chapters.iter().map(|chapter| TempRtfFile::create(chapter.rtf))
            .collect::<Result<Vec<_>>>()?;
        let (base, remaining) = temp_files.split_first()
            .ok_or_else(|| AppError::invalid("没有可导出的章节内容"))?;
        let _com = ComGuard::init_sta()?;
        let (app, engine) = create_word_app()?;
        let break_type = match layout.section_break_mode {
            WordSectionBreakMode::Continuous => WD_SECTION_BREAK_CONTINUOUS,
            WordSectionBreakMode::NextPage => WD_SECTION_BREAK_NEXT_PAGE,
        };

        let wd_format = match format {
            ExportFormat::Docx => WD_FORMAT_XML_DOCUMENT,
            ExportFormat::Doc => WD_FORMAT_DOCUMENT_97,
            ExportFormat::Rtf => unreachable!("RTF export bypasses COM"),
        };

        {
            let session = AppSession::start(app)?;
            let mut doc = session.open_rtf(base.path())?;
            let document = doc.dispatch();
            let sections = variant_as_dispatch(&get_prop(document, "Sections")?, "Document.Sections")?;
            let mut previous_columns = chapters[0].layout_columns;
            let mut section_columns = vec![previous_columns; section_count(&sections)?];
            for (chapter, temp_file) in chapters[1..].iter().zip(remaining) {
                let end = document_end(document)?;
                let changes_columns = chapter.layout_columns != previous_columns;
                if changes_columns {
                    call_method(&end, "InsertBreak", &[VARIANT::from(break_type)])?;
                } else {
                    call_method(&end, "InsertParagraphAfter", &[])?;
                }
                let end = document_end(document)?;
                let path = temp_file.path().to_string_lossy();
                call_method(&end, "InsertFile", &[bstr_variant(&path)])?;
                let count = section_count(&sections)?;
                if count < section_columns.len() || (changes_columns && count == section_columns.len()) {
                    return Err(AppError::new("WORD_EXPORT_ERROR", "合并章节时 Word 文档的节数异常"));
                }
                section_columns.resize(count, chapter.layout_columns);
                previous_columns = chapter.layout_columns;
            }
            apply_page_layout(&sections, &section_columns, layout)?;
            save_document(document, target_path, wd_format)?;
            doc.close();
        }

        let meta = fs::metadata(target_path).map_err(|e| {
            AppError::new(
                "WORD_EXPORT_ERROR",
                format!("导出完成但未找到目标 Word 文件: {e}"),
            )
        })?;
        if meta.len() == 0 {
            return Err(AppError::new(
                "WORD_EXPORT_ERROR",
                "导出的 Word 文件为空，请检查 WPS/Word 状态或改选 .rtf 格式导出",
            ));
        }

        Ok(WordExportOutcome {
            path: target_path.to_string_lossy().into_owned(),
            format: format.as_str(),
            bytes_len: meta.len(),
            engine: Some(engine),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEST_SEQ: AtomicU64 = AtomicU64::new(0);
    #[cfg(windows)]
    static OFFICE_TEST: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn temp_target(ext: &str) -> PathBuf {
        let seq = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "tmanual-word-export-test-{}-{seq}.{ext}",
            std::process::id()
        ))
    }

    #[test]
    fn format_detection_accepts_docx_doc_rtf_and_rejects_others() {
        assert_eq!(ExportFormat::from_path(Path::new("a.docx")).unwrap(), ExportFormat::Docx);
        assert_eq!(ExportFormat::from_path(Path::new("a.DOCX")).unwrap(), ExportFormat::Docx);
        assert_eq!(ExportFormat::from_path(Path::new("a.doc")).unwrap(), ExportFormat::Doc);
        assert_eq!(ExportFormat::from_path(Path::new("a.rtf")).unwrap(), ExportFormat::Rtf);
        assert!(ExportFormat::from_path(Path::new("a.pdf")).is_err());
        assert!(ExportFormat::from_path(Path::new("noext")).is_err());
    }

    #[test]
    fn rtf_export_writes_bytes_verbatim() {
        let target = temp_target("rtf");
        let payload = br"{\rtf1\ansi\ansicpg936\deff0{\fonttbl{\f0 SimSun;}}\pard\f0 T-Manual \u27979?\u35797?\par}";
        let chapter = ExportChapter { rtf: payload, layout_columns: 2 };
        let outcome = export_rtf_with_layout(chapter, &target, &WordPageLayout::default())
            .expect("RTF export succeeds");
        assert_eq!(outcome.format, "rtf");
        assert_eq!(outcome.engine, None);
        assert_eq!(outcome.bytes_len as usize, payload.len());
        assert_eq!(fs::read(&target).unwrap(), payload);
        let _ = fs::remove_file(&target);
    }

    #[test]
    fn assembly_rtf_export_requires_exactly_one_chapter() {
        let target = temp_target("rtf");
        let first = ExportChapter { rtf: br"{\rtf1 Chapter one}", layout_columns: 1 };
        let second = ExportChapter { rtf: br"{\rtf1 Chapter two}", layout_columns: 2 };
        let layout = WordPageLayout::default();
        let empty = export_merged_rtfs(&[], &target, &layout).unwrap_err();
        assert_eq!(empty.code, "INVALID_INPUT");
        assert_eq!(empty.message, "没有可导出的章节内容");
        let multi = export_merged_rtfs(&[first, second], &target, &layout).unwrap_err();
        assert_eq!(multi.code, "INVALID_INPUT");
        assert!(multi.message.contains(".docx 或 .doc"));
        assert!(!target.exists());

        let outcome = export_merged_rtfs(&[first], &target, &layout).unwrap();
        let bytes = fs::read(&target).unwrap();
        fs::remove_file(&target).unwrap();
        assert_eq!(outcome.format, "rtf");
        assert_eq!(outcome.engine, None);
        assert_eq!(outcome.bytes_len, first.rtf.len() as u64);
        assert_eq!(bytes, first.rtf);
    }

    #[test]
    fn page_layout_deserializes_presets_and_validates_printable_area() {
        use crate::models::{WordPageOrientation, WordPaperSize, WordSectionBreakMode};

        let default = WordPageLayout::default();
        assert_eq!(serde_json::from_str::<WordPageLayout>("{}").unwrap(), default);
        let custom: WordPageLayout = serde_json::from_str(
            r#"{"paperSize":"a5","orientation":"landscape","sectionBreakMode":"next_page"}"#,
        ).unwrap();
        assert_eq!(custom.paper_size, WordPaperSize::A5);
        assert_eq!(custom.orientation, WordPageOrientation::Landscape);
        assert_eq!(custom.section_break_mode, WordSectionBreakMode::NextPage);
        assert_eq!(custom.dimensions_cm(), (21.0, 14.8));
        assert_eq!(serde_json::to_value(&custom).unwrap()["sectionBreakMode"], "next_page");
        custom.validate().unwrap();
        default.validate().unwrap();
        for invalid in [
            WordPageLayout { margin_top_cm: f64::NAN, ..default.clone() },
            WordPageLayout { margin_bottom_cm: f64::INFINITY, ..default.clone() },
            WordPageLayout { margin_left_cm: -0.1, ..default.clone() },
            WordPageLayout { gutter_cm: 5.1, ..default.clone() },
            WordPageLayout { column_spacing_cm: 5.1, ..default.clone() },
            WordPageLayout { margin_left_cm: 10.0, margin_right_cm: 9.0, ..default.clone() },
            WordPageLayout {
                margin_top_cm: 6.0, margin_bottom_cm: 6.0, ..custom.clone()
            },
            WordPageLayout {
                margin_left_cm: 8.0, margin_right_cm: 7.0, column_spacing_cm: 5.0, ..default
            },
        ] {
            assert_eq!(invalid.validate().unwrap_err().code, "INVALID_INPUT");
        }
    }

    #[cfg(windows)]
    #[test]
    fn docx_assembly_preserves_all_chapters_and_keeps_following_text_outside_table() {
        use std::io::{Read, Write};

        let _office = OFFICE_TEST.lock().unwrap_or_else(|error| error.into_inner());
        let target = temp_target("docx");
        let chapters = [
            concat!(
                r"{\rtf1\ansi\ansicpg936\deff0\uc1{\fonttbl{\f0 SimSun;}}",
                r"\pard\f0 First chapter \u27979?\u35797?\par",
                r"{\trowd\trgaph108\cellx2400\cellx4800",
                r"\pard\intbl Cell Alpha\cell\pard\intbl Cell Beta\cell\row}}",
            ).as_bytes().to_vec(),
            br"{\rtf1\ansi\pard Second chapter after table\par}".to_vec(),
            br"{\rtf1\ansi\ansicpg936\deff0\uc1{\fonttbl{\f0 SimSun;}}\pard\f0 Third chapter \u32467?\u26463?\par}".to_vec(),
        ];
        let chapters = chapters.each_ref().map(|rtf| ExportChapter { rtf, layout_columns: 1 });
        let outcome = match export_merged_rtfs(&chapters, &target, &WordPageLayout::default()) {
            Ok(outcome) => outcome,
            Err(error) if error.code == "WORD_EXPORT_UNAVAILABLE" => {
                let _ = writeln!(std::io::stderr(), "Assembly COM test skipped: {error}");
                return;
            }
            Err(error) => panic!("Unexpected assembly export error: {error}"),
        };
        let mut xml = String::new();
        {
            let mut archive = zip::ZipArchive::new(fs::File::open(&target).unwrap()).unwrap();
            archive.by_name("word/document.xml").unwrap().read_to_string(&mut xml).unwrap();
        }
        fs::remove_file(&target).unwrap();
        assert_eq!(outcome.format, "docx");
        assert!(outcome.bytes_len > 0);
        let engine = outcome.engine.expect("Office engine used for assembly");
        let first = xml.find("First chapter").expect("first chapter text");
        let table_start = xml.find("<w:tbl").expect("table opening tag");
        let table_end = xml.find("</w:tbl>").expect("table closing tag");
        let second = xml.find("Second chapter after table").expect("second chapter text");
        let third = xml.find("Third chapter").expect("third chapter text");
        assert!(first < table_start && table_start < table_end && table_end < second && second < third);
        assert!(xml[first..table_start].contains("测试"));
        assert!(xml[table_start..table_end].contains("Cell Alpha"));
        assert!(xml[table_start..table_end].contains("Cell Beta"));
        assert!(xml[third..].contains("结束"));
        let _ = writeln!(std::io::stderr(), "{engine} merged three chapters and kept the following paragraph outside the table");
    }

    #[cfg(windows)]
    #[test]
    fn docx_export_converts_rtf_to_valid_ooxml_zip_when_office_is_available() {
        use std::io::Read;

        let _office = OFFICE_TEST.lock().unwrap_or_else(|error| error.into_inner());
        let seq = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
        let target = std::env::temp_dir().join(format!(
            "tmanual-导出测试 文档-{}-{seq}.docx",
            std::process::id()
        ));
        let payload = br"{\rtf1\ansi\ansicpg936\deff0{\fonttbl{\f0 SimSun;}}\pard\f0 Hello T-Manual \u27979?\u35797?\par}";
        let chapter = ExportChapter { rtf: payload, layout_columns: 1 };
        match export_rtf_with_layout(chapter, &target, &WordPageLayout::default()) {
            Ok(outcome) => {
                assert_eq!(outcome.format, "docx");
                assert!(outcome.engine.is_some());
                assert!(outcome.bytes_len > 0);
                let file = fs::File::open(&target).expect("docx file exists");
                let mut archive = zip::ZipArchive::new(file).expect("docx is a valid ZIP archive");
                let mut xml = String::new();
                archive
                    .by_name("word/document.xml")
                    .expect("word/document.xml exists")
                    .read_to_string(&mut xml)
                    .expect("valid UTF-8 document.xml");
                assert!(xml.contains("T-Manual"));
                assert!(xml.contains("测试"));
                let _ = fs::remove_file(&target);
            }
            Err(err) if err.code == "WORD_EXPORT_UNAVAILABLE" => {
                // Allowed on headless CI runners without WPS or Microsoft Word installed.
            }
            Err(err) => panic!("Unexpected Word export error: {err}"),
        }
    }

    #[cfg(windows)]
    fn office_document_xml(
        export: impl FnOnce(&Path) -> Result<WordExportOutcome>,
    ) -> Option<String> {
        use std::io::{Read, Write};

        let target = temp_target("docx");
        let outcome = match export(&target) {
            Ok(outcome) => outcome,
            Err(error) if error.code == "WORD_EXPORT_UNAVAILABLE" => {
                let _ = writeln!(std::io::stderr(), "Page layout COM test skipped: {error}");
                return None;
            }
            Err(error) => panic!("Unexpected Word export error: {error}"),
        };
        assert!(outcome.bytes_len > 0);
        let engine = outcome.engine.expect("Office engine used for page layout");
        let mut xml = String::new();
        {
            let mut archive = zip::ZipArchive::new(fs::File::open(&target).unwrap()).unwrap();
            archive.by_name("word/document.xml").unwrap().read_to_string(&mut xml).unwrap();
        }
        fs::remove_file(&target).unwrap();
        let _ = writeln!(std::io::stderr(), "Verified page layout export produced DOCX with {engine}");
        Some(xml)
    }

    #[cfg(windows)]
    fn xml_tag<'a>(xml: &'a str, name: &str) -> Option<&'a str> {
        xml.match_indices(&format!("<w:{name}")).find_map(|(start, _)| {
            let rest = &xml[start + 3 + name.len()..];
            if rest.starts_with(|ch: char| ch.is_ascii_whitespace() || ch == '>' || ch == '/') {
                Some(&rest[..rest.find('>')?])
            } else {
                None
            }
        })
    }

    #[cfg(windows)]
    fn xml_attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
        tag.split_ascii_whitespace()
            .find_map(|attribute| attribute.strip_prefix(&format!("w:{name}=\"")))?
            .split('"')
            .next()
    }

    #[cfg(windows)]
    fn assert_twips(tag: &str, attr: &str, expected: i32, tolerance: u32) {
        let actual: i32 = xml_attribute(tag, attr).unwrap_or_else(|| panic!("Missing w:{attr} in {tag}"))
            .parse().unwrap();
        assert!(actual.abs_diff(expected) <= tolerance, "w:{attr} was {actual}, expected {expected} ± {tolerance}");
    }

    #[cfg(windows)]
    fn assert_docx_layout(
        xml: &str,
        counts: &[u8],
        (width, height): (i32, i32),
        margins: [i32; 4],
        break_mode: &str,
    ) {
        let sections: Vec<_> = xml.split("</w:sectPr>")
            .filter_map(|part| part.rsplit_once("<w:sectPr").map(|(_, section)| section))
            .collect();
        assert!(sections.len() >= counts.len(), "{xml}");
        let mut actual_counts = Vec::new();
        for section in sections {
            let size = xml_tag(section, "pgSz").expect("section page size");
            assert_twips(size, "w", width, 30);
            assert_twips(size, "h", height, 30);
            let page_margins = xml_tag(section, "pgMar").expect("section page margins");
            for (name, margin) in ["top", "bottom", "left", "right"].into_iter().zip(margins) {
                assert_twips(page_margins, name, margin, 30);
            }
            let columns = xml_tag(section, "cols");
            let actual_count = columns.and_then(|tag| xml_attribute(tag, "num"))
                .unwrap_or("1").parse::<u8>().unwrap();
            if actual_count == 2 {
                assert_twips(columns.unwrap(), "space", 425, 40);
            }
            if actual_counts.last().is_some_and(|&previous| previous != actual_count) {
                let actual = xml_tag(section, "type").and_then(|tag| xml_attribute(tag, "val"));
                assert_eq!(actual.unwrap_or("nextPage"), break_mode, "{section}");
            }
            if actual_counts.last() != Some(&actual_count) {
                actual_counts.push(actual_count);
            }
        }
        assert_eq!(actual_counts, counts, "{xml}");
    }

    #[cfg(windows)]
    #[test]
    fn docx_exports_single_and_mixed_columns_with_default_page_layout() {
        let _office = OFFICE_TEST.lock().unwrap_or_else(|error| error.into_inner());
        let layout = WordPageLayout::default();
        let middle = ExportChapter {
            rtf: br"{\rtf1\ansi\paperw8391\paperh11906\margl720\pard Two column chapter\par}",
            layout_columns: 2,
        };
        let Some(single) = office_document_xml(|path| export_rtf_with_layout(middle, path, &layout)) else {
            return;
        };
        assert_docx_layout(&single, &[2], (11906, 16838), [1134; 4], "continuous");

        let chapters = [
            ExportChapter {
                rtf: concat!(
                    r"{\rtf1\ansi\pard First chapter\par",
                    r"{\trowd\trgaph108\cellx2400\pard\intbl Last table cell\cell\row}}",
                ).as_bytes(),
                layout_columns: 1,
            },
            middle,
            ExportChapter { rtf: br"{\rtf1\ansi\pard Final chapter\par}", layout_columns: 1 },
        ];
        let merged = office_document_xml(|path| export_merged_rtfs(&chapters, path, &layout))
            .expect("Office engine was available for single-chapter export");
        assert_docx_layout(&merged, &[1, 2, 1], (11906, 16838), [1134; 4], "continuous");
        let table_end = merged.find("</w:tbl>").expect("first chapter table");
        let middle_text = merged.find("Two column chapter").expect("middle chapter text");
        let final_text = merged.find("Final chapter").expect("final chapter text");
        assert!(table_end < middle_text && middle_text < final_text);
    }

    #[cfg(windows)]
    #[test]
    fn docx_exports_next_page_sections_with_custom_landscape_layout() {
        use crate::models::{WordPageOrientation, WordPaperSize, WordSectionBreakMode};

        let _office = OFFICE_TEST.lock().unwrap_or_else(|error| error.into_inner());
        let layout = WordPageLayout {
            paper_size: WordPaperSize::A5,
            orientation: WordPageOrientation::Landscape,
            margin_top_cm: 1.2,
            margin_bottom_cm: 1.5,
            margin_left_cm: 2.3,
            margin_right_cm: 2.5,
            gutter_cm: 0.5,
            column_line_between: true,
            section_break_mode: WordSectionBreakMode::NextPage,
            ..WordPageLayout::default()
        };
        let chapters = [
            ExportChapter { rtf: br"{\rtf1\ansi\pard Before section break\par}", layout_columns: 1 },
            ExportChapter { rtf: br"{\rtf1\ansi\pard After section break\par}", layout_columns: 2 },
        ];
        let Some(xml) = office_document_xml(|path| export_merged_rtfs(&chapters, path, &layout)) else {
            return;
        };
        assert_docx_layout(&xml, &[1, 2], (11906, 8391), [680, 850, 1304, 1417], "nextPage");
        assert_eq!(xml_attribute(xml_tag(&xml, "pgSz").unwrap(), "orient"), Some("landscape"));
        assert_twips(xml_tag(&xml, "pgMar").unwrap(), "gutter", 283, 30);
        assert!(xml.match_indices("<w:cols").any(|(start, _)| {
            matches!(xml_tag(&xml[start..], "cols").and_then(|tag| xml_attribute(tag, "sep")),
                Some("1" | "true" | "on"))
        }));
    }

    #[test]
    fn quick_open_cleanup_deletes_closed_files_and_keeps_locked_open_or_user_copies() {
        let seq = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("tmanual-qo-cleanup-test-{}-{seq}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let closed_file = dir.join("章节A [tm100-1-a1b2c3d4].docx");
        let sidecar_locked = dir.join("章节B [tm100-2-deadbeef].docx");
        let sidecar_lock = dir.join("~$节B [tm100-2-deadbeef].docx");
        let active_excluded = dir.join("章节C [tm100-3-12345678].docx");
        let user_saved_copy = dir.join("章节A [tm100-1-a1b2c3d4] - 副本.docx");
        let unrelated = dir.join("user-note.docx");

        fs::write(&closed_file, b"closed").unwrap();
        fs::write(&sidecar_locked, b"open-via-sidecar").unwrap();
        fs::write(&sidecar_lock, b"lock").unwrap();
        fs::write(&active_excluded, b"active").unwrap();
        fs::write(&user_saved_copy, b"user-copy").unwrap();
        fs::write(&unrelated, b"keep").unwrap();

        // Within launch grace window, freshly written files are protected from premature deletion.
        let (grace_cleaned, grace_kept) = cleanup_closed_quick_open_files_with_grace(
            &dir,
            Some(&active_excluded),
            std::time::Duration::from_secs(60),
        );
        assert_eq!(grace_cleaned, 0);
        assert_eq!(grace_kept, 2);
        assert!(closed_file.exists());
        assert!(user_saved_copy.exists());

        #[cfg(windows)]
        let handle_locked = dir.join("章节D [tm100-4-cafebabe].docx");
        #[cfg(windows)]
        fs::write(&handle_locked, b"open-via-handle").unwrap();
        #[cfg(windows)]
        let open_handle = fs::File::open(&handle_locked).unwrap();

        let (cleaned, kept_open) = cleanup_closed_quick_open_files_with_grace(
            &dir,
            Some(&active_excluded),
            std::time::Duration::ZERO,
        );
        assert_eq!(cleaned, 1);
        #[cfg(windows)]
        assert_eq!(kept_open, 2);
        #[cfg(not(windows))]
        assert_eq!(kept_open, 1);

        assert!(!closed_file.exists());
        assert!(sidecar_locked.exists());
        assert!(active_excluded.exists());
        assert!(user_saved_copy.exists());
        assert!(unrelated.exists());
        #[cfg(windows)]
        assert!(handle_locked.exists());

        // Once the Word/WPS lock disappears and handle closes, the next click deletes them.
        fs::remove_file(&sidecar_lock).unwrap();
        #[cfg(windows)]
        drop(open_handle);

        let (cleaned2, kept_open2) = cleanup_closed_quick_open_files_with_grace(
            &dir,
            Some(&active_excluded),
            std::time::Duration::ZERO,
        );
        #[cfg(windows)]
        assert_eq!(cleaned2, 2);
        #[cfg(not(windows))]
        assert_eq!(cleaned2, 1);
        assert_eq!(kept_open2, 0);
        assert!(!sidecar_locked.exists());
        #[cfg(windows)]
        assert!(!handle_locked.exists());
        assert!(active_excluded.exists());
        assert!(user_saved_copy.exists());
        assert!(unrelated.exists());

        // Sanitized titles must strip leading ~$ / .~ so they never masquerade as Office lock files.
        assert_eq!(sanitize_quick_open_title("~$安全操作"), "安全操作");
        assert_eq!(sanitize_quick_open_title(".~规格表"), "规格表");

        let _ = fs::remove_dir_all(&dir);
    }
}
