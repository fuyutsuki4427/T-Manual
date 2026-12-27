mod commit;
mod heuristics;
mod store;
mod watcher;

#[cfg(test)]
mod tests;

use crate::clipboard::clipboard_sequence_number;
use crate::commands::AppState;
use crate::error::{AppError, Result};
use crate::models::*;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Instant;
use store::CaptureStore;
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, WebviewUrl, WebviewWindowBuilder, WindowEvent};

const UPDATED: &str = "continuous-capture://updated";
const FLOATING_LABEL: &str = "capture-floating";
const DEFAULT_IDLE_TIMEOUT: u64 = 900;

pub(crate) struct ContinuousCaptureManager {
    session: Mutex<Session>,
    wake: Condvar,
    windows: Mutex<()>,
    path: PathBuf,
}

struct Session {
    view: ContinuousCaptureStateDto,
    store: Option<CaptureStore>,
    watcher_started: bool,
    epoch: u64,
    initial_sequence: u32,
    last_activity: Instant,
    floating_generation: u64,
}

impl Session {
    fn store(&mut self, path: &Path) -> Result<&CaptureStore> {
        if self.store.is_none() {
            self.store = Some(CaptureStore::open(path)?);
        }
        Ok(self.store.as_ref().expect("capture store initialized"))
    }

    fn begin(&mut self) {
        self.epoch = self.epoch.wrapping_add(1);
        self.initial_sequence = clipboard_sequence_number();
        self.last_activity = Instant::now();
        self.view.status = CaptureSessionStatus::Capturing;
        self.view.auto_paused_reason = None;
    }
}

impl ContinuousCaptureManager {
    pub fn new(data_dir: &Path) -> Self {
        Self {
            session: Mutex::new(Session {
                view: ContinuousCaptureStateDto {
                    status: CaptureSessionStatus::Idle,
                    target: WorkspaceTarget::Master,
                    capture_images: true,
                    floating_open: false,
                    idle_timeout_secs: DEFAULT_IDLE_TIMEOUT,
                    last_activity_at: None,
                    auto_paused_reason: None,
                    last_capture_notice: None,
                    items: Vec::new(),
                },
                store: None,
                watcher_started: false,
                epoch: 0,
                initial_sequence: 0,
                last_activity: Instant::now(),
                floating_generation: 0,
            }),
            wake: Condvar::new(),
            windows: Mutex::new(()),
            path: data_dir.join("capture_staging.db"),
        }
    }

