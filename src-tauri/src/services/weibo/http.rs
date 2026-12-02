//! Getting JSON out of Weibo: one request at a time, retried when Weibo hiccups, with a lost login
//! and a throttled request told apart. The pacing, the HTTP client and the session all live in
//! `AppState`, so every request the app makes, whichever command made it, shares them.

use std::future::Future;
use std::time::Duration;

use reqwest::StatusCode;
use tauri::{Emitter, Manager, Runtime};

use crate::error::AppError;
use crate::events;
use crate::models::{ProgressEvent, ProgressPhase};
use crate::services::weibo::session;
use crate::state::AppState;

const WEIBO_BASE: &str = "https://weibo.com";
/// A session set this recently is not declared lost: the user may be switching accounts, and the
/// window that is still loading the old one would otherwise be logged out.
const ACCOUNT_SWITCH_GRACE: Duration = Duration::from_secs(10);

#[derive(Debug, Clone)]
struct RetryConfig {
    max_retries: u32,
    initial_delay: Duration,
    max_delay: Duration,
}

impl Default for RetryConfig {
    fn default() -> Self {
        Self {
            max_retries: 3,
            initial_delay: Duration::from_secs(2),
            max_delay: Duration::from_secs(30),
        }
    }
}

/// HTTP access to Weibo for the endpoint client in the parent module.
pub(crate) struct WeiboHttp<R: Runtime> {
    app: tauri::AppHandle<R>,
}

impl<R: Runtime> WeiboHttp<R> {
    pub(crate) fn new(app: tauri::AppHandle<R>) -> Self {
        Self { app }
    }

    /// Every request to Weibo takes its turn here, whichever command it belongs to.
    pub(crate) async fn throttle(&self) -> Result<(), AppError> {
        if self.app.state::<AppState>().wait_for_request_slot().await {
            return Err(AppError::Cancelled);
        }
        Ok(())
    }

    /// GET `path` on weibo.com with the session cookie, parsed as JSON.
    ///
    /// A response that shows the session is gone clears the session and tells the window. One that
    /// shows Weibo is throttling, or wants a captcha first, says so and leaves the session alone.
    pub(crate) async fn get_json<T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        query: &[(&str, String)],
    ) -> Result<T, AppError> {
        let state = self.app.state::<AppState>();
        let cookie = state.get_cookie();
        if cookie.is_empty() {
            return Err(AppError::NotLoggedIn);
        }

        let (status, text) = self.fetch(path, &build_url(path, query), cookie).await?;

        if is_auth_invalid_response(status, &text) {
            if let Some(error) = session_recently_changed(state.inner()) {
                return Err(error);
            }

            log::warn!(
                "Weibo rejected the session: HTTP {status} from {path}, body: {}",
                preview_str(&text, 200)
            );
            state.set_cookie(String::new());
            session::clear(&self.app);
            let _ = self
                .app
                .emit(events::LOGIN_INVALID, "登录已失效，请重新登录");
            return Err(AppError::InvalidCookie);
        }

        if is_blocked_status(status) {
            return Err(AppError::Blocked(blocked_message(status, path)));
        }

        parse_json(path, status, &text)
    }

    /// GET `path` with a cookie the caller is checking, parsed as JSON. Nothing is cleared when it
    /// fails: the caller is finding out whether this cookie works.
    pub(crate) async fn get_json_with_cookie<T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        query: &[(&str, String)],
        cookie: &str,
    ) -> Result<T, AppError> {
        if cookie.is_empty() {
            return Err(AppError::NotLoggedIn);
        }

        let (status, text) = self
            .fetch(path, &build_url(path, query), cookie.to_string())
            .await?;
        parse_json(path, status, &text)
    }

    /// GET any URL with a cookie and return the body, or `None` when nothing useful comes back.
    /// Not retried: the callers try one strategy after another.
    pub(crate) async fn get_text(
        &self,
        url: &str,
        cookie: &str,
        referer: &str,
        headers: &[(&'static str, &'static str)],
    ) -> Option<String> {
        self.throttle().await.ok()?;
        let client = self.app.state::<AppState>().get_client();
        let mut request = client
            .get(url)
            .header("Cookie", cookie)
            .header("Referer", referer);
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let resp = request.send().await.ok()?;
        if !resp.status().is_success() {
            return None;
        }
        resp.text().await.ok()
    }

    /// Waits for a request slot, then sends with retries.
    async fn fetch(
        &self,
        path: &str,
        url: &str,
        cookie: String,
    ) -> Result<(StatusCode, String), AppError> {
        self.throttle().await?;
        let client = self.app.state::<AppState>().get_client();
        let url = url.to_string();
        self.request_with_retry(path, move || {
            let client = client.clone();
            let url = url.clone();
            let cookie = cookie.clone();
            async move { send(&client, &url, &cookie).await }
        })
        .await
    }

    async fn request_with_retry<F, Fut>(
        &self,
        path: &str,
        request_fn: F,
    ) -> Result<(StatusCode, String), AppError>
    where
        F: Fn() -> Fut,
        Fut: Future<Output = Result<(StatusCode, String), AppError>>,
    {
        let retry_config = RetryConfig::default();
        let state = self.app.state::<AppState>();
        let mut attempt = 0;

        loop {
            if state.download_was_stopped() {
                return Err(AppError::Cancelled);
            }

            let (retry_after, message) = match request_fn().await {
                Ok((status, text)) => {
                    if !should_retry(status, &text) {
                        return Ok((status, text));
                    }
                    attempt += 1;
                    if attempt > retry_config.max_retries {
                        return Ok((status, text));
                    }
                    (
                        retry_delay(&retry_config, attempt),
                        format!(
                            "请求 {path} 失败({status}: {})，正在重试({}/{})...",
                            text.chars().take(50).collect::<String>(),
                            attempt,
                            retry_config.max_retries
                        ),
                    )
                }
                Err(error) => {
                    if !is_network_error(&error) {
                        return Err(error);
                    }
                    attempt += 1;
                    if attempt > retry_config.max_retries {
                        return Err(error);
                    }
                    (
                        retry_delay(&retry_config, attempt),
                        format!(
                            "请求 {path} 网络异常，正在重试({}/{})...",
                            attempt, retry_config.max_retries
                        ),
                    )
                }
            };

            self.emit_retry_progress(&message);
            if state.sleep_cancellable(retry_after).await {
                return Err(AppError::Cancelled);
            }
        }
    }

    /// A retried request is worth a line in the log, but it says nothing about how far the walk is.
    fn emit_retry_progress(&self, message: &str) {
        log::warn!("{message}");
        let event = ProgressEvent::new(ProgressPhase::Retrying, 0, 0, message);
        let _ = self.app.emit(events::DOWNLOAD_PROGRESS, event);
    }
}

