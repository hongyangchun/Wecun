use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use tokio::fs;

use crate::error::AppError;
use crate::models::{ExportContext, WeiboPost};
use crate::services::file_naming::{format_date_range_for_filename, unified_export_filename};

use super::{author_name, document_title};

fn html_sanitizer() -> &'static ammonia::Builder<'static> {
    static BUILDER: OnceLock<ammonia::Builder<'static>> = OnceLock::new();
    BUILDER.get_or_init(|| {
        let allowed_tags = HashSet::from([
            "a",
            "b",
            "blockquote",
            "br",
            "code",
            "div",
            "em",
            "h1",
            "h2",
            "h3",
            "h4",
            "h5",
            "h6",
            "hr",
            "i",
            "img",
            "li",
            "ol",
            "p",
            "pre",
            "span",
            "strong",
            "table",
            "tbody",
            "td",
            "th",
            "thead",
            "tr",
            "ul",
        ]);
        let tag_attributes = HashMap::from([
            ("a", HashSet::from(["href", "title"])),
            (
                "img",
                HashSet::from(["src", "alt", "title", "width", "height"]),
            ),
            ("th", HashSet::from(["colspan", "rowspan"])),
            ("td", HashSet::from(["colspan", "rowspan"])),
        ]);

        let mut builder = ammonia::Builder::default();
        builder
            .tags(allowed_tags)
            .tag_attributes(tag_attributes)
            .link_rel(None)
            .url_relative(ammonia::UrlRelative::PassThrough);
        builder
    })
}

/// One self-contained `.html` with every post, styled for reading and printing, light and dark.
pub async fn export(
    posts: &[WeiboPost],
    output_dir: impl AsRef<Path>,
    context: &ExportContext,
) -> Result<PathBuf, AppError> {
    let output_dir = output_dir.as_ref();
    fs::create_dir_all(output_dir).await.map_err(AppError::Io)?;

    let author = author_name(context, posts);
    let html = render(posts, &author, context);
    let date_part = format_date_range_for_filename(&context.date_range_label);
    let filename = unified_export_filename(&author, &context.type_label, &date_part, "html");
    let dest = output_dir.join(filename);
    fs::write(&dest, html).await.map_err(AppError::Io)?;
    Ok(dest)
}

fn render(posts: &[WeiboPost], author_name: &str, context: &ExportContext) -> String {
    let mut html = String::with_capacity(64 * 1024);

    let title = document_title(context, author_name);

    html.push_str("<!DOCTYPE html>\n<html lang=\"zh-CN\">\n<head>\n");
    html.push_str("<meta charset=\"UTF-8\">\n");
    html.push_str("<meta name=\"viewport\" content=\"width=device-width, initial-scale=1.0\">\n");
    html.push_str(&format!("<title>{}</title>\n", html_escape(&title)));
    html.push_str("<style>\n");
    html.push_str(CSS);
    html.push_str("\n</style>\n");
    html.push_str("</head>\n<body>\n<div class=\"container\">\n");

    html.push_str("<header>\n");
    html.push_str(&format!("<h1>{}</h1>\n", html_escape(&title)));
    html.push_str(&format!(
        "<p class=\"subtitle\">共 {} 条微博</p>\n",
        posts.len()
    ));
    html.push_str("</header>\n");

    for post in posts {
        html.push_str("<article class=\"post\">\n");

        html.push_str("<div class=\"post-header\">\n");
        html.push_str(&format!(
            "<span class=\"post-author\">{}</span>\n",
            html_escape(&post.author)
        ));
        html.push_str(&format!(
            "<span class=\"post-date\">{}</span>\n",
            html_escape(&post.created_at)
        ));
        html.push_str("</div>\n");

        if let Some(region) = &post.region {
            html.push_str(&format!(
                "<div class=\"post-region\">{}</div>\n",
                html_escape(region)
            ));
        }

        if post.is_repost {
            if let Some(repost_user) = &post.repost_user {
                html.push_str(&format!(
                    "<div class=\"post-repost\">转发自 @{}</div>\n",
                    html_escape(repost_user)
                ));
            }
        }

        html.push_str(&format!(
            "<div class=\"post-content\">{}</div>\n",
            sanitize_html_content(&post.text)
        ));

        if post.is_repost {
            if let Some(repost_text) = &post.repost_text {
                if !repost_text.trim().is_empty() {
                    html.push_str(&format!(
                        "<blockquote class=\"post-repost-content\">{}</blockquote>\n",
                        sanitize_html_content(repost_text)
                    ));
                }
            }
        }

        if !post.images.is_empty() {
            html.push_str("<div class=\"post-images\">\n");
            for (i, img) in post.images.iter().enumerate() {
                let src = img.local_path.as_deref().unwrap_or(&img.original_url);
                html.push_str(&format!(
                    "<figure><img src=\"{}\" alt=\"图片{}\" loading=\"lazy\" /></figure>\n",
                    html_escape(src),
                    i + 1
                ));
            }
            html.push_str("</div>\n");
        }

        html.push_str("<div class=\"post-meta\">\n");
        html.push_str(&format!(
            "<a href=\"{}\">原文链接</a>\n",
            html_escape(&post.source_url)
        ));
        if !post.tags.is_empty() {
            html.push_str(&format!(
                "<span class=\"post-tags\">{}</span>\n",
                html_escape(&post.tags.join(", "))
            ));
        }
        html.push_str("</div>\n");

        html.push_str("</article>\n");
    }

    html.push_str("</div>\n</body>\n</html>\n");
    html
}

