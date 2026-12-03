//! The session as the window sees it: signing in, and who is signed in.

use tauri::Manager;

use crate::models::UserProfile;
use crate::services::weibo::{self, session, SavedSession, WeiboApiClient};
use crate::state::AppState;

#[tauri::command]
pub async fn open_login_window(app: tauri::AppHandle) -> Result<(), String> {
    weibo::open_login_window(app).await
}

/// The saved session, when there is one.
#[tauri::command]
pub async fn get_saved_session(app: tauri::AppHandle) -> Option<SavedSession> {
    tokio::task::spawn_blocking(move || session::load(&app))
        .await
        .ok()
        .flatten()
}

/// The signed-in account, read from Weibo with the saved cookie so the window can show who is
/// logged in. `None` when nobody is.
#[tauri::command]
pub async fn get_current_user_info(app: tauri::AppHandle) -> Option<UserProfile> {
    let cookie = cookie_for_request(&app);
    if cookie.is_empty() {
        return None;
    }

    let user = WeiboApiClient::new(app.clone())
        .get_current_user_info_with_cookie(&cookie)
        .await
        .ok()?;
    session::save_user(&app, &user.uid, &user.screen_name);
    Some(user)
}

/// A blogger's profile, for the preview under the address field.
#[tauri::command]
pub async fn lookup_user_info(uid: String, app: tauri::AppHandle) -> Result<UserProfile, String> {
    let uid = uid.trim();
    if uid.is_empty() {
        return Err("用户ID不能为空".to_string());
    }
    let cookie = cookie_for_request(&app);
    if cookie.is_empty() {
        return Err("请先登录微博".to_string());
    }

    WeiboApiClient::new(app)
        .get_user_info_with_cookie(uid, &cookie)
        .await
        .map_err(|e| format!("获取博主信息失败: {e}"))
}

/// Makes `cookie` the session every request uses.
#[tauri::command]
pub fn set_cookie(cookie: String, app: tauri::AppHandle) {
    app.state::<AppState>().set_cookie(cookie);
}

/// Forgets the session, in memory and on disk.
#[tauri::command]
pub async fn clear_saved_cookie(app: tauri::AppHandle) {
    app.state::<AppState>().set_cookie(String::new());
    let _ = tokio::task::spawn_blocking(move || session::clear(&app)).await;
}

/// The cookie a request should use: the session in memory, or the saved one when the window has
/// not sent it yet (right after the app started).
fn cookie_for_request(app: &tauri::AppHandle) -> String {
    let cookie = app.state::<AppState>().get_cookie();
    if !cookie.is_empty() {
        return cookie;
    }
    session::load(app)
        .map(|saved| saved.cookie)
        .unwrap_or_default()
}
