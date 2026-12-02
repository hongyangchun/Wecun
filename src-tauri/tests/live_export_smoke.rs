use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use chrono::TimeZone;
use tauri::test::{mock_builder, mock_context, noop_assets};
use tauri::Manager;
use wecun_lib::models::{DateRange, DownloadRequest, PostFilter, SourceType};
use wecun_lib::services::cache;
use wecun_lib::services::export_markdown::MarkdownExportService;
use wecun_lib::services::markdown_export_filename;
use wecun_lib::services::pipeline::DownloadService;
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
    std::env::temp_dir().join(format!("weibo-live-export-smoke-{unique}"))
}

fn actual_saved_cookie() -> String {
    let home = std::env::var("HOME").expect("HOME should be set");
    let path = PathBuf::from(home)
        .join("Library/Application Support/com.hongyangchun.wecun/weibo_cookie.dat");
    fs::read_to_string(path).expect("expected saved live Weibo cookie file")
}

#[tokio::test]
#[ignore = "requires a live Weibo session and matching upstream content"]
async fn live_session_exports_real_long_post_content() {
    let app = create_app();
    let handle = app.handle().clone();
    let state = handle.state::<AppState>();

    let cookie = actual_saved_cookie();
    assert!(
        !cookie.trim().is_empty(),
        "saved live Weibo cookie should not be blank"
    );
    state.set_cookie(cookie);

    let output_dir = temp_output_dir();
    fs::create_dir_all(&output_dir).expect("failed to create output dir");

    let request = DownloadRequest {
        uid: "1195242865".to_string(),
        source_type: SourceType::Profile,
        cookie: String::new(),
        filter: PostFilter::All,
        include_images: false,
        date_range: DateRange {
            start_timestamp: Some(
                chrono::FixedOffset::east_opt(8 * 3600)
                    .unwrap()
                    .with_ymd_and_hms(2026, 4, 3, 0, 0, 0)
                    .single()
                    .unwrap()
                    .timestamp(),
            ),
            end_timestamp: Some(
                chrono::FixedOffset::east_opt(8 * 3600)
                    .unwrap()
                    .with_ymd_and_hms(2026, 4, 3, 23, 59, 59)
                    .single()
                    .unwrap()
                    .timestamp(),
            ),
        },
        output_dir: output_dir.to_string_lossy().to_string(),
        ignore_deleted: false,
        min_text_length: 0,
        limit: 1000,
        fresh: false,
    };

    DownloadService::new()
        .run(&request, state.inner(), &handle)
        .await
        .expect("live export smoke test failed");

    let output_dir_str = output_dir.to_string_lossy().to_string();
    let cached_bundle =
        cache::load_cache_bundle_sync(&output_dir_str).expect("expected cache file to exist");
    let cached_posts = cached_bundle.posts;

    MarkdownExportService::new()
        .export(
            &cached_posts,
            &output_dir_str,
            &cached_bundle.export_context,
            true,
        )
        .await
        .expect("markdown export failed");

    let _author = cached_posts
        .first()
        .map(|post| post.author.as_str())
        .expect("expected cached posts to include at least one item");
    let export_file = output_dir.join(markdown_export_filename(
        &cached_bundle.export_context.type_label,
        &cached_bundle.export_context.date_range_label,
    ));
    let content = fs::read_to_string(&export_file).expect("expected markdown export file");

    assert!(
        content.contains("为了融入社区，孤独症人士和Ta们的家人都在尝试探索新的身份"),
        "export should contain expanded long-text content"
    );

    let _ = fs::remove_dir_all(&output_dir);
}