async fn send(
    client: &reqwest::Client,
    url: &str,
    cookie: &str,
) -> Result<(StatusCode, String), AppError> {
    let resp = client
        .get(url)
        .header("Cookie", cookie)
        .header("Referer", "https://weibo.com/")
        .send()
        .await
        .map_err(AppError::Network)?;

    let status = resp.status();
    let text = resp.text().await.map_err(AppError::Network)?;
    Ok((status, text))
}

fn build_url(path: &str, query: &[(&str, String)]) -> String {
    let mut url = format!("{WEIBO_BASE}{path}");
    if !query.is_empty() {
        let params: Vec<String> = query
            .iter()
            .map(|(k, v)| format!("{}={}", urlencoding::encode(k), urlencoding::encode(v)))
            .collect();
        url.push('?');
        url.push_str(&params.join("&"));
    }
    url
}

fn parse_json<T: serde::de::DeserializeOwned>(
    path: &str,
    status: StatusCode,
    text: &str,
) -> Result<T, AppError> {
    if !status.is_success() {
        return Err(AppError::ApiError(format!(
            "HTTP {status} from {path}: {}",
            preview_str(text, 300)
        )));
    }
    serde_json::from_str(text).map_err(|e| {
        AppError::Parse(format!(
            "解析 {path} 失败: {e}\nBody: {}",
            preview_str(text, 300)
        ))
    })
}

/// The session was set moments ago and Weibo already rejects it: most likely the window is
/// switching accounts. Nothing is cleared; the user is asked to wait.
fn session_recently_changed(state: &AppState) -> Option<AppError> {
    let elapsed = state.get_last_cookie_set_time().map(|t| t.elapsed())?;
    if elapsed >= ACCOUNT_SWITCH_GRACE {
        return None;
    }
    let remaining = ACCOUNT_SWITCH_GRACE.saturating_sub(elapsed);
    Some(AppError::ApiError(format!(
        "正在切换账号，请等待 {:.0} 秒后重试",
        remaining.as_secs_f64()
    )))
}

/// Whether Weibo's answer means the login is gone. 401 does. 403 does not: Weibo also answers
/// 403 and 418 when it throttles or wants a captcha, so for those the body has to say so.
pub fn is_auth_invalid_response(status: StatusCode, body: &str) -> bool {
    let body_lower = body.to_ascii_lowercase();

    if status == StatusCode::UNAUTHORIZED {
        return true;
    }

    if body_lower.contains("retcode=6102") {
        return true;
    }

    // The shell of the Weibo home page, served when the session cookie is no longer accepted.
    if body_lower.contains("<!doctype html")
        && body_lower.contains("window.wbbotdetector")
        && body_lower.contains("weibo.com/favicon.ico")
    {
        return true;
    }

    // A redirect to the sign-in page, not just a reference to it.
    body_lower.contains("passport.weibo.com") && body_lower.contains("<!doctype html")
}

fn should_retry(status: StatusCode, body: &str) -> bool {
    !is_auth_invalid_response(status, body) && is_retryable_status(status)
}

fn is_retryable_status(status: StatusCode) -> bool {
    status == StatusCode::TOO_MANY_REQUESTS || is_blocked_status(status) || status.is_server_error()
}

