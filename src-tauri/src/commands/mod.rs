use crate::clipboard::{self, HTML_FORMAT, RTF_FORMAT};
use crate::db::Database;
use crate::error::{AppError, Result};
use crate::html_preview;
use crate::models::*;
use crate::rtf::{self, ExtractedPicture};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Manager, State, WebviewWindow};

pub mod preassembly;
pub mod continuous_capture;

pub struct AppState {
    master: Arc<Mutex<Database>>,
    pub(crate) workspaces: Mutex<HashMap<String, Arc<Mutex<Database>>>>,
    pub(crate) workspace_operations: Mutex<()>,
    pictures: Mutex<VecDeque<(String, Arc<Vec<ExtractedPicture>>)>>,
    pub(crate) data_dir: PathBuf,
    pub(crate) capture: Arc<crate::continuous_capture::ContinuousCaptureManager>,
    db_path: PathBuf,
}

// Keep long SQLite and package operations off the window event loop. Acquire
// workspace locks in the worker, never across the await point.
async fn run_blocking<T: Send + 'static>(
    app: AppHandle,
    task: impl FnOnce(&AppState) -> Result<T> + Send + 'static,
) -> Result<T> {
    tauri::async_runtime::spawn_blocking(move || task(&app.state::<AppState>()))
        .await
        .map_err(|error| AppError::new("WORKER_ERROR", format!("后台任务异常中止：{error}")))?
}

impl AppState {
    pub fn open() -> Result<Self> {
        Ok(Self::from_master(Database::portable()?))
    }

    pub(crate) fn from_master(db: Database) -> Self {
        let db_path = db.path.clone();
        let data_dir = db_path.parent().expect("database directory").to_owned();
        let capture = Arc::new(crate::continuous_capture::ContinuousCaptureManager::new(&data_dir));
        Self {
            master: Arc::new(Mutex::new(db)),
            workspaces: Mutex::new(HashMap::new()),
            workspace_operations: Mutex::new(()),
            pictures: Mutex::new(VecDeque::new()),
            data_dir,
            capture,
            db_path,
        }
    }

    pub(crate) fn with_db_read<T>(
        &self, target: &WorkspaceTarget, f: impl FnOnce(&Database) -> Result<T>,
    ) -> Result<T> {
        match target {
            WorkspaceTarget::Master => {
                let db = self.master.lock().map_err(|_| Self::database_lock_error())?;
                f(&db)
            }
            WorkspaceTarget::Preassembly { id } => self.with_workspace(id, f),
        }
    }

    pub(crate) fn with_db_write<T>(
        &self, target: &WorkspaceTarget, f: impl FnOnce(&Database) -> Result<T>,
    ) -> Result<T> {
        self.with_db_read(target, |db| {
            let result = match target {
                WorkspaceTarget::Master => f(db),
                WorkspaceTarget::Preassembly { .. } => db.preassembly_write(f),
            };
            // SQLite allows detaching the staging database after the workspace transaction ends.
            db.detach_capture_staging()?;
            result
        })
    }

    pub(crate) fn database_lock_error() -> AppError {
        AppError::new("DATABASE_ERROR", "Database lock was poisoned")
    }

    fn fragment_pictures(&self, target: &WorkspaceTarget, hash: &str, raw: &[u8]) -> Arc<Vec<ExtractedPicture>> {
        let cache_key = format!("{}:{hash}", target.cache_key());
        const MAX_CHAPTERS: usize = 16;
        const MAX_PICTURE_BYTES: usize = 64 * 1024 * 1024;
        let Ok(cache) = self.pictures.lock() else {
            return Arc::new(rtf::extract_pictures(raw));
        };
        if let Some((_, pictures)) = cache.iter().find(|(key, _)| key == &cache_key) {
            return Arc::clone(pictures);
        }
        drop(cache);
        let pictures = Arc::new(rtf::extract_pictures(raw));
        let size = |items: &[ExtractedPicture]| items.iter().map(|p| p.data.capacity()).sum::<usize>();
        let bytes = size(&pictures);
        if bytes > MAX_PICTURE_BYTES {
            return pictures;
        }
        let Ok(mut cache) = self.pictures.lock() else { return pictures };
        cache.retain(|(key, _)| key != &cache_key);
        let mut retained = cache.iter().map(|(_, items)| size(items)).sum::<usize>();
        while cache.len() >= MAX_CHAPTERS || retained + bytes > MAX_PICTURE_BYTES {
            let Some((_, oldest)) = cache.pop_front() else { break };
            retained -= size(&oldest);
        }
        cache.push_back((cache_key, Arc::clone(&pictures)));
        pictures
    }

