//! What the profile of a blogger is made of: statistics computed here, and optionally a reading
//! by an AI model the user brings a key for.

pub mod ai_key;
pub mod deepseek_client;
pub mod local_analyzer;
pub mod models;

use tauri::{AppHandle, Runtime};

use crate::error::AppError;
use crate::services::cache;
pub use deepseek_client::DeepSeekClient;

use models::ProfileResult;

/// Local statistics over the saved posts, plus the AI deep profile when the user has set a key.
///
/// A failed AI call does not fail the analysis: the report shows the local statistics and says
/// what is missing and why.
pub async fn analyze<R: Runtime>(
    output_dir: &str,
    app: &AppHandle<R>,
) -> Result<ProfileResult, AppError> {
    let bundle = cache::load_cache_bundle(output_dir).await?;
    let posts = bundle.posts;

    if posts.is_empty() {
        return Err(AppError::ApiError("没有可分析的微博数据".to_string()));
    }

    let (posts, local_stats) = tokio::task::spawn_blocking(move || {
        let stats = local_analyzer::LocalAnalyzer::analyze(&posts);
        (posts, stats)
    })
    .await
    .map_err(|error| AppError::ApiError(format!("本地分析任务异常: {error}")))?;

    let api_key = ai_key::read(app);
    let ai_configured = api_key.is_some();
    let (deep_profile, ai_error) = match api_key {
        Some(key) => match DeepSeekClient::new(key).analyze(&posts).await {
            Ok(profile) => (Some(profile), None),
            Err(error) => {
                log::warn!("AI profile analysis failed: {error}");
                (None, Some(error))
            }
        },
        None => (None, None),
    };

    let author_name = posts
        .iter()
        .map(|post| post.author.trim())
        .find(|author| !author.is_empty())
        .map(str::to_string);

    Ok(ProfileResult {
        author_name,
        basic_stats: local_stats.basic_stats,
        content_analysis: local_stats.content_analysis,
        influence_metrics: local_stats.influence_metrics,
        deep_profile,
        ai_configured,
        ai_error,
    })
}
