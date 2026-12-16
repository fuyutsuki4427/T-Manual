use super::AppState;
use crate::error::{AppError, Result};
use crate::models::*;
use std::path::Path;
use tauri::{AppHandle, Manager, State};

// ZIP compression and database installation can take several seconds for image-heavy manuals.
async fn run_package_task<T: Send + 'static>(
    app: AppHandle,
    task: impl FnOnce(&AppState) -> Result<T> + Send + 'static,
) -> Result<T> {
    tauri::async_runtime::spawn_blocking(move || task(&app.state::<AppState>()))
        .await
        .map_err(|err| AppError::new("PACKAGE_ERROR", format!("预组包后台任务中止：{err}")))?
}

#[tauri::command]
pub fn save_pm_preassembly_draft(
    state: State<'_, AppState>,
    draft: PmPreassemblyDraft,
) -> Result<PmPreassemblyDraft> {
    state.save_pm_preassembly_draft(draft)
}

#[tauri::command]
pub fn load_pm_preassembly_draft(
    state: State<'_, AppState>,
) -> Result<Option<PmPreassemblyDraft>> {
    state.load_pm_preassembly_draft()
}

#[tauri::command]
pub fn clear_pm_preassembly_draft(
    state: State<'_, AppState>,
) -> Result<()> {
    state.clear_pm_preassembly_draft()
}

#[tauri::command]
pub async fn export_preassembly_from_master(
    app: AppHandle,
    input: ExportPreassemblyFromMasterInput,
) -> Result<PreassemblyExportResult> {
    run_package_task(app, move |state| state.export_preassembly_from_master(input)).await
}

#[tauri::command]
pub async fn inspect_preassembly_package(
    app: AppHandle,
    file_path: String,
) -> Result<PreassemblyPackageInspection> {
    run_package_task(app, move |state| state.inspect_preassembly_package(Path::new(&file_path))).await
}

#[tauri::command]
pub async fn import_preassembly_package(
    app: AppHandle,
    file_path: String,
    force_new_copy: Option<bool>,
) -> Result<PreassemblyWorkspaceSummary> {
    run_package_task(app, move |state| {
        state.import_preassembly_package(Path::new(&file_path), force_new_copy.unwrap_or(false))
    }).await
}

#[tauri::command]
pub fn list_preassembly_workspaces(
    state: State<'_, AppState>,
) -> Result<Vec<PreassemblyWorkspaceSummary>> {
    state.list_preassembly_workspaces()
}

#[tauri::command]
pub fn get_preassembly_workspace_state(
    state: State<'_, AppState>,
    workspace_id: String,
    touch_opened: Option<bool>,
    lang: Option<String>,
) -> Result<PreassemblyWorkspaceState> {
    state.with_workspace(&workspace_id, |db| db.preassembly_state_for_lang(touch_opened.unwrap_or(true), lang.as_deref()))
}

#[tauri::command]
pub fn update_preassembly_meta(
    state: State<'_, AppState>,
    workspace_id: String,
    input: UpdatePreassemblyMetaInput,
) -> Result<PreassemblyWorkspaceSummary> {
    state.with_workspace(&workspace_id, |db| db.update_preassembly_meta(input))
}

#[tauri::command]
pub fn set_preassembly_overrides(
    state: State<'_, AppState>,
    workspace_id: String,
    overrides: VariableValues,
) -> Result<PreassemblyWorkspaceSummary> {
    state.with_workspace(&workspace_id, |db| db.set_preassembly_overrides(overrides))
}

#[tauri::command]
pub fn upsert_preassembly_note(
    state: State<'_, AppState>,
    workspace_id: String,
    input: UpsertPreassemblyNoteInput,
) -> Result<PreassemblyNoteMutationResult> {
    state.with_workspace(&workspace_id, |db| db.upsert_preassembly_note(input))
}

#[tauri::command]
pub fn delete_preassembly_note(
    state: State<'_, AppState>,
    workspace_id: String,
    note_id: String,
) -> Result<PreassemblyWorkspaceSummary> {
    state.with_workspace(&workspace_id, |db| db.delete_preassembly_note(&note_id))
}

#[tauri::command]
pub fn create_node_from_gap_note(
    state: State<'_, AppState>,
    workspace_id: String,
    note_id: String,
    title: String,
) -> Result<CreateNodeFromGapNoteResult> {
    state.with_workspace(&workspace_id, |db| db.create_node_from_gap_note(&note_id, title))
}

#[tauri::command]
pub fn set_preassembly_node_task(
    state: State<'_, AppState>,
    workspace_id: String,
    node_id: i64,
    included: Option<bool>,
    status: Option<String>,
) -> Result<PreassemblyNodeTaskMutationResult> {
    state.with_workspace(&workspace_id, |db| db.set_preassembly_node_task(node_id, included, status))
}

#[tauri::command]
pub async fn export_preassembly_workspace(
    app: AppHandle,
    workspace_id: String,
    target_path: Option<String>,
) -> Result<PreassemblyExportResult> {
    run_package_task(app, move |state| {
        state.export_preassembly_workspace(&workspace_id, target_path)
    }).await
}

#[tauri::command]
pub fn delete_preassembly_workspace(
    state: State<'_, AppState>,
    workspace_id: String,
) -> Result<()> {
    state.delete_preassembly_workspace(&workspace_id)
}