    pub(crate) fn clear_pictures(&self, target: &WorkspaceTarget) {
        let prefix = format!("{}:", target.cache_key());
        if let Ok(mut cache) = self.pictures.lock() {
            cache.retain(|(key, _)| !key.starts_with(&prefix));
        }
    }
}

#[tauri::command]
pub fn get_app_info(app: AppHandle, state: State<'_, AppState>) -> Result<AppInfo> {
    state.with_db_read(&WorkspaceTarget::Master, |db| db.app_info(&app.package_info().version.to_string(), &state.data_dir, &state.db_path))
}

#[tauri::command]
pub async fn compact_database(app: AppHandle) -> Result<CompactResult> {
    run_blocking(app, |state| state.with_db_read(&WorkspaceTarget::Master, Database::compact_database)).await
}

#[tauri::command]
pub fn list_nodes(state: State<'_, AppState>, target: WorkspaceTarget, lang: Option<String>) -> Result<Vec<NodeSummary>> {
    state.with_db_read(&target, |db| db.list_nodes_for_lang(lang.as_deref()))
}

#[tauri::command]
pub fn list_platforms(state: State<'_, AppState>, target: WorkspaceTarget) -> Result<Vec<PlatformDto>> { state.with_db_read(&target, |db| db.list_platforms()) }
#[tauri::command]
pub fn create_platform(state: State<'_, AppState>, target: WorkspaceTarget, input: CreatePlatformInput) -> Result<PlatformDto> { state.with_db_write(&target, |db| db.create_platform(input)) }
#[tauri::command]
pub fn update_platform(state: State<'_, AppState>, target: WorkspaceTarget, input: UpdatePlatformInput) -> Result<PlatformDto> { state.with_db_write(&target, |db| db.update_platform(input)) }
#[tauri::command]
pub fn reorder_platforms(state: State<'_, AppState>, target: WorkspaceTarget, input: ReorderPlatformsInput) -> Result<Vec<PlatformDto>> { state.with_db_write(&target, |db| db.reorder_platforms(input)) }
#[tauri::command]
pub fn delete_platform(state: State<'_, AppState>, target: WorkspaceTarget, input: DeletePlatformInput) -> Result<Vec<PlatformDto>> { state.with_db_write(&target, |db| db.delete_platform(input)) }

#[tauri::command]
pub fn list_languages(state: State<'_, AppState>, target: WorkspaceTarget) -> Result<Vec<LanguageDto>> {
    state.with_db_read(&target, |db| db.list_languages())
}

#[tauri::command]
pub fn upsert_language(
    state: State<'_, AppState>, target: WorkspaceTarget, input: UpsertLanguageInput,
) -> Result<Vec<LanguageDto>> {
    state.with_db_write(&target, |db| db.upsert_language(input))
}

#[tauri::command]
pub fn delete_language(
    state: State<'_, AppState>, target: WorkspaceTarget, code: String,
) -> Result<Vec<LanguageDto>> {
    state.with_db_write(&target, |db| db.delete_language(&code))
}

#[tauri::command]
pub fn copy_fragment_to_lang(
    state: State<'_, AppState>, target: WorkspaceTarget, node_id: i64, from_lang: String, to_lang: String,
) -> Result<FragmentDetail> {
    state.with_db_write(&target, |db| db.copy_fragment_to_lang(node_id, &from_lang, &to_lang, |hash, raw| {
        state.fragment_pictures(&target, hash, raw)
    }))
}

#[tauri::command]
pub fn create_node(state: State<'_, AppState>, target: WorkspaceTarget, input: CreateNodeInput) -> Result<NodeSummary> {
    state.with_db_write(&target, |db| {
        let result = db.create_node(input)?;
        if matches!(target, WorkspaceTarget::Preassembly { .. }) {
            db.ensure_preassembly_node_tasks()?;
        }
        Ok(result)
    })
}

#[tauri::command]
pub fn read_clipboard_text() -> Result<String> {
    clipboard::read_plain_text()
}

#[tauri::command]
pub fn parse_toc_outline(raw_text: String, options: Option<TocParseOptions>) -> Result<TocParseResult> {
    Ok(crate::toc_import::parse_toc_outline(&raw_text, options.unwrap_or_default()))
}

#[tauri::command]
pub fn batch_create_nodes(
    state: State<'_, AppState>, target: WorkspaceTarget, input: BatchCreateNodesInput,
) -> Result<BatchCreateNodesResult> {
    state.with_db_write(&target, |db| {
        let result = db.batch_create_nodes(input)?;
        if matches!(target, WorkspaceTarget::Preassembly { .. }) {
            db.ensure_preassembly_node_tasks()?;
        }
        Ok(result)
    })
}

#[tauri::command]
pub fn update_node(state: State<'_, AppState>, target: WorkspaceTarget, input: UpdateNodeInput) -> Result<NodeSummary> {
    state.with_db_write(&target, |db| db.update_node(input))
}

#[tauri::command]
pub fn rename_node_tag(state: State<'_, AppState>, target: WorkspaceTarget, old_tag: String, new_tag: String) -> Result<Vec<NodeSummary>> {
    state.with_db_write(&target, |db| db.rename_node_tag(&old_tag, &new_tag))
}

#[tauri::command]
pub fn delete_node_tag(state: State<'_, AppState>, target: WorkspaceTarget, tag: String) -> Result<Vec<NodeSummary>> {
    state.with_db_write(&target, |db| db.delete_node_tag(&tag))
}

#[tauri::command]
pub fn move_node(state: State<'_, AppState>, target: WorkspaceTarget, input: MoveNodeInput) -> Result<Vec<NodeSummary>> {
    state.with_db_write(&target, |db| db.move_node(input))
}

#[tauri::command]
pub fn duplicate_node(state: State<'_, AppState>, target: WorkspaceTarget, id: i64, include_children: bool) -> Result<Vec<NodeSummary>> {
    state.with_db_write(&target, |db| {
        let result = db.duplicate_node(id, include_children)?;
        if matches!(target, WorkspaceTarget::Preassembly { .. }) {
            db.ensure_preassembly_node_tasks()?;
        }
        Ok(result)
    })
}

#[tauri::command]
pub fn delete_node(state: State<'_, AppState>, target: WorkspaceTarget, id: i64) -> Result<()> {
    state.with_db_write(&target, |db| db.delete_node(id))
}

#[tauri::command]
pub fn get_fragment(state: State<'_, AppState>, target: WorkspaceTarget, node_id: i64, lang: Option<String>) -> Result<Option<FragmentDetail>> {
    state.with_db_read(&target, |db| db.get_fragment_with_picture_cache_for_lang(node_id, lang.as_deref(), |hash, raw| state.fragment_pictures(&target, hash, raw)))
}

#[tauri::command]
pub fn list_fragment_images(state: State<'_, AppState>, target: WorkspaceTarget, node_id: i64, lang: Option<String>) -> Result<Vec<FragmentImageDto>> {
    let fragment = state.with_db_read(&target, |db| db.fragment_rtf_for_images_for_lang(node_id, lang.as_deref()))?;
    let Some((hash, raw)) = fragment else {
        return Ok(Vec::new());
    };
    Ok(rtf::to_dto(&state.fragment_pictures(&target, &hash, &raw)))
}

#[tauri::command]
pub fn list_parallel_images(state: State<'_, AppState>, target: WorkspaceTarget, node_id: i64) -> Result<Vec<ParallelImageDto>> {
    state.with_db_read(&target, |db| db.list_parallel_images(node_id))
}

#[tauri::command]
pub fn capture_parallel_images_from_clipboard(
    state: State<'_, AppState>,
    target: WorkspaceTarget,
    node_id: i64,
    note: Option<String>,
) -> Result<Vec<ParallelImageDto>> {
    state.with_db_read(&target, |_| Ok(()))?;
    use crate::db::parallel_images::NewParallelImage;
    let images = clipboard::image::capture_images()?;
    let note_text = note.unwrap_or_default();
    let batch = images
        .into_iter()
        .map(|img| NewParallelImage {
            mime: img.mime,
            width: img.width,
            height: img.height,
            data: img.data,
            note: note_text.clone(),
        })
        .collect();
    state.with_db_write(&target, |db| db.add_parallel_images_batch(node_id, batch))
}

#[tauri::command]
pub fn add_parallel_images_from_files(
    state: State<'_, AppState>,
    target: WorkspaceTarget,
    node_id: i64,
    paths: Vec<String>,
) -> Result<Vec<ParallelImageDto>> {
    state.with_db_read(&target, |_| Ok(()))?;
    use crate::db::parallel_images::{NewParallelImage, PARALLEL_IMAGE_LIMIT};
    const MAX_BATCH_FILES: usize = 30;
    const MAX_BATCH_TOTAL_BYTES: u64 = 60 * 1024 * 1024;
    if paths.is_empty() {
        return state.with_db_write(&target, |db| db.add_parallel_images_batch(node_id, Vec::new()));
    }
    if paths.len() > MAX_BATCH_FILES {
        return Err(AppError::invalid(format!(
            "单次最多导入 {MAX_BATCH_FILES} 张图片，请分批导入"
        )));
    }
    let mut total_bytes = 0u64;
    for raw_path in &paths {
        let meta = std::fs::metadata(Path::new(raw_path))?;
        if !meta.is_file() {
            return Err(AppError::invalid("所选路径不是有效文件"));
        }
        if meta.len() > PARALLEL_IMAGE_LIMIT as u64 {
            return Err(AppError::invalid(format!(
                "单张图片不能超过 {} MB",
                PARALLEL_IMAGE_LIMIT / (1024 * 1024)
            )));
        }
        total_bytes = total_bytes.saturating_add(meta.len());
        if total_bytes > MAX_BATCH_TOTAL_BYTES {
            return Err(AppError::invalid("单次批量导入图片总大小不能超过 60 MB，请分批导入"));
        }
    }
    let mut batch = Vec::with_capacity(paths.len());
    for raw_path in &paths {
        let img = clipboard::image::load_image_file(Path::new(raw_path))?;
        batch.push(NewParallelImage {
            mime: img.mime,
            width: img.width,
            height: img.height,
            data: img.data,
            note: String::new(),
        });
    }
    state.with_db_write(&target, |db| db.add_parallel_images_batch(node_id, batch))
}

#[tauri::command]
pub fn add_parallel_image_base64(
    state: State<'_, AppState>,
    target: WorkspaceTarget,
    node_id: i64,
    data_base64: String,
    note: Option<String>,
) -> Result<ParallelImageDto> {
    state.with_db_read(&target, |_| Ok(()))?;
    use crate::db::parallel_images::PARALLEL_IMAGE_LIMIT;
    use base64::{engine::general_purpose::STANDARD, Engine};
    let trimmed = data_base64.trim();
    let max_b64_len = (PARALLEL_IMAGE_LIMIT / 3 + 2) * 4;
    if trimmed.len() > max_b64_len {
        return Err(AppError::invalid(format!(
            "单张图片不能超过 {} MB",
            PARALLEL_IMAGE_LIMIT / (1024 * 1024)
        )));
    }
    let bytes = STANDARD
        .decode(trimmed)
        .map_err(|e| AppError::invalid(format!("Base64 图片数据无效: {e}")))?;
    let img = clipboard::image::normalize_image_bytes(bytes)?;
    state.with_db_write(&target, |db| db.add_parallel_image(
        node_id,
        &img.mime,
        img.width,
        img.height,
        img.data,
        note.as_deref().unwrap_or(""),
    ))
}

#[tauri::command]
pub fn update_parallel_image_note(
    state: State<'_, AppState>,
    target: WorkspaceTarget,
    image_id: i64,
    note: String,
    node_id: Option<i64>,
) -> Result<ParallelImageDto> {
    state.with_db_write(&target, |db| db.update_parallel_image_note(image_id, &note, node_id))
}

#[tauri::command]
pub fn delete_parallel_image(
    state: State<'_, AppState>,
    target: WorkspaceTarget,
    image_id: i64,
    node_id: Option<i64>,
) -> Result<()> {
    state.with_db_write(&target, |db| db.delete_parallel_image(image_id, node_id))
}

#[tauri::command]
pub fn copy_parallel_image_to_clipboard(
    state: State<'_, AppState>,
    target: WorkspaceTarget,
    window: WebviewWindow,
    image_id: i64,
) -> Result<()> {
    let (mime, raw) = state.with_db_read(&target, |db| db.get_parallel_image_raw(image_id))?;
    #[cfg(windows)]
    let owner = window
        .hwnd()
        .map_err(|error| AppError::new("CLIPBOARD_ERROR", error.to_string()))?
        .0;
    #[cfg(not(windows))]
    let owner = {
        let _ = window;
        std::ptr::null_mut()
    };
    clipboard::image::publish_image(owner, &mime, &raw)
}

#[tauri::command]
pub fn capture_fragment_from_clipboard(state: State<'_, AppState>, target: WorkspaceTarget, node_id: i64, lang: Option<String>) -> Result<CaptureResult> {
    state.with_db_read(&target, |_| Ok(()))?;
    let capture = clipboard::capture()?;
    let mut formats = vec![RTF_FORMAT.into()];
    let mut warnings = capture.warnings;
    let preview = capture.html.as_deref().and_then(|html| {
        formats.push(HTML_FORMAT.into());
        let preview = html_preview::capture(html);
        if preview.is_none() {
            warnings.push("Clipboard HTML has invalid CF_HTML offsets or text".into());
        }
        preview
    });
    state.with_db_write(&target, |db| db.save_fragment_for_lang(node_id, lang.as_deref(), &capture.rtf, preview, formats, warnings))
}

#[tauri::command]
pub fn delete_fragment(state: State<'_, AppState>, target: WorkspaceTarget, node_id: i64, lang: Option<String>) -> Result<()> {
    state.with_db_write(&target, |db| db.delete_fragment_for_lang(node_id, lang.as_deref()))
}

#[tauri::command]
pub fn preview_rendered_fragment(
    state: State<'_, AppState>, target: WorkspaceTarget, node_id: i64, lang: Option<String>, preset_id: Option<i64>, overrides: Option<VariableValues>,
) -> Result<RenderPreviewResult> {
    state.with_db_read(&target, |db| {
        Ok(db.render_fragment_for_lang(node_id, lang.as_deref(), preset_id, overrides, false)?.preview)
    })
}

#[tauri::command]
pub async fn preview_manual_assembly(
    app: AppHandle,
    target: WorkspaceTarget,
    node_ids: Vec<i64>,
    lang: Option<String>,
    fallback_to_default_lang: Option<bool>,
    preset_id: Option<i64>,
    overrides: Option<VariableValues>,
) -> Result<ManualAssemblyPreviewResult> {
    run_blocking(app, move |state| {
        state.with_db_read(&target, |db| db.preview_manual_assembly_for_lang(
            &node_ids, lang.as_deref(), fallback_to_default_lang.unwrap_or(false), preset_id, overrides.as_ref(),
        ))
    }).await
}

fn publish(window: &WebviewWindow, bytes: &mut Vec<u8>) -> Result<()> {
    crate::rtf::prepare_clipboard(bytes);
    #[cfg(windows)]
    let owner = window.hwnd().map_err(|error| AppError::new("CLIPBOARD_ERROR", error.to_string()))?.0;
    #[cfg(not(windows))]
    let owner = {
        let _ = window;
        std::ptr::null_mut()
    };
    clipboard::publish(owner, bytes)
}

#[tauri::command]
#[expect(clippy::too_many_arguments, reason = "Tauri exposes each named argument in the existing flat IPC contract")]
pub fn copy_rendered_fragment_to_clipboard(
    state: State<'_, AppState>,
    target: WorkspaceTarget,
    window: WebviewWindow,
    node_id: i64,
    lang: Option<String>,
    preset_id: Option<i64>,
    overrides: Option<VariableValues>,
    allow_unresolved: Option<bool>,
) -> Result<CopyResult> {
    let rendered = state.with_db_read(&target, |db| db.render_fragment_for_lang(node_id, lang.as_deref(), preset_id, overrides, true))?;
    let (mut bytes, mut result) = rendered.into_copy(allow_unresolved.unwrap_or(false))?;
    publish(&window, &mut bytes)?;
    result.rtf_bytes_len = bytes.len();
    Ok(result)
}

#[tauri::command]
#[expect(clippy::too_many_arguments, reason = "Tauri exposes each named argument in the existing flat IPC contract")]
pub async fn export_rendered_fragment_to_word(
    state: State<'_, AppState>,
    target: WorkspaceTarget,
    node_id: i64,
    lang: Option<String>,
    preset_id: Option<i64>,
    overrides: Option<VariableValues>,
    target_path: String,
    allow_unresolved: Option<bool>,
    page_layout: Option<WordPageLayout>,
) -> Result<WordExportResult> {
    state.with_db_read(&target, |_| Ok(()))?;
    let layout = page_layout.unwrap_or_default();
    layout.validate()?;
    let output = PathBuf::from(&target_path);
    crate::word_export::ExportFormat::from_path(&output)?;
    let (layout_columns, mut bytes, result) = state.with_db_read(&target, |db| {
        let columns = db.node_layout_columns(node_id)?;
        let rendered = db.render_fragment_for_lang(node_id, lang.as_deref(), preset_id, overrides, true)?;
        let (bytes, result) = rendered.into_copy(allow_unresolved.unwrap_or(false))?;
        Ok((columns, bytes, result))
    })?;
    crate::rtf::prepare_clipboard(&mut bytes);
    let rtf_bytes_len = bytes.len();
    let outcome = tauri::async_runtime::spawn_blocking(move || {
        let chapter = crate::word_export::ExportChapter { rtf: &bytes, layout_columns };
        crate::word_export::export_rtf_with_layout(chapter, &output, &layout)
    })
    .await
    .map_err(|error| AppError::new("WORD_EXPORT_ERROR", format!("后台导出任务异常中止: {error}")))??;

    Ok(WordExportResult {
        ok: true,
        path: outcome.path,
        format: outcome.format.to_string(),
        bytes_len: outcome.bytes_len,
        rtf_bytes_len,
        replaced_count: result.replaced_count,
        shape_replaced_count: result.shape_replaced_count,
        engine: outcome.engine.map(str::to_string),
        warnings: result.warnings,
    })
}

#[tauri::command]
#[expect(clippy::too_many_arguments, reason = "Tauri exposes each named argument in the existing flat IPC contract")]
pub async fn quick_open_fragment_in_word(
    state: State<'_, AppState>,
    target: WorkspaceTarget,
    node_id: i64,
    lang: Option<String>,
    preset_id: Option<i64>,
    overrides: Option<VariableValues>,
    allow_unresolved: Option<bool>,
    page_layout: Option<WordPageLayout>,
) -> Result<QuickOpenWordResult> {
    let layout = page_layout.unwrap_or_default();
    layout.validate()?;
    let (title, layout_columns, mut bytes, mut result) = state.with_db_read(&target, |db| {
        let title = db.node_title(node_id)?;
        let columns = db.node_layout_columns(node_id)?;
        let rendered = db.render_fragment_for_lang(node_id, lang.as_deref(), preset_id, overrides, true)?;
        let (bytes, result) = rendered.into_copy(allow_unresolved.unwrap_or(false))?;
        Ok((title, columns, bytes, result))
    })?;
    crate::rtf::prepare_clipboard(&mut bytes);
    let rtf_bytes_len = bytes.len();
    let prefix = target.cache_key();
    let outcome = tauri::async_runtime::spawn_blocking(move || {
        let chapter = crate::word_export::ExportChapter { rtf: &bytes, layout_columns };
        crate::word_export::quick_open_rtf_with_layout(chapter, &title, &prefix, &layout)
    })
    .await
    .map_err(|error| AppError::new("WORD_OPEN_ERROR", format!("后台快速打开任务异常中止: {error}")))??;

    result.warnings.extend(outcome.extra_warnings);

    Ok(QuickOpenWordResult {
        ok: true,
        path: outcome.path,
        format: outcome.format.to_string(),
        bytes_len: outcome.bytes_len,
        rtf_bytes_len,
        replaced_count: result.replaced_count,
        shape_replaced_count: result.shape_replaced_count,
        engine: outcome.engine.map(str::to_string),
        warnings: result.warnings,
        cleaned_temp_count: outcome.cleaned_temp_count,
        kept_open_temp_count: outcome.kept_open_temp_count,
    })
}

#[tauri::command]
#[expect(clippy::too_many_arguments, reason = "Tauri exposes each named argument in the existing flat IPC contract")]
pub async fn export_assembled_manual_to_word(
    state: State<'_, AppState>,
    target: WorkspaceTarget,
    node_ids: Vec<i64>,
    lang: Option<String>,
    fallback_to_default_lang: Option<bool>,
    preset_id: Option<i64>,
    overrides: Option<VariableValues>,
    target_path: String,
    allow_unresolved: Option<bool>,
    page_layout: Option<WordPageLayout>,
) -> Result<ManualAssemblyExportResult> {
    state.with_db_read(&target, |_| Ok(()))?;
    use crate::word_export::{self, ExportFormat};

    let layout = page_layout.unwrap_or_default();
    layout.validate()?;
    let output = PathBuf::from(target_path);
    let format = ExportFormat::from_path(&output)?;
    let rendered = state.with_db_read(&target, |db| {
        let fallback = fallback_to_default_lang.unwrap_or(false);
        if format == ExportFormat::Rtf {
            word_export::validate_assembly_format(format,
                db.manual_assembly_chapter_count_for_lang(&node_ids, lang.as_deref(), fallback)?)?;
        }
        db.render_manual_assembly_for_lang(
            &node_ids, lang.as_deref(), fallback, preset_id, overrides.as_ref(), allow_unresolved.unwrap_or(false),
        )
    })?;
    tauri::async_runtime::spawn_blocking(move || {
        rendered.ensure_complete()?;
        let chapters: Vec<_> = rendered.chapters.iter().map(|chapter| word_export::ExportChapter {
            rtf: &chapter.rtf,
            layout_columns: chapter.layout_columns,
        }).collect();
        let outcome = word_export::export_merged_rtfs(&chapters, &output, &layout)?;
        Ok(ManualAssemblyExportResult {
            ok: true,
            path: outcome.path,
            format: outcome.format.to_owned(),
            bytes_len: outcome.bytes_len,
            chapter_count: rendered.chapter_count,
            lang: rendered.lang,
            missing_lang_node_ids: rendered.missing_lang_node_ids,
            fallback_node_ids: rendered.fallback_node_ids,
            total_replaced_count: rendered.total_replaced_count,
            total_shape_replaced_count: rendered.total_shape_replaced_count,
            engine: outcome.engine.map(str::to_owned),
            warnings: rendered.warnings,
        })
    })
    .await
    .map_err(|error| AppError::new("WORD_EXPORT_ERROR", format!("后台导出任务异常中止: {error}")))?
}

#[tauri::command]
pub fn copy_raw_fragment_to_clipboard(state: State<'_, AppState>, target: WorkspaceTarget, window: WebviewWindow, node_id: i64, lang: Option<String>) -> Result<CopyResult> {
    let mut raw = state.with_db_read(&target, |db| db.raw_fragment_for_lang(node_id, lang.as_deref()))?;
    publish(&window, &mut raw)?;
    Ok(CopyResult {
        ok: true, rtf_bytes_len: raw.len(), replaced_count: 0, shape_replaced_count: 0,
        warnings: Vec::new(),
    })
}

#[tauri::command]
pub fn list_variables(state: State<'_, AppState>, target: WorkspaceTarget) -> Result<Vec<VariableDefDto>> {
    state.with_db_read(&target, |db| db.list_variables())
}

#[tauri::command]
pub fn upsert_variable(state: State<'_, AppState>, target: WorkspaceTarget, input: UpsertVariableInput) -> Result<VariableDefDto> {
    state.with_db_write(&target, |db| db.upsert_variable(input))
}

#[tauri::command]
pub fn update_variable_description(
    state: State<'_, AppState>,
    target: WorkspaceTarget,
    id: i64,
    description: String,
) -> Result<VariableDefDto> {
    state.with_db_write(&target, |db| db.update_variable_description(id, description))
}

#[tauri::command]
pub fn delete_variable(state: State<'_, AppState>, target: WorkspaceTarget, id: i64) -> Result<()> {
    state.with_db_write(&target, |db| db.delete_variable(id))
}

#[tauri::command]
pub fn create_binding(state: State<'_, AppState>, target: WorkspaceTarget, input: CreateBindingInput) -> Result<CreateBindingResult> {
    state.with_db_write(&target, |db| db.create_binding(input))
}

#[tauri::command]
pub fn update_binding(state: State<'_, AppState>, target: WorkspaceTarget, input: UpdateBindingInput) -> Result<UpdateBindingResult> {
    state.with_db_write(&target, |db| db.update_binding(input))
}

#[tauri::command]
pub fn set_fragment_global_decoupled(
    state: State<'_, AppState>, target: WorkspaceTarget, node_id: i64, lang: Option<String>, decoupled: bool,
) -> Result<FragmentDetail> {
    state.with_db_write(&target, |db| db.set_fragment_global_decoupled_for_lang(node_id, lang.as_deref(), decoupled, |hash, raw| {
        state.fragment_pictures(&target, hash, raw)
    }))
}

#[tauri::command]
pub fn set_fragment_binding_excluded(
    state: State<'_, AppState>, target: WorkspaceTarget, fragment_id: i64, binding_id: i64, excluded: bool,
) -> Result<()> {
    state.with_db_write(&target, |db| db.set_fragment_binding_excluded(fragment_id, binding_id, excluded))
}

#[tauri::command]
pub fn delete_binding(state: State<'_, AppState>, target: WorkspaceTarget, binding_id: i64) -> Result<()> {
    state.with_db_write(&target, |db| db.delete_binding(binding_id))
}

#[tauri::command]
pub fn rebind_stale_binding(
    state: State<'_, AppState>, target: WorkspaceTarget, binding_id: i64, segment_id: i64, char_start: usize, char_end: usize,
    expected_content_hash: Option<String>,
) -> Result<VariableBindingDto> {
    state.with_db_write(&target, |db| db.rebind_stale_binding(binding_id, segment_id, char_start, char_end, expected_content_hash.as_deref()))
}

#[tauri::command]
pub fn locate_variable_matches(
    state: State<'_, AppState>, target: WorkspaceTarget, node_id: i64, lang: Option<String>, variable_id: Option<i64>, binding_id: Option<i64>,
) -> Result<Vec<MatchHighlightDto>> {
    state.with_db_read(&target, |db| db.locate_variable_matches_for_lang(node_id, lang.as_deref(), variable_id, binding_id))
}

#[tauri::command]
pub fn list_presets(state: State<'_, AppState>, target: WorkspaceTarget) -> Result<Vec<PresetDto>> {
    state.with_db_read(&target, |db| db.list_presets())
}

#[tauri::command]
pub fn create_preset(
    state: State<'_, AppState>, target: WorkspaceTarget, name: String, description: Option<String>, clone_from_preset_id: Option<i64>,
) -> Result<PresetDto> {
    state.with_db_write(&target, |db| db.create_preset(name, description, clone_from_preset_id))
}

#[tauri::command]
pub fn update_preset(state: State<'_, AppState>, target: WorkspaceTarget, id: i64, name: String, description: Option<String>) -> Result<PresetDto> {
    state.with_db_write(&target, |db| db.update_preset(id, name, description))
}

#[tauri::command]
pub fn set_preset_values(state: State<'_, AppState>, target: WorkspaceTarget, preset_id: i64, values: VariableValues) -> Result<PresetDto> {
    state.with_db_write(&target, |db| db.set_preset_values(preset_id, values))
}

#[tauri::command]
pub fn patch_preset_values(
    state: State<'_, AppState>, target: WorkspaceTarget, preset_id: i64, values: VariableValues,
) -> Result<PresetDto> {
    state.with_db_write(&target, |db| db.patch_preset_values(preset_id, values))
}

#[tauri::command]
pub fn delete_preset(state: State<'_, AppState>, target: WorkspaceTarget, id: i64) -> Result<()> {
    state.with_db_write(&target, |db| match target {
        WorkspaceTarget::Master => db.delete_preset(id),
        WorkspaceTarget::Preassembly { .. } => db.delete_preassembly_preset(id),
    })
}

#[tauri::command]
pub async fn export_backup_zip(app: AppHandle, target_path: String) -> Result<BackupResult> {
    run_blocking(app, move |state| {
        state.with_db_read(&WorkspaceTarget::Master, |db| db.export_backup_zip(Path::new(&target_path)))
    }).await
}

#[tauri::command]
pub async fn import_backup_zip(app: AppHandle, zip_path: String) -> Result<BackupResult> {
    run_blocking(app, move |state| {
        let mut db = state.master.lock().map_err(|_| AppState::database_lock_error())?;
        let restored = db.import_backup_zip(Path::new(&zip_path))?;
        state.clear_pictures(&WorkspaceTarget::Master);
        Ok(restored)
    }).await
}
