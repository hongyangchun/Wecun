//! The window the user scans the Weibo QR code in. It is Weibo's own sign-in page; the script
//! injected below makes it go straight to the QR code, and the navigation handler watches for the
//! redirect that means the sign-in worked.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use tauri::{
    AppHandle, Emitter, Manager, Runtime, Url, WebviewUrl, WebviewWindowBuilder, WindowEvent,
};

use crate::events;
use crate::services::weibo::session;
use crate::state::AppState;

const LOGIN_WINDOW_LABEL: &str = "weibo-login";
const LOGIN_URL: &str = "https://passport.weibo.com/sso/signin?entry=miniblog";

/// Opens the sign-in window. When the sign-in succeeds the window closes itself, the session is
/// stored, and `cookie-received` is sent; when it is closed without signing in,
/// `login-window-closed` is sent.
pub async fn open_login_window(app: AppHandle) -> Result<(), String> {
    // Close any existing login window first to avoid conflicts when switching accounts
    if let Some(existing_win) = app.get_webview_window(LOGIN_WINDOW_LABEL) {
        let _ = existing_win.close();
        // Give it a moment to close properly
        tokio::time::sleep(Duration::from_millis(120)).await;
    }

    let app_for_cookies = app.clone();
    let login_completed = Arc::new(AtomicBool::new(false));
    let login_completed_nav = Arc::clone(&login_completed);
    let login_completed_close = Arc::clone(&login_completed);
    let app_for_close = app.clone();

    let window = WebviewWindowBuilder::new(
        &app,
        LOGIN_WINDOW_LABEL,
        WebviewUrl::External(LOGIN_URL.parse().unwrap()),
    )
    .title("微博扫码登录")
    .inner_size(420.0, 520.0)
    .resizable(false)
    .center()
    .initialization_script(WEIBO_QR_ONLY_SCRIPT)
    .on_navigation(move |url: &Url| {
        // When redirected to weibo.com / www.weibo.com / m.weibo.cn after QR scan
        if is_login_redirect_success(url.as_str())
            && !login_completed_nav.swap(true, Ordering::SeqCst)
        {
            let app = app_for_cookies.clone();

            // Hide window immediately to prevent visible redirect
            if let Some(win) = app.get_webview_window(LOGIN_WINDOW_LABEL) {
                let _ = win.hide();
            }

            tauri::async_runtime::spawn(async move { capture_session(app).await });
        }
        true
    })
    .build()
    .map_err(|e| e.to_string())?;

    window.on_window_event(move |event| {
        if matches!(event, WindowEvent::Destroyed) && !login_completed_close.load(Ordering::SeqCst)
        {
            let _ = app_for_close.emit(events::LOGIN_WINDOW_CLOSED, "");
        }
    });

    Ok(())
}

/// Waits for the web view to finish writing its cookies, stores them as the session, and closes
/// the window.
async fn capture_session<R: Runtime>(app: AppHandle<R>) {
    // Wait briefly to ensure all cookies are properly written by WebView
    tokio::time::sleep(Duration::from_millis(800)).await;

    let Some(win) = app.get_webview_window(LOGIN_WINDOW_LABEL) else {
        return;
    };
    if let Ok(cookies) = win.cookies() {
        let cookie_string: Vec<String> = cookies
            .iter()
            .filter(|c| {
                let domain = c.domain().unwrap_or("");
                domain.contains("weibo") || domain.contains(".sina.cn")
            })
            .map(|c| format!("{}={}", c.name(), c.value()))
            .collect();

        if cookie_string.is_empty() {
            log::warn!("sign-in looked successful, but the login window handed over no cookies");
        } else {
            let full_cookie = cookie_string.join("; ");
            log::info!("login window captured {} cookies", cookie_string.len());

            app.state::<AppState>().set_cookie(full_cookie.clone());
            session::save_cookie(&app, &full_cookie);
            let _ = app.emit(events::COOKIE_RECEIVED, full_cookie);
        }
    }

    let _ = win.close();
}

/// Whether a navigation to `url` means the QR code was accepted: it left the passport pages for
/// a Weibo page that is not a sign-in page.
fn is_login_redirect_success(url_str: &str) -> bool {
    let lower = url_str.to_ascii_lowercase();
    let is_weibo_home = lower.starts_with("https://weibo.com")
        || lower.starts_with("https://www.weibo.com")
        || lower.starts_with("https://m.weibo.cn");
    is_weibo_home
        && !lower.contains("passport")
        && !lower.contains("signin")
        && !lower.contains("/login")
}

