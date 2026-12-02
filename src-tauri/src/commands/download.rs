use tauri::{Emitter, State};

use crate::error::AppError;
use crate::events;
use crate::models::{DownloadRequest, ProgressEvent, ProgressPhase, SourceType};
use crate::services::pipeline::{self, DownloadOutcome};
use crate::state::AppState;

#[tauri::command]
pub async fn start_download(
    request: DownloadRequest,
    state: State<'_, AppState>,
    app: tauri::AppHandle,
) -> Result<DownloadOutcome, String> {
    if request.source_type == SourceType::Profile && request.uid.trim().is_empty() {
        return Err("用户ID不能为空".to_string());
    }
    if state.get_cookie().is_empty() {
        return Err("请先登录微博".to_string());
    }
    if request.output_dir.is_empty() {
        return Err("请选择保存目录".to_string());
    }

    // Downloads share the cancel flag and the checkpoint file, so only one may run.
    let Some(_run_guard) = state.try_begin_run() else {
        return Err("已有下载任务正在进行".to_string());
    };

    let outcome = match pipeline::run(&request, &state, &app).await {
        Ok(outcome) => outcome,
        Err(AppError::Cancelled) => return Err("已取消下载".to_string()),
        Err(e) => return Err(format!("下载失败: {e}")),
    };

    // The walk reported its own progress; this is the completion the result screen waits for.
    let _ = app.emit(
        events::DOWNLOAD_PROGRESS,
        ProgressEvent::new(
            ProgressPhase::Complete,
            outcome.saved,
            outcome.saved,
            &outcome.summary(),
        ),
    );

    Ok(outcome)
}

#[tauri::command]
pub fn cancel_download(state: State<'_, AppState>) {
    state.cancel();
}
