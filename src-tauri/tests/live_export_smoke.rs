//! Exports a real long post with a real login. Ignored by default: it needs the network and a
//! Weibo session saved by the app on this machine.
//!
//! ```text
//! cd src-tauri && cargo test --test live_export_smoke -- --ignored
//! ```

use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use chrono::TimeZone;
use tauri::test::{mock_builder, mock_context, noop_assets};
use tauri::Manager;
use wecun_lib::models::{DateRange, DownloadRequest, PostFilter, SourceType};
use wecun_lib::services::cache;
use wecun_lib::services::export_markdown::MarkdownExportService;
use wecun_lib::services::pipeline::DownloadService;
use wecun_lib::services::weibo_api::SavedSession;
use wecun_lib::state::AppState;

fn create_app() -> tauri::App<tauri::test::MockRuntime> {
    mock_builder()
        .manage(AppState::default())
        .build(mock_context(noop_assets()))
        .expect("failed to build mock app")
}

fn temp_output_dir() -> PathBuf {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("time went backwards")
        .as_millis();
    std::env::temp_dir().join(format!("wecun-live-export-smoke-{unique}"))
}

/// The session the app saved on this macOS machine.
fn saved_session() -> SavedSession {
    let home = std::env::var("HOME").expect("HOME should be set");
    let path =
        PathBuf::from(home).join("Library/Application Support/com.hongyangchun.wecun/cookie.json");
    let content = fs::read_to_string(&path).expect("expected the app's saved cookie.json");
    serde_json::from_str(&content).expect("cookie.json should hold a SavedSession")
}

#[tokio::test]
#[ignore = "requires a live Weibo session and matching upstream content"]
async fn live_session_exports_real_long_post_content() {
    let app = create_app();
    let handle = app.handle().clone();
    let state = handle.state::<AppState>();

    let cookie = saved_session().cookie;
    assert!(
        !cookie.trim().is_empty(),
        "saved live Weibo cookie should not be blank"
    );
    state.set_cookie(cookie);

    let output_dir = temp_output_dir();
    fs::create_dir_all(&output_dir).expect("failed to create output dir");
    let beijing = chrono::FixedOffset::east_opt(8 * 3600).unwrap();

    let request = DownloadRequest {
        uid: "1195242865".to_string(),
        source_type: SourceType::Profile,
        filter: PostFilter::All,
        include_images: false,
        date_range: DateRange {
            start_timestamp: Some(
                beijing
                    .with_ymd_and_hms(2026, 4, 3, 0, 0, 0)
                    .single()
                    .unwrap()
                    .timestamp(),
            ),
            end_timestamp: Some(
                beijing
                    .with_ymd_and_hms(2026, 4, 3, 23, 59, 59)
                    .single()
                    .unwrap()
                    .timestamp(),
            ),
        },
        output_dir: output_dir.to_string_lossy().to_string(),
        ignore_deleted: false,
        min_text_length: 0,
        fresh: false,
    };

    DownloadService::new()
        .run(&request, state.inner(), &handle)
        .await
        .expect("live export smoke test failed");

    let output_dir_str = output_dir.to_string_lossy().to_string();
    let bundle = cache::load_cache_bundle(&output_dir_str)
        .await
        .expect("expected cache file to exist");
    assert!(
        !bundle.posts.is_empty(),
        "expected cached posts to include at least one item"
    );

    MarkdownExportService::new()
        .export(&bundle.posts, &output_dir_str, &bundle.export_context, true)
        .await
        .expect("markdown export failed");

    let exported = fs::read_dir(&output_dir)
        .expect("output dir")
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .find(|path| path.extension().and_then(|ext| ext.to_str()) == Some("md"))
        .expect("expected a markdown export file");
    let content = fs::read_to_string(&exported).expect("expected markdown export file");

    assert!(
        content.contains("为了融入社区，孤独症人士和Ta们的家人都在尝试探索新的身份"),
        "export should contain expanded long-text content"
    );

    let _ = fs::remove_dir_all(&output_dir);
}
