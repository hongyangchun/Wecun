//! Markdown exports: everything in one file, or one file per post for Obsidian.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use tokio::fs;

use crate::error::AppError;
use crate::models::{ExportContext, WeiboPost};
use crate::services::file_naming::{
    dedupe_filenames, format_date_range_for_filename, obsidian_post_filename,
    unified_export_filename,
};
use crate::utils::html::{html_to_markdown_rich, strip_html_tags};

use super::{author_name, yaml_escape};

/// One `.md` with every post, oldest last, headed by author, date range and count.
pub async fn export_single(
    posts: &[WeiboPost],
    output_dir: &Path,
    context: &ExportContext,
) -> Result<PathBuf, AppError> {
    let mut content = String::new();
    content.push_str("# 微博备份\n\n");
    content.push_str(&format!("时间范围：{}\n\n", context.date_range_label));
    content.push_str(&format!("共 {} 条微博\n\n", posts.len()));
    content.push_str("---\n\n");

    for post in posts {
        content.push_str(&format_post(post, false));
        content.push_str("\n---\n\n");
    }

    let date_part = format_date_range_for_filename(&context.date_range_label);
    let filename = unified_export_filename(
        &author_name(context, posts),
        &context.type_label,
        &date_part,
        "md",
    );
    let dest = output_dir.join(filename);
    fs::write(&dest, content).await.map_err(AppError::Io)?;
    Ok(dest)
}

/// One `.md` per post under `obsidian/`, each with YAML front matter, plus `obsidian/index.md`
/// linking to them all. Returns the path of the index.
pub async fn export_per_post(
    posts: &[WeiboPost],
    output_dir: &Path,
    context: &ExportContext,
) -> Result<PathBuf, AppError> {
    let posts_dir = output_dir.join("obsidian");
    fs::create_dir_all(&posts_dir).await.map_err(AppError::Io)?;

    let index_title = if context.is_favorites() {
        format!("{}目录", ExportContext::FAVORITES_TYPE_LABEL)
    } else {
        format!("{} 的微博目录", author_name(context, posts))
    };
    let mut index = format!("# {index_title}\n\n");

    let filenames = dedupe_filenames(
        &posts
            .iter()
            .map(|post| obsidian_post_filename(&post.created_at, &title_hint(post), "md"))
            .collect::<Vec<_>>(),
    );

    let mut written_files: HashSet<String> = HashSet::with_capacity(filenames.len() + 1);
    for (post, filename) in posts.iter().zip(filenames) {
        fs::write(posts_dir.join(&filename), format_post(post, true))
            .await
            .map_err(AppError::Io)?;
        index.push_str(&format!(
            "- [{} — {}](./{})\n",
            post.author, post.created_at, filename
        ));
        written_files.insert(filename);
    }

    let index_path = posts_dir.join("index.md");
    fs::write(&index_path, index).await.map_err(AppError::Io)?;
    written_files.insert("index.md".to_string());

    remove_stale_markdown_files(&posts_dir, &written_files).await;
    Ok(index_path)
}

async fn remove_stale_markdown_files(posts_dir: &Path, keep: &HashSet<String>) {
    let Ok(mut entries) = fs::read_dir(posts_dir).await else {
        return;
    };
    while let Ok(Some(entry)) = entries.next_entry().await {
        let Ok(file_type) = entry.file_type().await else {
            continue;
        };
        if !file_type.is_file() {
            continue;
        }
        let path = entry.path();
        let is_markdown = path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("md"));
        if !is_markdown {
            continue;
        }
        let Some(name) = entry.file_name().to_str().map(str::to_string) else {
            continue;
        };
        if !keep.contains(&name) {
            let _ = fs::remove_file(path).await;
        }
    }
}

/// The first words of the post, for its file name.
fn title_hint(post: &WeiboPost) -> String {
    strip_html_tags(&post.text)
}

fn format_post(post: &WeiboPost, per_post_file: bool) -> String {
    let mut md = String::new();

    if per_post_file {
        md.push_str(&frontmatter(post));
    } else {
        md.push_str(&format!(
            "**{}** · {} · [原文链接]({})\n\n",
            post.author, post.created_at, post.source_url
        ));
    }

    md.push_str(&html_to_markdown_rich(&post.text));
    md.push_str("\n\n");

    if post.is_repost {
        if let Some(repost_user) = &post.repost_user {
            md.push_str(&format!("> 转发自 @{repost_user}\n"));
        }
        if let Some(repost_text) = &post.repost_text {
            let repost_md = html_to_markdown_rich(repost_text);
            if !repost_md.is_empty() {
                if post.repost_user.is_some() {
                    md.push_str(">\n");
                }
                for line in repost_md.lines() {
                    if line.trim().is_empty() {
                        md.push_str(">\n");
                    } else {
                        md.push_str(&format!("> {line}\n"));
                    }
                }
            }
        }
        if post.repost_user.is_some() || post.repost_text.is_some() {
            md.push('\n');
        }
    }

    if !post.images.is_empty() {
        md.push_str("### 图片\n\n");
        for (i, img) in post.images.iter().enumerate() {
            let img_ref = match img.local_path.as_deref() {
                // The per-post files live one level down from the images.
                Some(path) if per_post_file => format!("../{path}"),
                Some(path) => path.to_string(),
                None => img.original_url.clone(),
            };
            md.push_str(&format!("![图片{}]({img_ref})\n\n", i + 1));
        }
    }

    md
}

fn frontmatter(post: &WeiboPost) -> String {
    let mut result = String::from("---\n");
    result.push_str(&format!("author: \"{}\"\n", yaml_escape(&post.author)));
    result.push_str(&format!(
        "created_at: \"{}\"\n",
        yaml_escape(&post.created_at)
    ));
    result.push_str(&format!(
        "source_url: \"{}\"\n",
        yaml_escape(&post.source_url)
    ));
    if !post.tags.is_empty() {
        result.push_str("tags:\n");
        for tag in &post.tags {
            result.push_str(&format!("  - \"{}\"\n", yaml_escape(tag)));
        }
    }
    result.push_str("---\n\n");
    result
}
