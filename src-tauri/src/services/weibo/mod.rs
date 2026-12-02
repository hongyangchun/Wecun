//! Talking to Weibo: the endpoints the app reads, who is signed in, the saved session, and the
//! sign-in window. Everything that sends a request to Weibo lives in this module, so the one
//! request per second pacing in `AppState` covers all of them.

use tauri::{AppHandle, Runtime};

use crate::error::AppError;
use crate::models::{
    RawFavProfile, RawLongText, RawPost, RawSearchProfile, RawUserInfo, UserProfile,
};
use crate::services::source::WeiboSource;

mod current_user;
pub(crate) mod http;
mod login_window;
pub mod session;

pub use http::is_auth_invalid_response;
pub use login_window::open_login_window;
pub use session::SavedSession;

use http::WeiboHttp;

/// Reads the Weibo endpoints the app needs with the session in `AppState`.
pub struct WeiboApiClient<R: Runtime> {
    http: WeiboHttp<R>,
}

impl<R: Runtime> WeiboApiClient<R> {
    pub fn new(app: AppHandle<R>) -> Self {
        Self {
            http: WeiboHttp::new(app),
        }
    }

    /// A blogger's profile, read with a cookie the caller supplies rather than the session.
    pub async fn get_user_info_with_cookie(
        &self,
        uid: &str,
        cookie: &str,
    ) -> Result<UserProfile, AppError> {
        let raw: RawUserInfo = self
            .http
            .get_json_with_cookie("/ajax/profile/info", &[("uid", uid.to_string())], cookie)
            .await?;
        Ok(UserProfile {
            uid: raw.data.user.id.to_string(),
            screen_name: raw.data.user.screen_name,
        })
    }
}

impl<R: Runtime> WeiboSource for WeiboApiClient<R> {
    async fn get_user_info(&self, uid: &str) -> Result<UserProfile, AppError> {
        let raw: RawUserInfo = self
            .http
            .get_json("/ajax/profile/info", &[("uid", uid.to_string())])
            .await?;
        Ok(UserProfile {
            uid: raw.data.user.id.to_string(),
            screen_name: raw.data.user.screen_name,
        })
    }

    async fn fetch_posts_page(
        &self,
        uid: &str,
        page: i64,
    ) -> Result<(Vec<RawPost>, i64), AppError> {
        let query = [("uid", uid.to_string()), ("page", page.to_string())];
        let raw: RawSearchProfile = self
            .http
            .get_json("/ajax/statuses/searchProfile", &query)
            .await?;

        let list = raw.data.list.unwrap_or_default();
        let total = raw.data.total.unwrap_or(0);

        log::debug!(
            "profile page {page}: {} posts, Weibo reports {total} in total",
            list.len()
        );

        Ok((list, total))
    }

    async fn fetch_favorites_page(&self, page: i64) -> Result<(Vec<RawPost>, i64), AppError> {
        let query = [("page", page.to_string())];
        let raw: RawFavProfile = self
            .http
            .get_json("/ajax/favorites/all_fav", &query)
            .await?;

        // Weibo reports no total for favorites. -1 while there are posts means "keep going"; the
        // pipeline shows no percentage for it.
        let list = raw.data.unwrap_or_default();
        let total = if list.is_empty() { 0 } else { -1 };
        Ok((list, total))
    }

    async fn get_long_text(&self, mblogid: &str) -> Result<Option<String>, AppError> {
        let raw: RawLongText = self
            .http
            .get_json("/ajax/statuses/longtext", &[("id", mblogid.to_string())])
            .await?;

        if !raw.data.long_text_content.is_empty() {
            return Ok(Some(raw.data.long_text_content));
        }
        if let Some(raw_text) = raw.data.raw_text {
            if !raw_text.is_empty() {
                return Ok(Some(raw_text));
            }
        }

        Ok(None)
    }
}
