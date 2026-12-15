use crate::clipboard::{self, HTML_FORMAT, RTF_FORMAT};
use crate::db::Database;
use crate::error::{AppError, Result};
use crate::html_preview;
use crate::models::*;
use crate::rtf::{self, ExtractedPicture};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use tauri::{AppHandle, State, WebviewWindow};

pub struct AppState {
    db: Mutex<Database>,
    pictures: Mutex<VecDeque<(String, Arc<Vec<ExtractedPicture>>)>>,
    data_dir: PathBuf,
    db_path: PathBuf,
}

impl AppState {
    pub fn open() -> Result<Self> {
        let db = Database::portable()?;
        let db_path = db.path.clone();
        let data_dir = db_path.parent().expect("portable database directory").to_owned();
        Ok(Self { db: Mutex::new(db), pictures: Mutex::new(VecDeque::new()), data_dir, db_path })
    }

    fn database(&self) -> Result<MutexGuard<'_, Database>> {
        self.db.lock().map_err(|_| AppError::new("DATABASE_ERROR", "Database lock was poisoned"))
    }

    fn fragment_pictures(&self, hash: &str, raw: &[u8]) -> Arc<Vec<ExtractedPicture>> {
        const CACHE_CAPACITY: usize = 16;
        let Ok(mut cache) = self.pictures.lock() else {
            return Arc::new(rtf::extract_pictures(raw));
        };
        if let Some((_, pictures)) = cache.iter().find(|(key, _)| key == hash) {
            return Arc::clone(pictures);
        }
        let pictures = Arc::new(rtf::extract_pictures(raw));
        if cache.len() == CACHE_CAPACITY {
            cache.pop_front();
        }
        cache.push_back((hash.to_owned(), Arc::clone(&pictures)));
        pictures
    }
}

#[tauri::command]
pub fn get_app_info(app: AppHandle, state: State<'_, AppState>) -> Result<AppInfo> {
    state.database()?.app_info(&app.package_info().version.to_string(), &state.data_dir, &state.db_path)
}

#[tauri::command]
pub fn compact_database(state: State<'_, AppState>) -> Result<CompactResult> {
    state.database()?.compact_database()
}

#[tauri::command]
pub fn list_nodes(state: State<'_, AppState>) -> Result<Vec<NodeSummary>> {
    state.database()?.list_nodes()
}

#[tauri::command]
pub fn create_node(state: State<'_, AppState>, input: CreateNodeInput) -> Result<NodeSummary> {
    state.database()?.create_node(input)
}

#[tauri::command]
pub fn update_node(state: State<'_, AppState>, input: UpdateNodeInput) -> Result<NodeSummary> {
    state.database()?.update_node(input)
}

#[tauri::command]
pub fn rename_node_tag(state: State<'_, AppState>, old_tag: String, new_tag: String) -> Result<Vec<NodeSummary>> {
    state.database()?.rename_node_tag(&old_tag, &new_tag)
}

#[tauri::command]
pub fn delete_node_tag(state: State<'_, AppState>, tag: String) -> Result<Vec<NodeSummary>> {
    state.database()?.delete_node_tag(&tag)
}

#[tauri::command]
pub fn move_node(state: State<'_, AppState>, input: MoveNodeInput) -> Result<Vec<NodeSummary>> {
    state.database()?.move_node(input)
}

#[tauri::command]
pub fn duplicate_node(state: State<'_, AppState>, id: i64, include_children: bool) -> Result<Vec<NodeSummary>> {
    state.database()?.duplicate_node(id, include_children)
}

#[tauri::command]
pub fn delete_node(state: State<'_, AppState>, id: i64) -> Result<()> {
    state.database()?.delete_node(id)
}

#[tauri::command]
pub fn get_fragment(state: State<'_, AppState>, node_id: i64) -> Result<Option<FragmentDetail>> {
    state.database()?.get_fragment_with_picture_cache(node_id, |hash, raw| state.fragment_pictures(hash, raw))
}

