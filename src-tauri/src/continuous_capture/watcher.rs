use super::{ContinuousCaptureManager, DEFAULT_IDLE_TIMEOUT};
use super::store::NewDraft;
use crate::clipboard::{self, clipboard_sequence_number};
use crate::commands::AppState;
use crate::db::now;
use crate::error::Result;
use crate::models::{CaptureContentKind, CaptureSessionStatus};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};

const TICK: Duration = Duration::from_millis(150);
const SETTLE: Duration = Duration::from_millis(280);
const MAX_SETTLE: Duration = Duration::from_millis(900);
const MAX_BUSY_RETRIES: u8 = 3;
const IGNORED: &str = "已忽略纯文本或非素材内容";

struct PendingChange {
    first: Instant,
    latest: Instant,
    busy_retries: u8,
}

enum Observation {
    Drafts(Vec<NewDraft>),
    Ignored,
    Busy,
}

fn read_clipboard(capture_images: bool) -> Result<Observation> {
    match clipboard::capture() {
        Ok(rtf) => Ok(Observation::Drafts(vec![NewDraft::rtf(rtf)])),
        Err(error) if error.code == "CLIPBOARD_BUSY" => Ok(Observation::Busy),
        Err(error) if error.code == "CLIPBOARD_NO_RTF" => {
            if !capture_images {
                return Ok(Observation::Ignored);
            }
            match clipboard::image::capture_pure_images() {
                Ok(images) if images.is_empty() => Ok(Observation::Ignored),
                Ok(images) => Ok(Observation::Drafts(images.into_iter().map(NewDraft::image).collect())),
                Err(error) if error.code == "CLIPBOARD_NO_IMAGE" => Ok(Observation::Ignored),
                Err(error) if error.code == "CLIPBOARD_BUSY" => Ok(Observation::Busy),
                Err(error) => Err(error),
            }
        }
        Err(error) => Err(error),
    }
}

impl ContinuousCaptureManager {
    pub(super) fn watch(&self, app: AppHandle) {
        let state = app.state::<AppState>();
        let mut epoch = None;
        let mut last_sequence = 0;
        let mut pending: Option<PendingChange> = None;
        let mut wait = TICK;

        let Ok(mut session) = self.lock() else { return };
        loop {
            if session.view.status != CaptureSessionStatus::Capturing {
                let Ok(guard) = self.wake.wait(session) else { return };
                session = guard;
                continue;
            }
            if epoch != Some(session.epoch) {
                epoch = Some(session.epoch);
                last_sequence = session.initial_sequence;
                pending = None;
                wait = TICK;
            }

            let idle_timeout = Duration::from_secs(session.view.idle_timeout_secs);
            let remaining = idle_timeout.saturating_sub(session.last_activity.elapsed());
            if remaining.is_zero() {
                session.view.status = CaptureSessionStatus::Paused;
                let seconds = session.view.idle_timeout_secs;
                session.view.auto_paused_reason = Some(if seconds == DEFAULT_IDLE_TIMEOUT {
                    "超过 15 分钟未采集，已自动暂停以保护剪贴板隐私".into()
                } else {
                    format!("超过 {seconds} 秒未采集，已自动暂停以保护剪贴板隐私")
                });
                let _ = self.publish(&app, &state, &mut session);
                continue;
            }

            let Ok((guard, _)) = self.wake.wait_timeout(session, wait.min(remaining)) else { return };
            session = guard;
            if session.view.status != CaptureSessionStatus::Capturing
                || epoch != Some(session.epoch)
                || session.last_activity.elapsed() >= Duration::from_secs(session.view.idle_timeout_secs)
            {
                continue;
            }

            let sequence = clipboard_sequence_number();
            let current = Instant::now();
            if sequence != last_sequence {
                last_sequence = sequence;
                if clipboard::is_self_write(sequence) {
                    pending = None;
                } else {
                    let change = pending.get_or_insert(PendingChange {
                        first: current,
                        latest: current,
                        busy_retries: 0,
                    });
                    change.latest = current;
                    change.busy_retries = 0;
                }
            }
            wait = TICK;
            let Some(change) = pending.as_ref() else { continue };
            let settle_time = SETTLE.saturating_sub(current.duration_since(change.latest))
                .min(MAX_SETTLE.saturating_sub(current.duration_since(change.first)));
            if !settle_time.is_zero() {
                wait = wait.min(settle_time);
                continue;
            }

            let current_busy_retries = change.busy_retries;
            pending = None;
            if clipboard::is_self_write(sequence) {
                continue;
            }

            let capture_images = session.view.capture_images;
            drop(session);
            let observation = read_clipboard(capture_images);
            let Ok(guard) = self.lock() else { return };
            session = guard;
            if session.view.status != CaptureSessionStatus::Capturing
                || epoch != Some(session.epoch)
                || session.last_activity.elapsed() >= Duration::from_secs(session.view.idle_timeout_secs)
                || clipboard_sequence_number() != sequence
                || clipboard::is_self_write(sequence)
            {
                continue;
            }

            let notice = match observation {
                Ok(Observation::Drafts(drafts)) => {
                    let first = &drafts[0].item;
                    let pure_image = first.content_kind == CaptureContentKind::PureImage;
                    if pure_image && !session.view.capture_images {
                        IGNORED.into()
                    } else {
                        let title = first.title.clone();
                        let saved = (|| -> Result<bool> {
                            let store = session.store(&self.path)?;
                            let existing = store.list()?;
                            let duplicate = drafts.iter().any(|draft| {
                                existing.iter().any(|item| item.content_hash == draft.item.content_hash)
                            });
                            store.insert(drafts)?;
                            Ok(duplicate)
                        })();
                        match saved {
                            Ok(duplicate) => {
                                session.last_activity = Instant::now();
                                session.view.last_activity_at = Some(now());
                                match (pure_image, duplicate) {
                                    (true, true) => "已采集图片（本次采集中已有相同内容）".into(),
                                    (true, false) => "已采集图片".into(),
                                    (false, true) => format!("已采集：{title}（本次采集中已有相同内容）"),
                                    (false, false) => format!("已采集：{title}"),
                                }
                            }
                            Err(error) => format!("保存采集条目失败：{}", error.message),
                        }
                    }
                }
                Ok(Observation::Ignored) => IGNORED.into(),
                Ok(Observation::Busy) if current_busy_retries >= MAX_BUSY_RETRIES => {
                    "剪贴板持续被占用，本次未能采集。请重新复制该条素材。".into()
                }
                Ok(Observation::Busy) => {
                    let now_inst = Instant::now();
                    pending = Some(PendingChange {
                        first: now_inst,
                        latest: now_inst,
                        busy_retries: current_busy_retries + 1,
                    });
                    continue;
                }
                Err(error) => format!("读取剪贴板失败：{}", error.message),
            };
            session.view.last_capture_notice = Some(notice);
            let _ = self.publish(&app, &state, &mut session);
        }
    }
}
