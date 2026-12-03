//! Saving the images of a backup into its `images/` directory, a few at a time. An image that is
//! already there is not fetched again, so a stopped download resumes without re-downloading.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use reqwest::StatusCode;
use tokio::sync::Semaphore;
use tokio::task::JoinSet;

use crate::error::AppError;
use crate::state::AppState;

const IMAGE_DOWNLOAD_CONCURRENCY: usize = 4;
const IMAGE_MAX_RETRIES: u32 = 2;
const DEFAULT_RETRY_DELAY: Duration = Duration::from_millis(500);
/// Smaller than this is an error page or a placeholder, not the picture.
const MIN_IMAGE_BYTES: u64 = 100;

enum FetchError {
    Retryable(AppError),
    Fatal(AppError),
}

/// Downloads a batch of `(url, filename)` images a few at a time, skipping the ones already on
/// disk, retrying transient errors, and stopping as soon as the download is cancelled.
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
                match download_image(&client, &url, &dir, &filename, DEFAULT_RETRY_DELAY).await {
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

    loop {
        let joined = tokio::select! {
            biased;
            _ = state.wait_cancelled() => {
                join_set.abort_all();
                return Err(AppError::Cancelled);
            }
            next = join_set.join_next() => match next {
                Some(joined) => joined,
                None => break,
            },
        };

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
/// already there. Transient network/429/5xx errors are retried; anything else gives up on this image.
async fn download_image(
    client: &reqwest::Client,
    url: &str,
    target_dir: &Path,
    filename: &str,
    retry_delay: Duration,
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
            tokio::time::sleep(retry_delay.saturating_mul(attempt)).await;
        }

        match fetch_and_save(client, url, &dest).await {
            Ok(()) => return Ok(filename.to_string()),
            Err(FetchError::Retryable(err)) => {
                last_err = Some(err);
            }
            Err(FetchError::Fatal(err)) => {
                last_err = Some(err);
                break;
            }
        }
    }

    Err(last_err.unwrap_or_else(|| AppError::ApiError(format!("Failed to download image: {url}"))))
}

/// Fetches the image and writes it atomically via a staging `.tmp` file, refusing anything too
/// small to be a real picture.
async fn fetch_and_save(
    client: &reqwest::Client,
    url: &str,
    dest: &Path,
) -> Result<(), FetchError> {
    // Weibo serves its images only to pages that came from Weibo.
    let resp = client
        .get(url)
        .header("Referer", "https://weibo.com/")
        .send()
        .await
        .map_err(|err| FetchError::Retryable(AppError::Network(err)))?;

    let status = resp.status();
    if !status.is_success() {
        let err = AppError::ApiError(format!("HTTP {status} for image: {url}"));
        return Err(if is_retryable_status(status) {
            FetchError::Retryable(err)
        } else {
            FetchError::Fatal(err)
        });
    }

    let bytes = resp
        .bytes()
        .await
        .map_err(|err| FetchError::Retryable(AppError::Network(err)))?;
    if (bytes.len() as u64) < MIN_IMAGE_BYTES {
        return Err(FetchError::Fatal(AppError::ApiError(format!(
            "Image too small ({} bytes): {url}",
            bytes.len()
        ))));
    }

    write_file_atomic(dest, &bytes)
        .await
        .map_err(FetchError::Fatal)?;
    Ok(())
}

fn is_retryable_status(status: StatusCode) -> bool {
    status == StatusCode::TOO_MANY_REQUESTS || status.is_server_error()
}

fn temp_path_for(dest: &Path) -> PathBuf {
    let mut tmp = OsString::from(dest.as_os_str());
    tmp.push(".tmp");
    PathBuf::from(tmp)
}