#[tauri::command]
pub fn list_fragment_images(state: State<'_, AppState>, node_id: i64) -> Result<Vec<FragmentImageDto>> {
    let fragment = state.database()?.fragment_rtf_for_images(node_id)?;
    let Some((hash, raw)) = fragment else {
        return Ok(Vec::new());
    };
    Ok(rtf::to_dto(&state.fragment_pictures(&hash, &raw)))
}

#[tauri::command]
pub fn list_parallel_images(state: State<'_, AppState>, node_id: i64) -> Result<Vec<ParallelImageDto>> {
    state.database()?.list_parallel_images(node_id)
}

#[tauri::command]
pub fn capture_parallel_images_from_clipboard(
    state: State<'_, AppState>,
    node_id: i64,
    note: Option<String>,
) -> Result<Vec<ParallelImageDto>> {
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
    state.database()?.add_parallel_images_batch(node_id, batch)
}

#[tauri::command]
pub fn add_parallel_images_from_files(
    state: State<'_, AppState>,
    node_id: i64,
    paths: Vec<String>,
) -> Result<Vec<ParallelImageDto>> {
    use crate::db::parallel_images::{NewParallelImage, PARALLEL_IMAGE_LIMIT};
    const MAX_BATCH_FILES: usize = 30;
    const MAX_BATCH_TOTAL_BYTES: u64 = 60 * 1024 * 1024;
    if paths.is_empty() {
        return Ok(Vec::new());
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
    state.database()?.add_parallel_images_batch(node_id, batch)
}

#[tauri::command]
pub fn add_parallel_image_base64(
    state: State<'_, AppState>,
    node_id: i64,
    data_base64: String,
    note: Option<String>,
) -> Result<ParallelImageDto> {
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
    state.database()?.add_parallel_image(
        node_id,
        &img.mime,
        img.width,
        img.height,
        img.data,
        note.as_deref().unwrap_or(""),
    )
}

#[tauri::command]
pub fn update_parallel_image_note(
    state: State<'_, AppState>,
    image_id: i64,
    note: String,
    node_id: Option<i64>,
) -> Result<ParallelImageDto> {
    state.database()?.update_parallel_image_note(image_id, &note, node_id)
}

#[tauri::command]
pub fn delete_parallel_image(
    state: State<'_, AppState>,
    image_id: i64,
    node_id: Option<i64>,
) -> Result<()> {
    state.database()?.delete_parallel_image(image_id, node_id)
}

#[tauri::command]
pub fn copy_parallel_image_to_clipboard(
    state: State<'_, AppState>,
    window: WebviewWindow,
    image_id: i64,
) -> Result<()> {
    let (mime, raw) = state.database()?.get_parallel_image_raw(image_id)?;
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
pub fn capture_fragment_from_clipboard(state: State<'_, AppState>, node_id: i64) -> Result<CaptureResult> {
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
    state.database()?.save_fragment(node_id, &capture.rtf, preview, formats, warnings)
}

#[tauri::command]
pub fn delete_fragment(state: State<'_, AppState>, node_id: i64) -> Result<()> {
    state.database()?.delete_fragment(node_id)
}

#[tauri::command]
pub fn preview_rendered_fragment(
    state: State<'_, AppState>, node_id: i64, preset_id: Option<i64>, overrides: Option<VariableValues>,
) -> Result<RenderPreviewResult> {
    Ok(state.database()?.render_fragment(node_id, preset_id, overrides, false)?.preview)
}

#[tauri::command]
pub fn preview_manual_assembly(
    state: State<'_, AppState>,
    node_ids: Vec<i64>,
    preset_id: Option<i64>,
    overrides: Option<VariableValues>,
) -> Result<ManualAssemblyPreviewResult> {
    state.database()?.preview_manual_assembly(&node_ids, preset_id, overrides)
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
pub fn copy_rendered_fragment_to_clipboard(
    state: State<'_, AppState>,
    window: WebviewWindow,
    node_id: i64,
    preset_id: Option<i64>,
    overrides: Option<VariableValues>,
    allow_unresolved: Option<bool>,
) -> Result<CopyResult> {
    let rendered = state.database()?.render_fragment(node_id, preset_id, overrides, true)?;
    let (mut bytes, mut result) = rendered.into_copy(allow_unresolved.unwrap_or(false))?;
    publish(&window, &mut bytes)?;
    result.rtf_bytes_len = bytes.len();
    Ok(result)
}

#[tauri::command]
pub async fn export_rendered_fragment_to_word(
    state: State<'_, AppState>,
    node_id: i64,
    preset_id: Option<i64>,
    overrides: Option<VariableValues>,
    target_path: String,
    allow_unresolved: Option<bool>,
) -> Result<WordExportResult> {
    let target = PathBuf::from(&target_path);
    crate::word_export::ExportFormat::from_path(&target)?;
    let (mut bytes, result) = {
        let rendered = state.database()?.render_fragment(node_id, preset_id, overrides, true)?;
        rendered.into_copy(allow_unresolved.unwrap_or(false))?
    };
    crate::rtf::prepare_clipboard(&mut bytes);
    let rtf_bytes_len = bytes.len();
    let outcome = tauri::async_runtime::spawn_blocking(move || {
        crate::word_export::export_rtf(&bytes, &target)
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
pub async fn quick_open_fragment_in_word(
    state: State<'_, AppState>,
    node_id: i64,
    preset_id: Option<i64>,
    overrides: Option<VariableValues>,
    allow_unresolved: Option<bool>,
) -> Result<QuickOpenWordResult> {
    let (title, mut bytes, mut result) = {
        let db = state.database()?;
        let title = db.node_title(node_id)?;
        let rendered = db.render_fragment(node_id, preset_id, overrides, true)?;
        let (bytes, result) = rendered.into_copy(allow_unresolved.unwrap_or(false))?;
        (title, bytes, result)
    };
    crate::rtf::prepare_clipboard(&mut bytes);
    let rtf_bytes_len = bytes.len();
    let outcome = tauri::async_runtime::spawn_blocking(move || {
        crate::word_export::quick_open_rtf(&bytes, &title)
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
pub async fn export_assembled_manual_to_word(
    state: State<'_, AppState>,
    node_ids: Vec<i64>,
    preset_id: Option<i64>,
    overrides: Option<VariableValues>,
    target_path: String,
    allow_unresolved: Option<bool>,
) -> Result<ManualAssemblyExportResult> {
    use crate::word_export::{self, ExportFormat};

    let target = PathBuf::from(target_path);
    let format = ExportFormat::from_path(&target)?;
    let rendered = {
        let db = state.database()?;
        if format == ExportFormat::Rtf {
            word_export::validate_assembly_format(format, db.manual_assembly_chapter_count(&node_ids)?)?;
        }
        db.render_manual_assembly(&node_ids, preset_id, overrides, allow_unresolved.unwrap_or(false))?
    };
    tauri::async_runtime::spawn_blocking(move || {
        let outcome = word_export::export_merged_rtfs(&rendered.rtf_chapters, &target)?;
        Ok(ManualAssemblyExportResult {
            ok: true,
            path: outcome.path,
            format: outcome.format.to_owned(),
            bytes_len: outcome.bytes_len,
            chapter_count: rendered.chapter_count,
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
pub fn copy_raw_fragment_to_clipboard(state: State<'_, AppState>, window: WebviewWindow, node_id: i64) -> Result<CopyResult> {
    let mut raw = state.database()?.raw_fragment(node_id)?;
    publish(&window, &mut raw)?;
    Ok(CopyResult {
        ok: true, rtf_bytes_len: raw.len(), replaced_count: 0, shape_replaced_count: 0,
        warnings: Vec::new(),
    })
}

#[tauri::command]
pub fn list_variables(state: State<'_, AppState>) -> Result<Vec<VariableDefDto>> {
    state.database()?.list_variables()
}

#[tauri::command]
pub fn upsert_variable(state: State<'_, AppState>, input: UpsertVariableInput) -> Result<VariableDefDto> {
    state.database()?.upsert_variable(input)
}

#[tauri::command]
pub fn update_variable_description(
    state: State<'_, AppState>,
    id: i64,
    description: String,
) -> Result<VariableDefDto> {
    state.database()?.update_variable_description(id, description)
}

#[tauri::command]
pub fn delete_variable(state: State<'_, AppState>, id: i64) -> Result<()> {
    state.database()?.delete_variable(id)
}

#[tauri::command]
pub fn create_binding(state: State<'_, AppState>, input: CreateBindingInput) -> Result<CreateBindingResult> {
    state.database()?.create_binding(input)
}

#[tauri::command]
pub fn update_binding(state: State<'_, AppState>, input: UpdateBindingInput) -> Result<UpdateBindingResult> {
    state.database()?.update_binding(input)
}

#[tauri::command]
pub fn set_fragment_global_decoupled(
    state: State<'_, AppState>, node_id: i64, decoupled: bool,
) -> Result<FragmentDetail> {
    state.database()?.set_fragment_global_decoupled(node_id, decoupled, |hash, raw| {
        state.fragment_pictures(hash, raw)
    })
}

#[tauri::command]
pub fn set_fragment_binding_excluded(
    state: State<'_, AppState>, fragment_id: i64, binding_id: i64, excluded: bool,
) -> Result<()> {
    state.database()?.set_fragment_binding_excluded(fragment_id, binding_id, excluded)
}

#[tauri::command]
pub fn delete_binding(state: State<'_, AppState>, binding_id: i64) -> Result<()> {
    state.database()?.delete_binding(binding_id)
}

#[tauri::command]
pub fn rebind_stale_binding(
    state: State<'_, AppState>, binding_id: i64, segment_id: i64, char_start: usize, char_end: usize,
) -> Result<VariableBindingDto> {
    state.database()?.rebind_stale_binding(binding_id, segment_id, char_start, char_end)
}

#[tauri::command]
pub fn locate_variable_matches(
    state: State<'_, AppState>, node_id: i64, variable_id: Option<i64>, binding_id: Option<i64>,
) -> Result<Vec<MatchHighlightDto>> {
    state.database()?.locate_variable_matches(node_id, variable_id, binding_id)
}

#[tauri::command]
pub fn list_presets(state: State<'_, AppState>) -> Result<Vec<PresetDto>> {
    state.database()?.list_presets()
}

#[tauri::command]
pub fn create_preset(
    state: State<'_, AppState>, name: String, description: Option<String>, clone_from_preset_id: Option<i64>,
) -> Result<PresetDto> {
    state.database()?.create_preset(name, description, clone_from_preset_id)
}

#[tauri::command]
pub fn update_preset(state: State<'_, AppState>, id: i64, name: String, description: Option<String>) -> Result<PresetDto> {
    state.database()?.update_preset(id, name, description)
}

#[tauri::command]
pub fn set_preset_values(state: State<'_, AppState>, preset_id: i64, values: VariableValues) -> Result<PresetDto> {
    state.database()?.set_preset_values(preset_id, values)
}

#[tauri::command]
pub fn delete_preset(state: State<'_, AppState>, id: i64) -> Result<()> {
    state.database()?.delete_preset(id)
}

#[tauri::command]
pub fn export_backup_zip(state: State<'_, AppState>, target_path: String) -> Result<BackupResult> {
    state.database()?.export_backup_zip(Path::new(&target_path))
}

#[tauri::command]
pub fn import_backup_zip(state: State<'_, AppState>, zip_path: String) -> Result<BackupResult> {
    state.database()?.import_backup_zip(Path::new(&zip_path))
}
