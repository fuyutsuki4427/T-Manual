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
pub fn delete_variable(state: State<'_, AppState>, id: i64) -> Result<()> {
    state.database()?.delete_variable(id)
}

#[tauri::command]
pub fn create_binding(state: State<'_, AppState>, input: CreateBindingInput) -> Result<CreateBindingResult> {
    state.database()?.create_binding(input)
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