fn sanitize_html_content(html: &str) -> String {
    // Pre-process: normalize br tags but preserve existing structure
    let preprocessed = html
        .replace("<br />", "<br>")
        .replace("<br/>", "<br>")
        // Convert consecutive br tags to paragraph breaks only for content without p tags
        .replace("<br><br>", "</p><p>");

    // Don't wrap content that already has block-level structure
    let has_structure = preprocessed.contains("<p>")
        || preprocessed.contains("<div>")
        || preprocessed.contains("<blockquote>")
        || preprocessed.contains("<ul")
        || preprocessed.contains("<ol")
        || preprocessed.contains("<h");

    let content_to_clean = if has_structure {
        preprocessed
    } else if preprocessed.contains("<br>") {
        // Content with br tags but no structure - wrap in p and convert br
        format!("<p>{}</p>", preprocessed.replace("<br>", "<br/>"))
    } else {
        // Plain text content - wrap in p
        format!("<p>{}</p>", preprocessed)
    };

    html_sanitizer().clean(&content_to_clean).to_string()
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

const CSS: &str = r#"
* {
    margin: 0;
    padding: 0;
    box-sizing: border-box;
}

body {
    font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, "Helvetica Neue", Arial, sans-serif;
    background: #f5f5f7;
    color: #1d1d1f;
    line-height: 1.6;
    padding: 20px;
}

.container {
    max-width: 800px;
    margin: 0 auto;
}

header {
    text-align: center;
    margin-bottom: 40px;
    padding: 40px 0;
}

header h1 {
    font-size: 28px;
    font-weight: 600;
    color: #1d1d1f;
    margin-bottom: 8px;
}

.subtitle {
    font-size: 16px;
    color: #86868b;
}

.post {
    background: #fff;
    border-radius: 12px;
    padding: 24px;
    margin-bottom: 16px;
    box-shadow: 0 1px 3px rgba(0, 0, 0, 0.08);
}

.post-header {
    display: flex;
    justify-content: space-between;
    align-items: center;
    margin-bottom: 12px;
}

.post-author {
    font-weight: 600;
    font-size: 16px;
    color: #1d1d1f;
}

.post-date {
    font-size: 14px;
    color: #86868b;
}

.post-region {
    font-size: 13px;
    color: #86868b;
    margin-bottom: 8px;
}

.post-repost {
    font-size: 14px;
    color: #5b5bb4;
    font-style: italic;
    margin-bottom: 8px;
}

.post-repost-content {
    margin: 8px 0 12px;
    padding: 12px 14px;
    border-left: 3px solid #d0d0d8;
    background: #f8f8fa;
    border-radius: 6px;
    font-size: 14px;
    line-height: 1.7;
    color: #48484a;
}

.post-content {
    font-size: 16px;
    line-height: 1.8;
    margin-bottom: 12px;
    word-wrap: break-word;
    /* Preserve line breaks in text content */
    white-space: pre-line;
}

/* Ensure all block-level elements have proper spacing */
.post-content p,
.post-content div,
.post-content blockquote,
.post-content ul,
.post-content ol,
.post-content h1,
.post-content h2,
.post-content h3,
.post-content h4,
.post-content h5,
.post-content h6,
.post-content pre {
    margin-top: 0.8em;
    margin-bottom: 0.8em;
}

/* First element shouldn't have top margin */
.post-content > *:first-child {
    margin-top: 0;
}

/* Last element shouldn't have bottom margin */
.post-content > *:last-child {
    margin-bottom: 0;
}

/* Small inline images (emojis) */
.post-content img[width="20"],
.post-content img[height="20"],
.post-content img[width="21"],
.post-content img[height="21"],
.post-content img[width="22"],
.post-content img[height="22"],
.post-content img[width="23"],
.post-content img[height="23"] {
    max-width: 1.2em !important;
    max-height: 1.2em !important;
    vertical-align: middle !important;
    display: inline !important;
}

/* For emoji images without explicit dimensions but small src URLs */
.post-content img:not([src*="wx4.sinaimg"]):not([src*="large"]) {
    max-width: 1.4em;
    max-height: 1.4em;
    vertical-align: middle;
    display: inline;
}

.post-content a {
    color: #4F6EF7;
    text-decoration: none;
}

.post-content a:hover {
    text-decoration: underline;
}

.post-images {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(200px, 1fr));
    gap: 12px;
    margin-bottom: 12px;
}

