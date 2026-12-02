//! Saving the images of a backup into its `images/` directory, a few at a time. An image that is
//! already there is not fetched again, so a stopped download resumes without re-downloading.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::Semaphore;
use tokio::task::JoinSet;

use crate::error::AppError;
use crate::state::AppState;

const IMAGE_DOWNLOAD_CONCURRENCY: usize = 4;
const IMAGE_MAX_RETRIES: u32 = 2;
/// Smaller than this is an error page or a placeholder, not the picture.
const MIN_IMAGE_BYTES: u64 = 100;

/// Downloads a batch of `(url, filename)` images a few at a time, skipping the ones already on
/// disk, retrying network errors, and stopping as soon as the download is cancelled.
/// `on_item_done` hears about every image, succeeded or not; the return value holds the successes.
pub async fn download_images_concurrent<F>(
    client: &reqwest::Client,
    items: Vec<(String, String)>,
    target_dir: &Path,
    state: &AppState,
    mut on_item_done: F,
) -> Result<Vec<(String, String)>, AppError>
where
    F: FnMut(bool),
{
    let semaphore = Arc::new(Semaphore::new(IMAGE_DOWNLOAD_CONCURRENCY));
    let target_dir = Arc::new(PathBuf::from(target_dir));
    let mut join_set = JoinSet::new();
    let mut results = Vec::with_capacity(items.len());

    let mut iter = items.into_iter();
    let spawn_next =
        |set: &mut JoinSet<(String, Option<String>)>, url: String, filename: String| {
            let sem = Arc::clone(&semaphore);
            let dir = Arc::clone(&target_dir);
            let client = client.clone();
            set.spawn(async move {
                let _permit = match sem.acquire_owned().await {
                    Ok(permit) => permit,
                    Err(_) => return (url, None),
                };
                match download_image(&client, &url, &dir, &filename).await {
                    Ok(local) => (url, Some(local)),
                    Err(error) => {
                        // A failed image is counted by the caller, not fatal: exports fall back to the URL.
                        log::warn!("image download failed {url}: {error}");
                        (url, None)
                    }
                }
            });
        };

    // Prime the window with twice the concurrency, so a slow image never leaves the pipe empty.
    for _ in 0..(IMAGE_DOWNLOAD_CONCURRENCY * 2) {
        if state.is_cancelled() {
            join_set.abort_all();
            return Err(AppError::Cancelled);
        }
        if let Some((url, filename)) = iter.next() {
            spawn_next(&mut join_set, url, filename);
        } else {
            break;
        }
    }

    while let Some(joined) = join_set.join_next().await {
        if state.is_cancelled() {
            join_set.abort_all();
            return Err(AppError::Cancelled);
        }

        if let Ok((url, local)) = joined {
            let ok = local.is_some();
            if let Some(filename) = local {
                results.push((url, filename));
            }
            on_item_done(ok);
        }

        if let Some((url, filename)) = iter.next() {
            spawn_next(&mut join_set, url, filename);
        }
    }

    Ok(results)
}

/// Downloads `url` into `target_dir/filename` unless a file of that name with some bytes in it is
/// already there. A network error is retried; anything else gives up on this image.
async fn download_image(
    client: &reqwest::Client,
    url: &str,
    target_dir: &Path,
    filename: &str,
) -> Result<String, AppError> {
    let dest = target_dir.join(filename);
    if let Ok(meta) = tokio::fs::metadata(&dest).await {
        if meta.is_file() && meta.len() >= MIN_IMAGE_BYTES {
            return Ok(filename.to_string());
        }
    }

    let mut last_err = None;
    for attempt in 0..=IMAGE_MAX_RETRIES {
        if attempt > 0 {
            tokio::time::sleep(Duration::from_millis(500 * u64::from(attempt))).await;
        }

        match fetch_and_save(client, url, &dest).await {
            Ok(()) => return Ok(filename.to_string()),
            Err(err) => {
                last_err = Some(err);
                if !matches!(last_err, Some(AppError::Network(_))) {
                    break;
                }
            }
        }
    }

    Err(last_err.unwrap_or_else(|| AppError::ApiError(format!("Failed to download image: {url}"))))
}

/// Fetches the image and writes it, refusing anything too small to be one.
async fn fetch_and_save(client: &reqwest::Client, url: &str, dest: &Path) -> Result<(), AppError> {
    // Weibo serves its images only to pages that came from Weibo.
    let resp = client
        .get(url)
        .header("Referer", "https://weibo.com/")
        .send()
        .await
        .map_err(AppError::Network)?;

    let status = resp.status();
    if !status.is_success() {
        return Err(AppError::ApiError(format!(
            "HTTP {status} for image: {url}"
        )));
    }

    let bytes = resp.bytes().await.map_err(AppError::Network)?;
    if (bytes.len() as u64) < MIN_IMAGE_BYTES {
        return Err(AppError::ApiError(format!(
            "Image too small ({} bytes): {url}",
            bytes.len()
        )));
    }

    tokio::fs::write(dest, &bytes).await?;
    Ok(())
}
