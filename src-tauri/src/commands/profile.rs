use crate::services::profile::{self, ai_key, models::ProfileResult};

/// Statistics over the backup in `output_dir`, plus the AI reading when a key is saved.
#[tauri::command]
pub async fn analyze_profile(
    output_dir: String,
    app: tauri::AppHandle,
) -> Result<ProfileResult, String> {
    profile::analyze(&output_dir, &app)
        .await
        .map_err(|error| format!("分析失败: {error}"))
}

/// Writes the profile report into the backup's directory; returns the file's path.
#[tauri::command]
pub async fn export_profile(output_dir: String, profile: ProfileResult) -> Result<String, String> {
    crate::services::export::profile::export(&output_dir, &profile)
        .await
        .map(|path| path.to_string_lossy().to_string())
        .map_err(|error| format!("导出画像分析失败: {error}"))
}

#[tauri::command]
pub async fn set_ai_key(key: String, app: tauri::AppHandle) -> Result<(), String> {
    if key.trim().is_empty() {
        return Err("密钥不能为空".to_string());
    }
    tokio::task::spawn_blocking(move || ai_key::save(&app, &key))
        .await
        .map_err(|error| error.to_string())?
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn clear_ai_key(app: tauri::AppHandle) {
    let _ = tokio::task::spawn_blocking(move || ai_key::clear(&app)).await;
}