.post-images img {
    width: 100%;
    border-radius: 8px;
    object-fit: cover;
}

.post-meta {
    display: flex;
    justify-content: space-between;
    align-items: center;
    padding-top: 12px;
    border-top: 1px solid #f0f0f0;
    font-size: 13px;
}

.post-meta a {
    color: #4F6EF7;
    text-decoration: none;
}

.post-meta a:hover {
    text-decoration: underline;
}

.post-tags {
    color: #86868b;
}

@media print {
    body {
        background: #fff;
        padding: 0;
    }

    .post {
        box-shadow: none;
        border: 1px solid #e5e5e5;
        break-inside: avoid;
    }
}

@media (prefers-color-scheme: dark) {
    body {
        background: #1a1a1a;
        color: #e5e5ea;
    }

    header h1 {
        color: #f5f5f7;
    }

    .subtitle {
        color: #98989d;
    }

    .post {
        background: #2a2a2a;
        box-shadow: 0 1px 3px rgba(0, 0, 0, 0.3);
    }

    .post-author {
        color: #f5f5f7;
    }

    .post-date {
        color: #98989d;
    }

    .post-region {
        color: #98989d;
    }

    .post-content {
        color: #e5e5ea;
    }

    /* Ensure all block-level elements have proper spacing in dark mode */
    
    
    
    
    
    .post-content a {
        color: #7aa2f7;
    }

    .post-meta {
        border-top-color: #3a3a3a;
    }

    .post-meta a {
        color: #7aa2f7;
    }

    .post-tags {
        color: #98989d;
    }
}
"#;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{WeiboImage, WeiboPost};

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
            tags: vec!["测试标签".to_string()],
        }
    }

    fn repost_post(id: &str) -> WeiboPost {
        WeiboPost {
            text: "<p>转发内容</p>".to_string(),
            images: vec![],
            is_repost: true,
            repost_user: Some("原作者".to_string()),
            repost_text: Some("<p>原微博正文</p>".to_string()),
            region: None,
            tags: vec![],
            ..sample_post(id)
        }
    }

    fn render_posts(posts: &[WeiboPost], context: &ExportContext) -> String {
        render(posts, &author_name(context, posts), context)
    }

    fn profile_context() -> ExportContext {
        ExportContext {
            date_range_label: "2024-01-01至2024-01-31".to_string(),
            ..ExportContext::default()
        }
    }

    fn favorites_context() -> ExportContext {
        ExportContext {
            type_label: ExportContext::FAVORITES_TYPE_LABEL.to_string(),
            ..ExportContext::default()
        }
    }

    #[test]
    fn escapes_html_special_characters() {
        assert_eq!(html_escape("<script>"), "&lt;script&gt;");
        assert_eq!(html_escape("&"), "&amp;");
        assert_eq!(html_escape("\"quoted\""), "&quot;quoted&quot;");
        assert_eq!(html_escape("'single'"), "&#39;single&#39;");
    }

    #[test]
    fn sanitize_keeps_whats_readable_and_drops_the_rest() {
        let kept = sanitize_html_content(
            r#"<p>Hello <b>world</b> <a href="https://example.com">Link</a></p>"#,
        );
        assert!(kept.contains("<p>") && kept.contains("<b>") && kept.contains("href="));

        let dropped = sanitize_html_content("<p>Hello <script>alert('xss')</script></p>");
        assert!(!dropped.contains("<script>") && !dropped.contains("alert"));

        assert!(sanitize_html_content("Line 1<br>Line 2").contains("<br"));
    }

    #[test]
    fn a_profile_export_is_titled_after_its_blogger() {
        let html = render_posts(&[sample_post("test-1")], &profile_context());

        assert!(html.contains("<!DOCTYPE html>"));
        assert!(html.contains("<title>测试用户 的微博导出</title>"));
        assert!(html.contains("测试微博内容"));
        assert!(html.contains("发布于 北京"));
        assert!(html.contains("<img src=\"images/img.jpg\""));
        assert!(html.contains("<a href=\"https://weibo.com/123/test-1\">原文链接</a>"));
        assert!(html.contains("测试标签"));
    }

    #[test]
    fn a_favorites_export_is_titled_after_the_account() {
        let html = render_posts(&[sample_post("fav-1")], &favorites_context());

        assert!(html.contains("<h1>我收藏的微博</h1>"));
        assert!(
            html.contains("<span class=\"post-author\">测试用户</span>"),
            "each post still names its own author"
        );
    }

    #[test]
    fn a_repost_names_who_it_came_from_and_quotes_them() {
        let html = render_posts(&[repost_post("repost-1")], &profile_context());

        assert!(html.contains("转发自 @原作者"));
        assert!(html
            .contains("<blockquote class=\"post-repost-content\"><p>原微博正文</p></blockquote>"));
    }

    #[test]
    fn every_post_is_its_own_article_under_a_count() {
        let posts = vec![
            sample_post("multi-1"),
            sample_post("multi-2"),
            repost_post("multi-3"),
        ];
        let html = render_posts(&posts, &profile_context());

        assert!(html.contains("共 3 条微博"));
        assert_eq!(html.matches("<article").count(), 3);
        assert!(render_posts(&[], &profile_context()).contains("共 0 条微博"));
    }

    #[test]
    fn the_document_carries_its_styles_for_screen_print_and_dark_mode() {
        let html = render_posts(&[], &profile_context());

        assert!(html.contains("<style>") && html.contains(".post {"));
        assert!(html.contains("@media print"));
        assert!(html.contains("@media (prefers-color-scheme: dark)"));
        assert_eq!(
            html.matches(".post-content p,").count(),
            1,
            "the spacing rule is written once, not again for dark mode"
        );
    }

    #[tokio::test]
    async fn export_writes_one_html_file_named_after_author_type_and_dates() {
        let dir = std::env::temp_dir().join(format!("wecun-html-export-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);

        let written = export(&[sample_post("export-1")], &dir, &profile_context())
            .await
            .expect("Export should succeed");

        assert_eq!(
            written.file_name().and_then(|n| n.to_str()),
            Some("测试用户_微博备份_2024-01-01-2024-01-31.html")
        );
        let content = std::fs::read_to_string(&written).unwrap();
        assert!(content.starts_with("<!DOCTYPE html>") && content.contains("测试微博内容"));

        std::fs::remove_dir_all(&dir).ok();
    }
}
