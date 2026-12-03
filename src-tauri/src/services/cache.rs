use std::path::{Path, PathBuf};

use serde::Serialize;
use tokio::fs;

use crate::error::AppError;
use crate::models::{BackupMeta, CachedPosts, CheckpointMeta, ExportContext, WeiboPost};

const CACHE_DIR_NAME: &str = ".weibo-cache";
const CACHE_FILE_NAME: &str = "posts.json";
const BACKUP_FILE_NAME: &str = "backup.json";

#[derive(Serialize)]
struct CachedPostsRef<'a> {
    export_context: &'a ExportContext,
    posts: &'a [WeiboPost],
    checkpoint: Option<&'a CheckpointMeta>,
    backup: Option<&'a BackupMeta>,
    skipped_ids: &'a [String],
}

fn cache_dir(output_dir: &str) -> PathBuf {
    Path::new(output_dir).join(CACHE_DIR_NAME)
}

async fn write_atomic(path: &Path, content: &str) -> Result<(), AppError> {
    let tmp_path = path.with_extension("json.tmp");
    if let Err(err) = fs::write(&tmp_path, content).await {
        let _ = fs::remove_file(&tmp_path).await;
        return Err(AppError::Io(err));
    }
    if let Err(err) = fs::rename(&tmp_path, path).await {
        // Fallback on platforms where rename over an existing file can fail
        let _ = fs::remove_file(path).await;
        if fs::rename(&tmp_path, path).await.is_err() {
            let _ = fs::remove_file(&tmp_path).await;
            return Err(AppError::Io(err));
        }
    }
    Ok(())
}

pub async fn save_cache_checkpoint(
    posts: &[WeiboPost],
    output_dir: &str,
    checkpoint: CheckpointMeta,
    export_context: &ExportContext,
) -> Result<(), AppError> {
    let dir = cache_dir(output_dir);
    fs::create_dir_all(&dir).await.map_err(AppError::Io)?;
    let json = serde_json::to_string(&CachedPostsRef {
        export_context,
        posts,
        checkpoint: Some(&checkpoint),
        backup: None,
        skipped_ids: &[],
    })
    .map_err(|e| AppError::Parse(e.to_string()))?;
    let path = dir.join(CACHE_FILE_NAME);
    write_atomic(&path, &json).await?;
    // The cache is an interrupted run now, not a finished backup.
    let _ = fs::remove_file(dir.join(BACKUP_FILE_NAME)).await;
    Ok(())
}

/// Saves a finished backup: the posts, and a small file that describes them so the UI can tell an
/// update from a first download without reading every post.
pub async fn save_finished_backup(
    posts: &[WeiboPost],
    output_dir: &str,
    export_context: ExportContext,
    backup: &BackupMeta,
    skipped_ids: Vec<String>,
) -> Result<(), AppError> {
    let mut backup = backup.clone();
    backup.post_count = posts.len();

    let dir = cache_dir(output_dir);
    fs::create_dir_all(&dir).await.map_err(AppError::Io)?;
    let json = serde_json::to_string_pretty(&CachedPostsRef {
        export_context: &export_context,
        posts,
        checkpoint: None,
        backup: Some(&backup),
        skipped_ids: &skipped_ids,
    })
    .map_err(|e| AppError::Parse(e.to_string()))?;
    write_atomic(&dir.join(CACHE_FILE_NAME), &json).await?;

    let description =
        serde_json::to_string_pretty(&backup).map_err(|e| AppError::Parse(e.to_string()))?;
    // Written last: a description is only there when the posts it describes are.
    write_atomic(&dir.join(BACKUP_FILE_NAME), &description).await
}

/// The finished backup in `output_dir`, when there is one.
pub async fn inspect_backup(output_dir: &str) -> Option<BackupMeta> {
    let content = fs::read_to_string(cache_dir(output_dir).join(BACKUP_FILE_NAME))
        .await
        .ok()?;
    serde_json::from_str(&content).ok()
}

