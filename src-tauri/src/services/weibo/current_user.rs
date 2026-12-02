//! Finding out which account a cookie belongs to. The app needs the uid to name favorites backups
//! and to offer "back up myself", and the screen name to show who is signed in.
//!
//! Weibo has no single endpoint that answers this for a web session, so three are tried in turn.

use tauri::Runtime;

use crate::error::AppError;
use crate::models::UserProfile;

use super::WeiboApiClient;

impl<R: Runtime> WeiboApiClient<R> {
    /// Who is signed in with `cookie`.
    ///
    /// 1. `m.weibo.cn/api/config` names the signed-in uid, and `/ajax/profile/info` turns it into
    ///    a profile.
    /// 2. The weibo.com home page embeds the uid in its `$CONFIG`.
    /// 3. `/ajax/config/info`, an older endpoint, carries either the uid or a whole user.
    ///
    /// When a uid is found but no screen name, the uid stands in for the name.
    pub async fn get_current_user_info_with_cookie(
        &self,
        cookie: &str,
    ) -> Result<UserProfile, AppError> {
        if cookie.trim().is_empty() {
            return Err(AppError::NotLoggedIn);
        }

        if let Some(uid) = self.uid_from_mobile_config(cookie).await {
            return Ok(self.profile_or_placeholder(&uid, cookie).await);
        }

        if let Some(uid) = self.uid_from_weibo_home(cookie).await {
            return Ok(self.profile_or_placeholder(&uid, cookie).await);
        }

        if let Ok(config) = self
            .http
            .get_json_with_cookie::<ConfigInfo>("/ajax/config/info", &[], cookie)
            .await
        {
            let user = config.data.user;
            let uid = config
                .data
                .uid
                .or_else(|| user.as_ref().and_then(|u| u.id.map(|id| id.to_string())))
                .filter(|uid| !uid.is_empty());
            let Some(uid) = uid else {
                return Err(no_current_user());
            };
            let screen_name = config
                .data
                .screen_name
                .or_else(|| user.and_then(|u| u.screen_name))
                .filter(|name| !name.is_empty());
            return match screen_name {
                Some(screen_name) => Ok(UserProfile { uid, screen_name }),
                None => Ok(self.profile_or_placeholder(&uid, cookie).await),
            };
        }

        Err(no_current_user())
    }

    /// The profile of `uid`, or a placeholder naming the uid when Weibo will not say more.
    async fn profile_or_placeholder(&self, uid: &str, cookie: &str) -> UserProfile {
        self.get_user_info_with_cookie(uid, cookie)
            .await
            .ok()
            .filter(|profile| !profile.screen_name.trim().is_empty())
            .unwrap_or_else(|| UserProfile {
                uid: uid.to_string(),
                screen_name: format!("用户{uid}"),
            })
    }

    async fn uid_from_mobile_config(&self, cookie: &str) -> Option<String> {
        let body = self
            .http
            .get_text(
                "https://m.weibo.cn/api/config",
                cookie,
                "https://m.weibo.cn/",
                &[("MWeibo-Pwa", "1"), ("X-Requested-With", "XMLHttpRequest")],
            )
            .await?;
        let parsed: MobileConfig = serde_json::from_str(&body).ok()?;
        if parsed.data.as_ref()?.login == Some(false) {
            return None;
        }
        match parsed.data?.uid? {
            serde_json::Value::String(uid) if is_uid(&uid) => Some(uid),
            serde_json::Value::Number(n) => Some(n.to_string()),
            _ => None,
        }
    }

    async fn uid_from_weibo_home(&self, cookie: &str) -> Option<String> {
        let html = self
            .http
            .get_text("https://weibo.com/", cookie, "https://weibo.com/", &[])
            .await?;
        extract_uid_from_weibo_html(&html)
    }
}

fn no_current_user() -> AppError {
    AppError::ApiError("无法获取当前登录用户信息".to_string())
}

fn is_uid(value: &str) -> bool {
    !value.trim().is_empty() && value.chars().all(|c| c.is_ascii_digit())
}

#[derive(serde::Deserialize)]
struct MobileConfig {
    data: Option<MobileConfigData>,
}

#[derive(serde::Deserialize)]
struct MobileConfigData {
    #[serde(default)]
    login: Option<bool>,
    #[serde(default)]
    uid: Option<serde_json::Value>,
}

#[derive(serde::Deserialize)]
struct ConfigInfo {
    data: ConfigData,
}

#[derive(serde::Deserialize, Default)]
struct ConfigData {
    #[serde(default)]
    uid: Option<String>,
    #[serde(default)]
    screen_name: Option<String>,
    #[serde(default)]
    user: Option<ConfigUser>,
}

#[derive(serde::Deserialize)]
struct ConfigUser {
    #[serde(default)]
    id: Option<i64>,
    #[serde(default)]
    screen_name: Option<String>,
}

/// The uid Weibo embeds in its home page, in whichever of the shapes it has used over the years.
pub fn extract_uid_from_weibo_html(html: &str) -> Option<String> {
    const PATTERNS: [&str; 5] = [
        "$CONFIG['uid']='",
        "$CONFIG[\"uid\"]=\"",
        "\"uid\":\"",
        "\"uid\": \"",
        "\"idstr\":\"",
    ];
    for pattern in PATTERNS {
        if let Some(pos) = html.find(pattern) {
            let rest = &html[pos + pattern.len()..];
            let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
            if (5..=20).contains(&digits.len()) {
                return Some(digits);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::extract_uid_from_weibo_html;

    #[test]
    fn finds_the_uid_in_the_shapes_the_home_page_has_used() {
        assert_eq!(
            extract_uid_from_weibo_html(r#"$CONFIG['uid']='2166767661';"#).as_deref(),
            Some("2166767661")
        );
        assert_eq!(
            extract_uid_from_weibo_html(r#"{"uid":"1738498871","ok":1}"#).as_deref(),
            Some("1738498871")
        );
        assert_eq!(extract_uid_from_weibo_html("<html>no uid</html>"), None);
        assert_eq!(
            extract_uid_from_weibo_html(r#"{"uid":"12"}"#),
            None,
            "too short to be a uid"
        );
    }
}