    fn lock(&self) -> Result<MutexGuard<'_, Session>> {
        self.session.lock().map_err(|_| AppState::database_lock_error())
    }

    fn snapshot(&self, state: &AppState, session: &mut Session) -> Result<ContinuousCaptureStateDto> {
        let mut view = session.view.clone();
        view.items = session.store(&self.path)?.list()?;
        if !view.items.is_empty() {
            let hashes: Vec<_> = view.items.iter().map(|item| item.content_hash.clone()).collect();
            match state.with_db_read(&view.target, |db| db.find_nodes_by_fragment_hashes(&hashes)) {
                Ok(matches) => {
                    for item in &mut view.items {
                        if let Some(nodes) = matches.get(&item.content_hash) {
                            item.duplicate_in_library.clone_from(nodes);
                        }
                    }
                }
                Err(error) if error.code == "WORKSPACE_NOT_FOUND" => {}
                Err(error) => return Err(error),
            }
        }
        Ok(view)
    }

    fn publish(
        &self,
        app: &AppHandle,
        state: &AppState,
        session: &mut Session,
    ) -> Result<ContinuousCaptureStateDto> {
        let view = self.snapshot(state, session)?;
        app.emit(UPDATED, &view).map_err(window_error)?;
        Ok(view)
    }

    pub fn get_state(&self, state: &AppState, target: Option<WorkspaceTarget>) -> Result<ContinuousCaptureStateDto> {
        let mut session = self.lock()?;
        if let Some(target) = target {
            if session.view.status == CaptureSessionStatus::Idle && state.with_db_read(&target, |_| Ok(())).is_ok() {
                session.view.target = target;
            }
        }
        self.snapshot(state, &mut session)
    }

    pub fn start(
        self: &Arc<Self>,
        app: &AppHandle,
        state: &AppState,
        target: WorkspaceTarget,
        capture_images: Option<bool>,
        idle_timeout_secs: Option<u64>,
    ) -> Result<ContinuousCaptureStateDto> {
        let mut session = self.lock()?;
        session.store(&self.path)?;
        Self::set_options(state, &mut session, Some(target), capture_images, idle_timeout_secs)?;
        if !session.watcher_started {
            let manager = Arc::clone(self);
            let app = app.clone();
            std::thread::Builder::new().name("continuous-capture".into())
                .spawn(move || manager.watch(app))?;
            session.watcher_started = true;
        }
        session.begin();
        self.wake.notify_one();
        self.publish(app, state, &mut session)
    }

    pub fn pause(&self, app: &AppHandle, state: &AppState) -> Result<ContinuousCaptureStateDto> {
        let mut session = self.lock()?;
        if session.view.status == CaptureSessionStatus::Capturing {
            session.view.status = CaptureSessionStatus::Paused;
            session.view.auto_paused_reason = None;
            self.wake.notify_one();
            return self.publish(app, state, &mut session);
        }
        self.snapshot(state, &mut session)
    }

    pub fn resume(&self, app: &AppHandle, state: &AppState) -> Result<ContinuousCaptureStateDto> {
        let mut session = self.lock()?;
        if session.view.status == CaptureSessionStatus::Paused {
            session.begin();
            self.wake.notify_one();
            return self.publish(app, state, &mut session);
        }
        self.snapshot(state, &mut session)
    }

    fn set_options(
        state: &AppState,
        session: &mut Session,
        target: Option<WorkspaceTarget>,
        capture_images: Option<bool>,
        idle_timeout_secs: Option<u64>,
    ) -> Result<()> {
        if idle_timeout_secs == Some(0) {
            return Err(AppError::invalid("自动暂停时间必须大于 0 秒"));
        }
        if let Some(target) = target {
            state.with_db_read(&target, |_| Ok(()))?;
            session.view.target = target;
        }
        if let Some(capture_images) = capture_images {
            session.view.capture_images = capture_images;
        }
        if let Some(seconds) = idle_timeout_secs {
            session.view.idle_timeout_secs = seconds;
        }
        Ok(())
    }

    pub fn options(
        &self,
        app: &AppHandle,
        state: &AppState,
        target: Option<WorkspaceTarget>,
        capture_images: Option<bool>,
        idle_timeout_secs: Option<u64>,
    ) -> Result<ContinuousCaptureStateDto> {
        let mut session = self.lock()?;
        Self::set_options(state, &mut session, target, capture_images, idle_timeout_secs)?;
        self.wake.notify_one();
        self.publish(app, state, &mut session)
    }

    pub fn stop(
        &self,
        app: &AppHandle,
        state: &AppState,
        close_floating: bool,
        focus_main: bool,
        open_workbench: bool,
    ) -> Result<ContinuousCaptureStateDto> {
        {
            let mut session = self.lock()?;
            session.view.status = CaptureSessionStatus::Idle;
            session.view.auto_paused_reason = None;
            self.wake.notify_one();
            self.publish(app, state, &mut session)?;
        }
        if close_floating {
            self.toggle_floating(app, state, Some(false))?;
        }
        if focus_main {
            if let Some(main) = app.get_webview_window("main") {
                main.unminimize().map_err(window_error)?;
                main.show().map_err(window_error)?;
                main.set_focus().map_err(window_error)?;
            }
        }
        let view = self.get_state(state, None)?;
        if open_workbench {
            app.emit("continuous-capture://open-workbench", &view).map_err(window_error)?;
        }
        Ok(view)
    }

    pub fn toggle_floating(
        &self,
        app: &AppHandle,
        state: &AppState,
        open: Option<bool>,
    ) -> Result<ContinuousCaptureStateDto> {
        let _windows = self.windows.lock().map_err(|_| AppState::database_lock_error())?;
        if let Some(window) = app.get_webview_window(FLOATING_LABEL) {
            if !open.unwrap_or(false) {
                let generation = self.lock()?.floating_generation;
                window.close().map_err(window_error)?;
                self.floating_closed(app, generation);
            }
            return self.get_state(state, None);
        }
        if open == Some(false) {
            return self.get_state(state, None);
        }

        let mut builder = WebviewWindowBuilder::new(
            app,
            FLOATING_LABEL,
            WebviewUrl::App("index.html?mode=capture".into()),
        )
        .title("T-Manual · 连续采集")
        .inner_size(340.0, 480.0)
        .min_inner_size(290.0, 320.0)
        .always_on_top(true)
        .decorations(false)
        .resizable(true)
        .focused(false)
        .visible(false);
        let position = app.primary_monitor().ok().flatten().map(|monitor| {
            let work = monitor.work_area();
            let scale = monitor.scale_factor();
            let horizontal_space = (f64::from(work.size.width) - 356.0 * scale).max(0.0);
            let vertical_space = (f64::from(work.size.height) - 480.0 * scale).max(0.0);
            PhysicalPosition::new(
                work.position.x + horizontal_space.round() as i32,
                work.position.y + (72.0 * scale).min(vertical_space).round() as i32,
            )
        });
        if position.is_none() {
            builder = builder.center();
        }
        let window = builder.build().map_err(window_error)?;
        if let Some(position) = position {
            let _ = window.set_position(position);
        }
        let generation = {
            let mut session = self.lock()?;
            session.floating_generation = session.floating_generation.wrapping_add(1);
            session.view.floating_open = true;
            session.floating_generation
        };
        let handle = app.clone();
        window.on_window_event(move |event| {
            if matches!(event, WindowEvent::Destroyed | WindowEvent::CloseRequested { .. }) {
                handle.state::<AppState>().capture.floating_closed(&handle, generation);
            }
        });
        if let Err(error) = window.show() {
            let _ = window.destroy();
            self.floating_closed(app, generation);
            return Err(window_error(error));
        }
        self.publish(app, state, &mut *self.lock()?)
    }

    fn floating_closed(&self, app: &AppHandle, generation: u64) {
        if let Ok(mut session) = self.lock() {
            if session.floating_generation != generation || !session.view.floating_open {
                return;
            }
            let state = app.state::<AppState>();
            session.view.floating_open = false;
            if session.view.status == CaptureSessionStatus::Capturing {
                session.view.status = CaptureSessionStatus::Paused;
                self.wake.notify_one();
            }
            let _ = self.publish(app, &state, &mut session);
        }
    }

    fn edit(
        &self,
        app: &AppHandle,
        state: &AppState,
        operation: impl FnOnce(&CaptureStore) -> Result<()>,
    ) -> Result<ContinuousCaptureStateDto> {
        let mut session = self.lock()?;
        operation(session.store(&self.path)?)?;
        self.publish(app, state, &mut session)
    }

    pub fn undo(&self, app: &AppHandle, state: &AppState) -> Result<ContinuousCaptureStateDto> {
        self.edit(app, state, CaptureStore::undo)
    }

    pub fn delete(&self, app: &AppHandle, state: &AppState, ids: Vec<String>) -> Result<ContinuousCaptureStateDto> {
        self.edit(app, state, |store| store.delete(&ids))
    }

    pub fn clear(&self, app: &AppHandle, state: &AppState) -> Result<ContinuousCaptureStateDto> {
        let mut session = self.lock()?;
        session.store(&self.path)?.clear()?;
        if session.view.status != CaptureSessionStatus::Idle {
            session.view.status = CaptureSessionStatus::Idle;
            session.view.auto_paused_reason = None;
            self.wake.notify_one();
        }
        session.view.last_capture_notice = None;
        self.publish(app, state, &mut session)
    }

    pub fn update(&self, app: &AppHandle, state: &AppState, mut input: UpdateCaptureItemInput) -> Result<ContinuousCaptureStateDto> {
        let mut session = self.lock()?;
        if input.bind_target_key.is_none() && input.bind_to_node_id.is_some() {
            let target = &session.view.target;
            input.bind_target_key = Some(state.with_db_read(target, |db| db.target_key(target))?);
        }
        if input.attach_target_key.is_none() && input.attach_to_node_id.is_some() {
            let target = &session.view.target;
            input.attach_target_key = Some(state.with_db_read(target, |db| db.target_key(target))?);
        }
        session.store(&self.path)?.update(input)?;
        self.publish(app, state, &mut session)
    }

    pub fn batch_update(&self, app: &AppHandle, state: &AppState, mut input: BatchUpdateCaptureItemsInput) -> Result<ContinuousCaptureStateDto> {
        let mut session = self.lock()?;
        let has_bind = input.bind_to_node_id.is_some()
            || input.bind_assignments.as_ref().is_some_and(|a| a.iter().any(|x| x.node_id.is_some()));
        if input.bind_target_key.is_none() && has_bind {
            let target = &session.view.target;
            input.bind_target_key = Some(state.with_db_read(target, |db| db.target_key(target))?);
        }
        session.store(&self.path)?.batch_update(input)?;
        self.publish(app, state, &mut session)
    }

    pub fn reorder(&self, app: &AppHandle, state: &AppState, ids: Vec<String>) -> Result<ContinuousCaptureStateDto> {
        self.edit(app, state, |store| store.reorder(ids))
    }

    pub fn infer(&self, app: &AppHandle, state: &AppState) -> Result<ContinuousCaptureStateDto> {
        self.edit(app, state, CaptureStore::auto_infer)
    }

    pub fn preview(&self, id: &str) -> Result<CaptureItemPreviewDto> {
        self.lock()?.store(&self.path)?.preview(id)
    }
}

fn window_error(error: tauri::Error) -> AppError {
    AppError::new("CONTINUOUS_CAPTURE_ERROR", error.to_string())
}