/// Removes the cache, so that a run which starts over is never mistaken for a continuation.
pub fn clear(output_dir: &str) {
    let dir = cache_dir(output_dir);
    for name in [CACHE_FILE_NAME, BACKUP_FILE_NAME] {
        let _ = std::fs::remove_file(dir.join(name));
    }
}

pub async fn load_cache_bundle(output_dir: &str) -> Result<CachedPosts, AppError> {
    let path = cache_dir(output_dir).join(CACHE_FILE_NAME);
    let content = fs::read_to_string(&path).await.map_err(AppError::Io)?;
    tokio::task::spawn_blocking(move || parse_cached_posts(&content))
        .await
        .map_err(|e| AppError::Parse(e.to_string()))?
}

fn parse_cached_posts(content: &str) -> Result<CachedPosts, AppError> {
    if let Ok(bundle) = serde_json::from_str::<CachedPosts>(content) {
        return Ok(bundle);
    }

    let posts = serde_json::from_str::<Vec<WeiboPost>>(content)
        .map_err(|e| AppError::Parse(e.to_string()))?;
    Ok(CachedPosts {
        export_context: ExportContext::default(),
        posts,
        checkpoint: None,
        backup: None,
        skipped_ids: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::{
        clear, inspect_backup, load_cache_bundle, parse_cached_posts, save_cache_checkpoint,
        save_finished_backup,
    };
    use crate::models::{
        BackupMeta, CheckpointMeta, ExportContext, PostFilter, SourceType, WeiboImage, WeiboPost,
    };

    fn sample_post(id: &str) -> WeiboPost {
        WeiboPost {
            mblogid: id.to_string(),
            created_at: "Mon Jan 15 12:00:00 +0800 2024".to_string(),
            text: "<p>测试微博内容</p>".to_string(),
            images: vec![WeiboImage {
                original_url: "https://example.com/img.jpg".to_string(),
                local_path: Some("images/img.jpg".to_string()),
                width: 1080,
                height: 1080,
            }],
            is_repost: false,
            repost_user: None,
            repost_text: None,
            region: Some("发布于 北京".to_string()),
            source_url: format!("https://weibo.com/123/{id}"),
            author: "测试用户".to_string(),
            tags: vec![],
        }
    }

    fn checkpoint(uid: &str, last_page: usize) -> CheckpointMeta {
        CheckpointMeta {
            uid: uid.to_string(),
            source_type: Some(SourceType::Profile),
            last_page,
            total_fetched: 42,
            total_posts: 99,
            filter: Some(PostFilter::All),
            start_timestamp: None,
            end_timestamp: None,
            schema: 2,
            min_text_length: 0,
            ignore_deleted: false,
            long_text_failed: 0,
            base_posts: 0,
            skipped_ids: Vec::new(),
        }
    }

    fn described_backup() -> BackupMeta {
        BackupMeta {
            uid: "123456".to_string(),
            source_type: SourceType::Profile,
            post_count: 999,
            author: "测试用户".to_string(),
            filter: PostFilter::Original,
            min_text_length: 20,
            ignore_deleted: true,
            start_timestamp: None,
            end_timestamp: None,
        }
    }

    async fn temp_output_dir(name: &str) -> (std::path::PathBuf, String) {
        let dir = std::env::temp_dir().join(format!("wecun-cache-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        tokio::fs::create_dir_all(&dir).await.unwrap();
        let text = dir.to_string_lossy().to_string();
        (dir, text)
    }

    #[test]
    fn parse_cached_posts_accepts_legacy_cache_without_checkpoint() {
        let post = sample_post("legacy-post");
        let content = serde_json::to_string(&serde_json::json!({
            "export_context": { "date_range_label": "全部时间" },
            "posts": [post]
        }))
        .unwrap();

        let bundle = parse_cached_posts(&content).expect("legacy cache should deserialize");

        assert!(bundle.checkpoint.is_none());
        assert_eq!(bundle.posts.len(), 1);
        assert_eq!(bundle.posts[0].mblogid, "legacy-post");
    }

    #[test]
    fn parse_cached_posts_accepts_plain_array_format() {
        // The oldest format: just an array of posts.
        let posts = vec![sample_post("array-post-1"), sample_post("array-post-2")];
        let content = serde_json::to_string(&posts).unwrap();

        let bundle = parse_cached_posts(&content).expect("array format should deserialize");

        assert!(bundle.checkpoint.is_none());
        assert_eq!(bundle.posts.len(), 2);
        assert_eq!(bundle.posts[1].mblogid, "array-post-2");
    }

    #[test]
    fn parse_cached_posts_rejects_invalid_json() {
        assert!(parse_cached_posts("not valid json").is_err());
    }

    #[tokio::test]
    async fn a_checkpoint_round_trips_with_its_posts() {
        let (dir, text) = temp_output_dir("checkpoint").await;
        let posts = vec![sample_post("checkpoint-post")];

        save_cache_checkpoint(
            &posts,
            &text,
            checkpoint("123456", 3),
            &ExportContext::default(),
        )
        .await
        .expect("checkpoint cache should be written");

        let bundle = load_cache_bundle(&text)
            .await
            .expect("checkpoint cache should deserialize");
        let saved = bundle.checkpoint.expect("checkpoint metadata should exist");
        assert_eq!(saved.uid, "123456");
        assert_eq!((saved.last_page, saved.total_posts), (3, 99));
        assert_eq!(bundle.posts.len(), 1);

        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn a_missing_cache_file_is_an_error() {
        let (dir, text) = temp_output_dir("missing").await;

        assert!(load_cache_bundle(&text).await.is_err());

        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn a_finished_backup_round_trips_with_its_description_and_the_posts_it_left_out() {
        let (dir, text) = temp_output_dir("finished-backup").await;
        let posts = vec![sample_post("finished-post"), sample_post("second-post")];
        assert!(
            inspect_backup(&text).await.is_none(),
            "nothing is there yet"
        );

        save_finished_backup(
            &posts,
            &text,
            ExportContext {
                date_range_label: "2024-01-01至2024-12-31".to_string(),
                type_label: "收藏微博".to_string(),
            },
            &described_backup(),
            vec!["skipped-by-the-rules".to_string()],
        )
        .await
        .expect("a finished backup is saved");

        let inspected = inspect_backup(&text)
            .await
            .expect("the backup can be inspected");
        assert_eq!(
            inspected.post_count, 2,
            "the count comes from the posts, not from the caller"
        );
        let bundle = load_cache_bundle(&text).await.unwrap();
        assert!(bundle.checkpoint.is_none());
        assert_eq!(
            bundle.backup.map(|backup| backup.author),
            Some("测试用户".to_string())
        );
        assert_eq!(bundle.export_context.type_label, "收藏微博");
        assert_eq!(bundle.skipped_ids, ["skipped-by-the-rules"]);
        assert_eq!(bundle.posts.len(), 2);

        // An interrupted run writes a checkpoint instead; it is not a finished backup any more.
        save_cache_checkpoint(
            &posts,
            &text,
            checkpoint("123456", 4),
            &ExportContext::default(),
        )
        .await
        .unwrap();
        assert!(inspect_backup(&text).await.is_none());
        let bundle = load_cache_bundle(&text).await.unwrap();
        assert_eq!(
            bundle.checkpoint.map(|checkpoint| checkpoint.last_page),
            Some(4)
        );

        clear(&text);
        assert!(inspect_backup(&text).await.is_none());
        assert!(
            load_cache_bundle(&text).await.is_err(),
            "a run that starts over is not mistaken for a continuation"
        );

        std::fs::remove_dir_all(&dir).ok();
    }
}
