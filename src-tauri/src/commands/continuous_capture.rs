use super::AppState;
use crate::error::Result;
use crate::models::*;
use tauri::{AppHandle, State};

#[tauri::command]
pub fn get_continuous_capture_state(
    state: State<'_, AppState>,
    target: Option<WorkspaceTarget>,
) -> Result<ContinuousCaptureStateDto> {
    state.capture.get_state(&state, target)
}

#[tauri::command]
pub async fn start_continuous_capture(
    app: AppHandle,
    state: State<'_, AppState>,
    target: WorkspaceTarget,
    capture_images: Option<bool>,
    idle_timeout_secs: Option<u64>,
    open_floating: Option<bool>,
) -> Result<ContinuousCaptureStateDto> {
    let view = state.capture.start(&app, &state, target, capture_images, idle_timeout_secs)?;
    if open_floating.unwrap_or(true) {
        state.capture.toggle_floating(&app, &state, Some(true))
    } else {
        Ok(view)
    }
}

#[tauri::command]
pub fn pause_continuous_capture(app: AppHandle, state: State<'_, AppState>) -> Result<ContinuousCaptureStateDto> {
    state.capture.pause(&app, &state)
}

#[tauri::command]
pub fn resume_continuous_capture(app: AppHandle, state: State<'_, AppState>) -> Result<ContinuousCaptureStateDto> {
    state.capture.resume(&app, &state)
}

#[tauri::command]
pub async fn stop_continuous_capture(
    app: AppHandle,
    state: State<'_, AppState>,
    close_floating: Option<bool>,
    focus_main: Option<bool>,
    open_workbench: Option<bool>,
) -> Result<ContinuousCaptureStateDto> {
    state.capture.stop(
        &app,
        &state,
        close_floating.unwrap_or(true),
        focus_main.unwrap_or(false),
        open_workbench.unwrap_or(false),
    )
}

#[tauri::command]
pub fn set_continuous_capture_options(
    app: AppHandle,
    state: State<'_, AppState>,
    target: Option<WorkspaceTarget>,
    capture_images: Option<bool>,
    idle_timeout_secs: Option<u64>,
) -> Result<ContinuousCaptureStateDto> {
    state.capture.options(&app, &state, target, capture_images, idle_timeout_secs)
}

#[tauri::command]
pub async fn toggle_capture_floating_window(
    app: AppHandle,
    state: State<'_, AppState>,
    open: Option<bool>,
) -> Result<ContinuousCaptureStateDto> {
    state.capture.toggle_floating(&app, &state, open)
}

#[tauri::command]
pub fn undo_last_capture_item(app: AppHandle, state: State<'_, AppState>) -> Result<ContinuousCaptureStateDto> {
    state.capture.undo(&app, &state)
}

#[tauri::command]
pub fn delete_capture_items(app: AppHandle, state: State<'_, AppState>, ids: Vec<String>) -> Result<ContinuousCaptureStateDto> {
    state.capture.delete(&app, &state, ids)
}

#[tauri::command]
pub fn clear_capture_session(app: AppHandle, state: State<'_, AppState>) -> Result<ContinuousCaptureStateDto> {
    state.capture.clear(&app, &state)
}

#[tauri::command]
pub fn update_capture_item(
    app: AppHandle,
    state: State<'_, AppState>,
    input: UpdateCaptureItemInput,
) -> Result<ContinuousCaptureStateDto> {
    state.capture.update(&app, &state, input)
}

#[tauri::command]
pub fn batch_update_capture_items(
    app: AppHandle,
    state: State<'_, AppState>,
    input: BatchUpdateCaptureItemsInput,
) -> Result<ContinuousCaptureStateDto> {
    state.capture.batch_update(&app, &state, input)
}

#[tauri::command]
pub fn reorder_capture_items(app: AppHandle, state: State<'_, AppState>, ids: Vec<String>) -> Result<ContinuousCaptureStateDto> {
    state.capture.reorder(&app, &state, ids)
}

#[tauri::command]
pub fn auto_infer_capture_hierarchy(app: AppHandle, state: State<'_, AppState>) -> Result<ContinuousCaptureStateDto> {
    state.capture.infer(&app, &state)
}

#[tauri::command]
pub fn get_capture_item_preview(state: State<'_, AppState>, id: String) -> Result<CaptureItemPreviewDto> {
    state.capture.preview(&id)
}

#[tauri::command]
pub async fn commit_capture_session(
    app: AppHandle,
    input: CommitCaptureSessionInput,
) -> Result<CommitCaptureResult> {
    if input.review.is_none() || input.item_ids.is_none() {
        return Err(crate::error::AppError::invalid("请在整理台复核目标工作区和本次入库条目。"));
    }
    super::run_blocking(app.clone(), move |state| state.capture.commit(Some(&app), state, input)).await
}
