//! The signed-in session, kept in `cookie.json` in the app's data directory between runs.
//!
//! The file holds the cookie and, once known, the uid and screen name of the account it belongs
//! to. It is written atomically and readable by its owner only: it is a login.

use std::fs;
use std::path::PathBuf;

use tauri::{AppHandle, Manager, Runtime};

const SESSION_FILE_NAME: &str = "cookie.json";

#[derive(serde::Serialize, serde::Deserialize, Clone, Default)]
pub struct SavedSession {
    pub cookie: String,
    #[serde(default)]
    pub uid: Option<String>,
    #[serde(default)]
    pub screen_name: Option<String>,
}

/// The saved session, or `None` when there is none or its cookie is blank.
pub fn load<R: Runtime>(app: &AppHandle<R>) -> Option<SavedSession> {
    let path = session_file_path(app)?;
    let content = fs::read_to_string(path).ok()?;
    let session: SavedSession = serde_json::from_str(&content).ok()?;
    (!session.cookie.trim().is_empty()).then_some(session)
}

/// Stores a new cookie. The account it belongs to is only known later, so the uid and screen
/// name of the session it replaces are kept when the cookie is the same, and dropped otherwise.
pub fn save_cookie<R: Runtime>(app: &AppHandle<R>, cookie: &str) {
    let same_cookie = load(app).filter(|saved| saved.cookie == cookie);
    let session = SavedSession {
        cookie: cookie.to_string(),
        uid: same_cookie.as_ref().and_then(|saved| saved.uid.clone()),
        screen_name: same_cookie.and_then(|saved| saved.screen_name),
    };
    write(app, &session);
}

/// Records which account the saved cookie belongs to.
pub fn save_user<R: Runtime>(app: &AppHandle<R>, uid: &str, screen_name: &str) {
    if let Some(mut session) = load(app) {
        session.uid = Some(uid.to_string());
        session.screen_name = Some(screen_name.to_string());
        write(app, &session);
    }
}

pub fn clear<R: Runtime>(app: &AppHandle<R>) {
    if let Some(path) = session_file_path(app) {
        let _ = fs::remove_file(path);
    }
}

fn session_file_path<R: Runtime>(app: &AppHandle<R>) -> Option<PathBuf> {
    app.path()
        .app_data_dir()
        .ok()
        .map(|dir| dir.join(SESSION_FILE_NAME))
}

/// Written to a temporary file first and renamed into place, so a crash never leaves a half
/// session behind. The temporary file is private from the first byte.
fn write<R: Runtime>(app: &AppHandle<R>, session: &SavedSession) {
    let Some(path) = session_file_path(app) else {
        log::warn!("could not locate app_data_dir; session not persisted");
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let Ok(content) = serde_json::to_string_pretty(session) else {
        return;
    };
    let tmp_path = path.with_extension("json.tmp");
    let write_private = || {
        use std::io::Write as _;
        let mut options = fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&tmp_path)?;
        file.write_all(content.as_bytes())
    };
    if write_private().is_err() {
        let _ = fs::remove_file(&tmp_path);
        return;
    }
    if fs::rename(&tmp_path, &path).is_err() {
        // Windows does not rename over an existing file.
        let _ = fs::remove_file(&path);
        if fs::rename(&tmp_path, &path).is_err() {
            let _ = fs::remove_file(&tmp_path);
        }
    }
}
