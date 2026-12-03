//! Turning a finished backup into files the user can open. Reads the backup, never the network.
//!
//! Every format agrees on what the backup is called: the signed-in account for favorites, the
//! blogger otherwise. That rule lives here, once.

pub mod html;
pub mod markdown;
pub mod profile;

use std::path::{Path, PathBuf};

use crate::error::AppError;
use crate::models::{ExportContext, ExportFormat, WeiboPost};

/// How the UI names each format.
pub fn format_label(format: &ExportFormat) -> &'static str {
    match format {
        ExportFormat::MarkdownSingle => "Markdown",
        ExportFormat::MarkdownObsidian => "Markdown (Obsidian兼容)",
        ExportFormat::Html => "HTML",
    }
}

/// Writes the posts in `format` into `output_dir`. Returns the file that was written; for the
/// Obsidian format, the index that links to every post.
pub async fn export_posts(
    posts: &[WeiboPost],
    output_dir: &str,
    context: &ExportContext,
    format: ExportFormat,
) -> Result<PathBuf, AppError> {
    let output_dir = Path::new(output_dir);
    match format {
        ExportFormat::MarkdownSingle => markdown::export_single(posts, output_dir, context).await,
        ExportFormat::MarkdownObsidian => {
            markdown::export_per_post(posts, output_dir, context).await
        }
        ExportFormat::Html => html::export(posts, output_dir, context).await,
    }
}

/// The account for favorites; otherwise the first post's author, or a placeholder when Weibo gave
/// none. This is the name files and headings carry.
pub fn author_name(context: &ExportContext, posts: &[WeiboPost]) -> String {
    if context.is_favorites() {
        return ExportContext::FAVORITES_AUTHOR.to_string();
    }
    posts
        .iter()
        .map(|post| post.author.trim())
        .find(|author| !author.is_empty())
        .unwrap_or(ExportContext::DEFAULT_AUTHOR)
        .to_string()
}

/// The heading of the whole document.
pub fn document_title(context: &ExportContext, author: &str) -> String {
    if context.is_favorites() {
        "我收藏的微博".to_string()
    } else {
        format!("{author} 的微博导出")
    }
}

/// Quotes a value for a YAML front matter field.
fn yaml_escape(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\r', "\\r")
        .replace('\n', "\\n")
}

#[cfg(test)]
mod tests {
    use super::yaml_escape;

    #[test]
    fn escapes_backslashes_quotes_and_newlines_for_yaml() {
        assert_eq!(
            yaml_escape("a\\b \"quoted\"\r\nnext"),
            "a\\\\b \\\"quoted\\\"\\r\\nnext"
        );
    }
}