/// HTTP statuses Weibo uses to refuse a request without saying anything about the login.
fn is_blocked_status(status: StatusCode) -> bool {
    // 429 belongs here too: once the retries are through, it is still throttling.
    status == StatusCode::FORBIDDEN
        || status == StatusCode::TOO_MANY_REQUESTS
        || status.as_u16() == 418
}

fn blocked_message(status: StatusCode, path: &str) -> String {
    format!(
        "微博拒绝了请求（HTTP {}，{path}），可能是访问过于频繁或需要先完成验证。进度已保存，登录状态没有改变，请稍后再试",
        status.as_u16()
    )
}

fn is_network_error(error: &AppError) -> bool {
    matches!(error, AppError::Network(_))
}

fn preview_str(text: &str, max_chars: usize) -> String {
    text.chars().take(max_chars).collect()
}

fn retry_delay(config: &RetryConfig, attempt: u32) -> Duration {
    let multiplier = 2u32.saturating_pow(attempt.saturating_sub(1));
    config
        .initial_delay
        .saturating_mul(multiplier)
        .min(config.max_delay)
}

#[cfg(test)]
mod tests {
    use reqwest::StatusCode;

    use super::{is_retryable_status, preview_str, retry_delay, RetryConfig};
    use std::time::Duration;

    #[test]
    fn preview_str_handles_multibyte_utf8_safely() {
        let chinese = "中文错误响应内容".repeat(50);
        assert_eq!(preview_str(&chinese, 300).chars().count(), 300);
    }

    #[test]
    fn retry_config_defaults_match_expected_backoff() {
        let config = RetryConfig::default();
        assert_eq!(config.max_retries, 3);
        assert_eq!(config.initial_delay, Duration::from_secs(2));
        assert_eq!(config.max_delay, Duration::from_secs(30));
    }

    #[test]
    fn retries_only_transient_http_statuses() {
        assert!(is_retryable_status(StatusCode::TOO_MANY_REQUESTS));
        assert!(is_retryable_status(StatusCode::BAD_GATEWAY));
        assert!(is_retryable_status(StatusCode::SERVICE_UNAVAILABLE));
        assert!(!is_retryable_status(StatusCode::UNAUTHORIZED));
        // 403 and 418 are how Weibo throttles: worth another try after a pause, unlike a lost login.
        assert!(is_retryable_status(StatusCode::FORBIDDEN));
        assert!(is_retryable_status(StatusCode::from_u16(418).unwrap()));
        assert!(!is_retryable_status(StatusCode::BAD_REQUEST));
    }

    #[test]
    fn a_refused_request_keeps_the_login_and_says_so() {
        let forbidden = StatusCode::from_u16(403).unwrap();

        let message = super::blocked_message(forbidden, "/ajax/statuses/longtext");

        assert!(
            message.contains("403") && message.contains("登录状态没有改变"),
            "{message}"
        );
        assert!(!message.contains("重新登录"), "{message}");
        assert!(super::is_blocked_status(StatusCode::from_u16(418).unwrap()));
        assert!(!super::is_blocked_status(StatusCode::UNAUTHORIZED));
        assert!(!super::is_blocked_status(StatusCode::OK));
        assert!(
            super::is_blocked_status(StatusCode::TOO_MANY_REQUESTS),
            "still throttled after the retries"
        );
    }

    #[test]
    fn a_refusal_is_retried_but_a_lost_login_is_not() {
        let forbidden = StatusCode::from_u16(403).unwrap();
        let sign_in_page = r#"<html><head><meta http-equiv=\"refresh\" content=\"0; url='https://passport.weibo.com/sso/signin?retcode=6102'\"/></head></html>"#;

        assert!(super::should_retry(
            forbidden,
            r#"{"code":10000,"message":"访问过于频繁"}"#
        ));
        assert!(super::should_retry(
            StatusCode::from_u16(418).unwrap(),
            "<html>访问过于频繁</html>"
        ));
        assert!(super::should_retry(StatusCode::TOO_MANY_REQUESTS, ""));
        assert!(
            !super::should_retry(forbidden, sign_in_page),
            "a 403 that carries the sign-in redirect"
        );
        assert!(!super::should_retry(StatusCode::UNAUTHORIZED, ""));
        assert!(!super::should_retry(StatusCode::BAD_REQUEST, ""));
        assert!(!super::should_retry(StatusCode::OK, ""));
    }

    #[test]
    fn retry_delay_uses_exponential_backoff_with_cap() {
        let config = RetryConfig::default();
        assert_eq!(retry_delay(&config, 1), Duration::from_secs(2));
        assert_eq!(retry_delay(&config, 2), Duration::from_secs(4));
        assert_eq!(retry_delay(&config, 3), Duration::from_secs(8));

        let capped = RetryConfig {
            max_retries: 5,
            initial_delay: Duration::from_secs(20),
            max_delay: Duration::from_secs(30),
        };
        assert_eq!(retry_delay(&capped, 2), Duration::from_secs(30));
        assert_eq!(retry_delay(&capped, 5), Duration::from_secs(30));
    }
}
