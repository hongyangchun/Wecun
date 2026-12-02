//! Names of the events the backend sends to the window.
//!
//! The frontend listens for the same strings in `src/lib/tauri-bridge.ts`; `npm run check:arch`
//! fails when the two lists disagree, so a renamed event cannot ship half-done.

/// A [`crate::models::ProgressEvent`]: how far a download or export has got, or a retry to log.
pub const DOWNLOAD_PROGRESS: &str = "download-progress";
/// The sign-in window captured a session cookie.
pub const COOKIE_RECEIVED: &str = "cookie-received";
/// Weibo rejected the session; the user has to sign in again.
pub const LOGIN_INVALID: &str = "login-invalid";
/// The sign-in window was closed without signing in.
pub const LOGIN_WINDOW_CLOSED: &str = "login-window-closed";
