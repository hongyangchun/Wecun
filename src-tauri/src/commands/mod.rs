//! The commands the window can invoke. Each one checks its arguments, calls a service, and turns
//! the result into what the IPC boundary needs: plain strings for errors, events for progress.
//! Business logic lives in `crate::services`.

pub mod app;
pub mod download;
pub mod export;
pub mod profile;
pub mod session;

pub use app::get_log_dir;
pub use download::{cancel_download, start_download};
pub use export::{export_posts, inspect_backup};
pub use profile::{analyze_profile, clear_ai_key, export_profile, set_ai_key};
pub use session::{
    clear_saved_cookie, get_current_user_info, get_saved_session, lookup_user_info,
    open_login_window, set_cookie,
};