async fn write_file_atomic(dest: &Path, bytes: &[u8]) -> Result<(), AppError> {
    let tmp_path = temp_path_for(dest);
    if let Err(err) = tokio::fs::write(&tmp_path, bytes).await {
        let _ = tokio::fs::remove_file(&tmp_path).await;
        return Err(AppError::Io(err));
    }
    if let Err(err) = tokio::fs::rename(&tmp_path, dest).await {
        let _ = tokio::fs::remove_file(dest).await;
        if tokio::fs::rename(&tmp_path, dest).await.is_err() {
            let _ = tokio::fs::remove_file(&tmp_path).await;
            return Err(AppError::Io(err));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "wecun-img-store-{name}-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn read_headers(stream: &std::net::TcpStream) {
        let mut reader = BufReader::new(stream);
        loop {
            let mut line = String::new();
            if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" || line == "\n" {
                break;
            }
        }
    }

    #[tokio::test]
    async fn downloads_valid_image_atomically_without_leaving_tmp_file() {
        let dir = temp_dir("atomic");
        let payload = vec![b'A'; 256];
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let body = payload.clone();

        let server = std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                read_headers(&stream);
                let header = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(header.as_bytes());
                let _ = stream.write_all(&body);
                let _ = stream.flush();
            }
        });

        let state = AppState::default();
        let client = reqwest::Client::new();
        let url = format!("http://{addr}/pic.jpg");
        let saved = download_images_concurrent(
            &client,
            vec![(url.clone(), "pic.jpg".to_string())],
            &dir,
            &state,
            |_| {},
        )
        .await
        .unwrap();

        assert_eq!(saved, vec![(url, "pic.jpg".to_string())]);
        assert_eq!(std::fs::read(dir.join("pic.jpg")).unwrap(), payload);
        assert!(!temp_path_for(&dir.join("pic.jpg")).exists());

        let _ = server.join();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn skips_existing_image_above_minimum_size() {
        let dir = temp_dir("skip");
        let existing = vec![b'X'; 150];
        std::fs::write(dir.join("cached.jpg"), &existing).unwrap();

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        listener.set_nonblocking(true).unwrap();

        let state = AppState::default();
        let client = reqwest::Client::new();
        let url = format!("http://{addr}/cached.jpg");
        let saved = download_images_concurrent(
            &client,
            vec![(url.clone(), "cached.jpg".to_string())],
            &dir,
            &state,
            |_| {},
        )
        .await
        .unwrap();

        assert_eq!(saved, vec![(url, "cached.jpg".to_string())]);
        assert!(
            listener.accept().is_err(),
            "existing valid image must not issue a network request"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn retries_transient_server_error_and_succeeds() {
        let dir = temp_dir("retry-503");
        let payload = vec![b'B'; 200];
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let hits = Arc::new(AtomicUsize::new(0));
        let hits_clone = Arc::clone(&hits);
        let body = payload.clone();

        let server = std::thread::spawn(move || {
            for attempt in 0..2 {
                let Ok((mut stream, _)) = listener.accept() else {
                    break;
                };
                hits_clone.fetch_add(1, Ordering::SeqCst);
                read_headers(&stream);
                if attempt == 0 {
                    let reply = "HTTP/1.1 503 Service Unavailable\r\nContent-Length: 4\r\nConnection: close\r\n\r\nbusy";
                    let _ = stream.write_all(reply.as_bytes());
                } else {
                    let header = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = stream.write_all(header.as_bytes());
                    let _ = stream.write_all(&body);
                }
                let _ = stream.flush();
            }
        });

        let client = reqwest::Client::new();
        let url = format!("http://{addr}/retry.jpg");
        let saved = download_image(&client, &url, &dir, "retry.jpg", Duration::from_millis(5))
            .await
            .unwrap();

        assert_eq!(saved, "retry.jpg");
        assert_eq!(hits.load(Ordering::SeqCst), 2);
        assert_eq!(std::fs::read(dir.join("retry.jpg")).unwrap(), payload);

        let _ = server.join();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn cancels_promptly_while_image_request_is_blocked() {
        let dir = temp_dir("cancel");
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();

        let server = std::thread::spawn(move || {
            if let Ok((stream, _)) = listener.accept() {
                read_headers(&stream);
                // Hold the socket open without replying so cancellation interrupts the flight.
                std::thread::sleep(Duration::from_millis(600));
            }
        });

        let state = Arc::new(AppState::default());
        let state_cancel = Arc::clone(&state);
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(40)).await;
            state_cancel.cancel();
        });

        let client = reqwest::Client::new();
        let url = format!("http://{addr}/slow.jpg");
        let started = Instant::now();
        let result = download_images_concurrent(
            &client,
            vec![(url, "slow.jpg".to_string())],
            &dir,
            &state,
            |_| {},
        )
        .await;

        assert!(matches!(result, Err(AppError::Cancelled)));
        assert!(
            started.elapsed() < Duration::from_millis(400),
            "cancellation took {:?}",
            started.elapsed()
        );
        assert!(!dir.join("slow.jpg").exists());
        assert!(!temp_path_for(&dir.join("slow.jpg")).exists());

        let _ = server.join();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
