use tauri::Emitter;

use crate::error::AppError;
use crate::events;
use crate::models::{ExportRequest, ProgressEvent, ProgressPhase};
use crate::services::{cache, export};

#[tauri::command]
pub async fn export_posts(request: ExportRequest, app: tauri::AppHandle) -> Result<String, String> {
    let bundle = cache::load_cache_bundle(&request.output_dir)
        .await
        .map_err(|e| match e {
            AppError::Io(ref io_err) if io_err.kind() == std::io::ErrorKind::NotFound => {
                "找不到缓存文件，请先完成下载".to_string()
            }
            AppError::Parse(_) => "缓存文件已损坏，请重新下载".to_string(),
            other => format!("读取缓存失败: {other}"),
        })?;

    if bundle.posts.is_empty() {
        return Err("没有可导出的微博数据".to_string());
    }

    let label = export::format_label(&request.export_format);
    let _ = app.emit(
        events::DOWNLOAD_PROGRESS,
        ProgressEvent::new(
            ProgressPhase::Exporting,
            1,
            1,
            &format!("正在导出 {label}..."),
        ),
    );

    let count = bundle.posts.len();
    export::export_posts(
        &bundle.posts,
        &request.output_dir,
        &bundle.export_context,
        request.export_format,
    )
    .await
    .map_err(|e| format!("导出{label}失败: {e}"))?;

    let _ = app.emit(
        events::DOWNLOAD_PROGRESS,
        ProgressEvent::new(ProgressPhase::Complete, count, count, "导出完成！"),
    );

    Ok(format!("导出完成！已生成 {label}"))
}

/// The finished backup in `output_dir`, when there is one, so the UI can offer to update or
/// export it instead of downloading everything again.
#[tauri::command]
pub async fn inspect_backup(output_dir: String) -> Option<crate::models::BackupMeta> {
    cache::inspect_backup(&output_dir).await
}