/// Runs on every page of the sign-in window. Weibo's page offers several ways to sign in; this
/// hides the others and clicks through to the QR code, so the user cannot pick one the app cannot
/// read the cookies of.
const WEIBO_QR_ONLY_SCRIPT: &str = r#"
(function () {
  if (
    window.location.hostname !== 'passport.weibo.com' ||
    !window.location.pathname.includes('/sso/signin')
  ) {
    return;
  }

  const STYLE_ID = '__wecun_qr_only_style';
  let qrOpened = false;

  function ensureStyle() {
    if (document.getElementById(STYLE_ID)) return;
    const style = document.createElement('style');
    style.id = STYLE_ID;
    style.textContent = `
      html.__wecun_qr_loading #app { opacity: 0 !important; pointer-events: none !important; }
      div:has(> img[src*="h5_fanhui"]) { display: none !important; }
    `;
    (document.head || document.documentElement).appendChild(style);
  }

  document.documentElement.classList.add('__wecun_qr_loading');

  function reveal() {
    document.documentElement.classList.remove('__wecun_qr_loading');
  }

  function hideBackButtons() {
    document.querySelectorAll('img[src*="h5_fanhui"]').forEach((img) => {
      if (img.parentElement) img.parentElement.style.display = 'none';
    });
    document.querySelectorAll('div, span, button, a').forEach((el) => {
      if (el.children.length <= 1 && (el.textContent || '').trim() === '返回') {
        el.style.display = 'none';
      }
    });
  }

  function isQrVisible() {
    const bodyText = document.body ? document.body.textContent || '' : '';
    return (
      bodyText.includes('打开微博手机APP') ||
      !!document.querySelector('[class*="z-9999"]')
    );
  }

  function injectOfficialAppTip() {
    if (document.getElementById('__wecun_official_app_tip')) return;
    const all = document.querySelectorAll('div');
    for (const el of all) {
      if (el.children.length === 0 && (el.textContent || '').includes('打开微博手机APP')) {
        const tip = document.createElement('div');
        tip.id = '__wecun_official_app_tip';
        tip.textContent = '请使用微博官方版 App 扫码（暂不支持轻享版）';
        tip.style.cssText =
          'margin-top:8px;font-size:12px;color:#b45309;background:#fef3c7;border-radius:6px;padding:4px 10px;display:inline-block;';
        el.insertAdjacentElement('afterend', tip);
        break;
      }
    }
  }

  function tryOpenQr() {
    ensureStyle();
    hideBackButtons();

    if (isQrVisible()) {
      qrOpened = true;
      injectOfficialAppTip();
      reveal();
      return true;
    }

    const scanImg = document.querySelector('img[src*="scan.png"]');
    if (scanImg && scanImg.parentElement) {
      scanImg.parentElement.click();
      return false;
    }

    const candidates = document.querySelectorAll('span, button, a, div');
    for (const el of candidates) {
      if (el.children.length <= 1 && (el.textContent || '').trim() === '扫码登录') {
        el.click();
        return false;
      }
    }
    return false;
  }

  function start() {
    ensureStyle();
    let observer = null;
    let timer = null;

    function stopWatching() {
      if (observer) {
        observer.disconnect();
        observer = null;
      }
      if (timer !== null) {
        clearInterval(timer);
        timer = null;
      }
    }

    if (tryOpenQr()) {
      return;
    }

    observer = new MutationObserver(() => {
      if (tryOpenQr()) {
        stopWatching();
      }
    });
    if (document.documentElement) {
      observer.observe(document.documentElement, { childList: true, subtree: true });
    }
    timer = setInterval(() => {
      if (tryOpenQr() || qrOpened) {
        stopWatching();
      }
    }, 100);
    setTimeout(() => {
      reveal();
      stopWatching();
    }, 5000);
  }

  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', start, { once: true });
  } else {
    start();
  }
})();
"#;

#[cfg(test)]
mod tests {
    #[test]
    fn a_redirect_to_weibo_counts_as_signed_in_unless_it_is_a_sign_in_page() {
        assert!(super::is_login_redirect_success(
            "https://weibo.com/u/123456"
        ));
        assert!(super::is_login_redirect_success("https://www.weibo.com/"));
        assert!(super::is_login_redirect_success("https://m.weibo.cn/"));
        assert!(!super::is_login_redirect_success(
            "https://passport.weibo.com/sso/signin?entry=miniblog"
        ));
        assert!(!super::is_login_redirect_success(
            "https://m.weibo.cn/login"
        ));
    }
}
