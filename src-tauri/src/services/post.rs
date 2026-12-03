//! What a Weibo post is, as far as this app is concerned: how its date is written, when its text is
//! a truncated long post, how the raw API shape becomes the stored one. Pure functions, no I/O.

use std::collections::HashSet;
use std::path::Path;

use chrono::{DateTime, Datelike, FixedOffset, TimeZone, Utc};

use crate::models::{ExportContext, RawPost, WeiboImage, WeiboPost};

/// The timezone Weibo writes dates in and the UI picks date ranges in.
const WEIBO_OFFSET_SECONDS: i32 = 8 * 3600;

pub fn needs_long_text(raw: &RawPost) -> bool {
    raw.is_long_text == Some(true) || raw.text.contains("展开") || raw.text.contains("全文")
}

/// Count visible characters in text, excluding HTML tags. This decides the min_text_length filter.
pub fn count_visible_chars(html: &str) -> usize {
    let mut in_tag = false;
    let mut count = 0;

    for c in html.chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            // Only non-whitespace characters count.
            c if !in_tag && !c.is_whitespace() => count += 1,
            _ => {}
        }
    }

    count
}

pub fn parse_weibo_datetime(created_at: &str) -> Option<DateTime<FixedOffset>> {
    let created_at = created_at.trim();
    if created_at.is_empty() {
        return None;
    }

    let offset = FixedOffset::east_opt(WEIBO_OFFSET_SECONDS)?;

    // Standard Weibo format: "Wed Mar 19 09:53:32 +0800 2014"
    if let Ok(dt) = DateTime::parse_from_str(created_at, "%a %b %e %H:%M:%S %z %Y") {
        return Some(dt);
    }

    // Format: "2024-03-19 09:53:32"
    if let Ok(dt) = chrono::NaiveDateTime::parse_from_str(created_at, "%Y-%m-%d %H:%M:%S") {
        if let Some(dt_with_tz) = offset.from_local_datetime(&dt).single() {
            return Some(dt_with_tz);
        }
    }

    // Relative formats (often used in some API views)
    let now_utc = Utc::now();

    if let Some(dt) = parse_relative(created_at, now_utc, offset) {
        return Some(dt);
    }

    // Format: "04-07 10:00" (Current year)
    if created_at.len() == 11
        && created_at.chars().nth(2) == Some('-')
        && created_at.chars().nth(5) == Some(' ')
    {
        let year = now_utc.with_timezone(&offset).year();
        let full_date = format!("{year}-{created_at}");
        if let Ok(dt) = chrono::NaiveDateTime::parse_from_str(&full_date, "%Y-%m-%d %H:%M") {
            if let Some(dt_with_tz) = offset.from_local_datetime(&dt).single() {
                return Some(dt_with_tz);
            }
        }
    }

    // Fallback for YYYY-MM-DD
    if let Some(date_prefix) = created_at.get(..10) {
        if date_prefix.contains('-') {
            if let Ok(date) = chrono::NaiveDate::parse_from_str(date_prefix, "%Y-%m-%d") {
                if let Some(dt) = date.and_hms_opt(0, 0, 0) {
                    if let Some(dt_with_tz) = offset.from_local_datetime(&dt).single() {
                        return Some(dt_with_tz);
                    }
                }
            }
        }
    }

    None
}

/// "30秒前", "5分钟前", "3小时前", "今天 12:30", "昨天 09:00": dates relative to `now`.
fn parse_relative(
    created_at: &str,
    now: DateTime<Utc>,
    offset: FixedOffset,
) -> Option<DateTime<FixedOffset>> {
    let number_before = |marker: char| -> Option<i64> {
        created_at
            .split(marker)
            .next()
            .and_then(|s| s.trim().parse::<i64>().ok())
    };
    let ago =
        |seconds: i64| Some((now - chrono::Duration::seconds(seconds)).with_timezone(&offset));

    if created_at.contains("秒前") {
        return ago(number_before('秒')?);
    }
    if created_at.contains("分钟前") {
        return ago(number_before('分')? * 60);
    }
    if created_at.contains("小时前") {
        return ago(number_before('小')? * 3600);
    }

    let (hour, minute) = clock_time(created_at)?;
    let date = if created_at.contains("今天") {
        now.with_timezone(&offset).date_naive()
    } else if created_at.contains("昨天") {
        (now - chrono::Duration::days(1))
            .with_timezone(&offset)
            .date_naive()
    } else {
        return None;
    };
    offset
        .from_local_datetime(&date.and_hms_opt(hour, minute, 0)?)
        .single()
}

/// "… 12:30" → (12, 30). A time that does not parse reads as 00:00, as it always did.
fn clock_time(text: &str) -> Option<(u32, u32)> {
    let hm = text.split_whitespace().nth(1)?;
    let mut parts = hm.split(':');
    let hour = parts
        .next()
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(0);
    let minute = parts
        .next()
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(0);
    Some((hour, minute))
}

/// The post's time as a Unix timestamp, or 0 when its date cannot be read.
pub fn parse_weibo_date_to_timestamp(created_at: &str) -> i64 {
    parse_weibo_datetime(created_at)
        .map(|dt| dt.timestamp())
        .unwrap_or(0)
}

/// Puts the full text of a long post where the truncated one was, on the post and on the post it
/// retweets.
pub fn normalize_raw_post_for_export(
    mut raw: RawPost,
    top_level_long_text: Option<String>,
    retweeted_long_text: Option<String>,
) -> RawPost {
    if let Some(text) = top_level_long_text.filter(|text| !text.is_empty()) {
        raw.text = text;
    }

    if let Some(retweeted) = raw.retweeted_status.as_mut() {
        if let Some(text) = retweeted_long_text.filter(|text| !text.is_empty()) {
            retweeted.text = text;
        }
    }

    raw
}

pub fn image_extension(url: &str) -> String {
    let cleaned = url.split(['?', '#']).next().unwrap_or(url);

    Path::new(cleaned)
        .extension()
        .and_then(|ext| ext.to_str())
        .filter(|ext| !ext.is_empty())
        .map(|ext| ext.to_ascii_lowercase())
        .unwrap_or_else(|| "jpg".to_string())
}

/// "2024-01-01至2024-01-31" for a window, "全部时间" without one. Stored in the cache and shown in
/// exports, so the wording is part of the backup format.
pub fn format_date_range_label(start_timestamp: Option<i64>, end_timestamp: Option<i64>) -> String {
    match (
        start_timestamp.and_then(timestamp_to_weibo_date),
        end_timestamp.and_then(timestamp_to_weibo_date),
    ) {
        (Some(start), Some(end)) => format!("{start}至{end}"),
        _ => ExportContext::ALL_TIME_LABEL.to_string(),
    }
}

fn timestamp_to_weibo_date(timestamp: i64) -> Option<String> {
    let offset = FixedOffset::east_opt(WEIBO_OFFSET_SECONDS)?;
    Some(
        Utc.timestamp_opt(timestamp, 0)
            .single()?
            .with_timezone(&offset)
            .format("%Y-%m-%d")
            .to_string(),
    )
}

/// Converts one raw post into the normalized shape the app stores and exports.
///
/// `uid` is the blogger being backed up; for favorites, where every post has its own author, it is
/// empty and the post's own author is used for the source link.
pub fn to_weibo_post(raw: &RawPost, uid: &str) -> WeiboPost {
    let author = raw
        .user
        .as_ref()
        .map(|u| u.screen_name.clone())
        .unwrap_or_default();

    let is_repost = raw.retweeted_status.is_some();
    let repost_user = raw
        .retweeted_status
        .as_ref()
        .and_then(|r| r.user.as_ref())
        .map(|u| u.screen_name.clone());
    let repost_text = raw
        .retweeted_status
        .as_ref()
        .map(|r| r.text.clone())
        .filter(|t| !t.trim().is_empty());

    let uid_for_url = if uid.is_empty() {
        raw.user
            .as_ref()
            .map(|u| u.id.to_string())
            .unwrap_or_else(|| "unknown".to_string())
    } else {
        uid.to_string()
    };
    let source_url = format!("https://weibo.com/{}/{}", uid_for_url, raw.mblogid);

    WeiboPost {
        mblogid: raw.mblogid.clone(),
        created_at: raw.created_at.clone(),
        text: raw.text.clone(),
        images: parse_images(&raw.pic_infos, raw.pic_ids.as_deref()),
        is_repost,
        repost_user,
        repost_text,
        region: raw.region_name.clone(),
        source_url,
        author,
        tags: extract_tags(raw),
    }
}

fn extract_tags(raw: &RawPost) -> Vec<String> {
    let mut tags = Vec::new();

    if let Some(tag_struct) = &raw.tag_struct {
        for item in tag_struct {
            if let Some(name) = item.get("tagName").and_then(|v| v.as_str()) {
                tags.push(name.to_string());
            }
        }
    }

    if let Some(topic_struct) = &raw.topic_struct {
        if let Some(arr) = topic_struct.as_array() {
            for item in arr {
                if let Some(name) = item
                    .get("title")
                    .or_else(|| item.get("topic_title"))
                    .and_then(|v| v.as_str())
                {
                    tags.push(name.to_string());
                }
            }
        }
    }

    tags.extend(extract_hashtags_from_text(&raw.text));

    tags.sort();
    tags.dedup();
    tags
}

/// `#话题#` pairs in the HTML text. Whatever lies between the hashes must not contain a tag, or
/// the markup around a link would end up in the tag.
fn extract_hashtags_from_text(text: &str) -> Vec<String> {
    let mut result = Vec::new();
    let chars: Vec<char> = text.chars().collect();
    let len = chars.len();
    let mut i = 0;

    while i < len {
        if chars[i] == '#' {
            let start = i + 1;
            let mut end = start;
            while end < len && chars[end] != '#' {
                end += 1;
            }
            if end < len && end > start {
                let tag: String = chars[start..end].iter().collect();
                if !tag.contains('<') && !tag.contains('>') {
                    result.push(tag);
                }
                i = end + 1;
                continue;
            }
        }
        i += 1;
    }

    result
}

fn parse_images(
    pic_infos: &Option<serde_json::Value>,
    pic_ids: Option<&[String]>,
) -> Vec<WeiboImage> {
    let Some(obj) = pic_infos else {
        return vec![];
    };
    let Some(map) = obj.as_object() else {
        return vec![];
    };

    if let Some(ids) = pic_ids.filter(|ids| !ids.is_empty()) {
        let mut seen = HashSet::with_capacity(ids.len());
        let mut images = Vec::with_capacity(map.len());
        for id in ids {
            if seen.insert(id.as_str()) {
                if let Some(image) = map.get(id).and_then(parse_single_image) {
                    images.push(image);
                }
            }
        }
        for (id, value) in map {
            if !seen.contains(id.as_str()) {
                if let Some(image) = parse_single_image(value) {
                    images.push(image);
                }
            }
        }
        return images;
    }

    map.values().filter_map(parse_single_image).collect()
}

fn parse_single_image(value: &serde_json::Value) -> Option<WeiboImage> {
    let preferred = value
        .get("large")
        .or_else(|| value.get("original"))
        .or_else(|| value.get("largest"))?;
    let url = preferred.get("url")?.as_str()?.trim();
    if url.is_empty() {
        return None;
    }
    let width = json_dimension(preferred.get("width"));
    let height = json_dimension(preferred.get("height"));
    Some(WeiboImage {
        // Weibo writes protocol-relative URLs for some sizes.
        original_url: if url.starts_with("http") {
            url.to_string()
        } else {
            format!("https:{url}")
        },
        local_path: None,
        width,
        height,
    })
}

fn json_dimension(value: Option<&serde_json::Value>) -> u32 {
    match value {
        Some(serde_json::Value::Number(num)) => num
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .unwrap_or(0),
        Some(serde_json::Value::String(text)) => text.trim().parse::<u32>().unwrap_or(0),
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn parses_the_standard_weibo_format() {
        assert_eq!(
            parse_weibo_date_to_timestamp("Wed Mar 19 09:53:32 +0800 2014"),
            1395194012
        );
    }

    #[test]
    fn parses_iso_like_formats_in_weibo_time() {
        assert_eq!(
            parse_weibo_date_to_timestamp("2024-03-19 09:53:32"),
            1710813212
        );
        assert_eq!(parse_weibo_date_to_timestamp("2024-03-19"), 1710777600);
    }

    #[test]
    fn parses_relative_formats_against_now() {
        let now = Utc::now().timestamp();
        let seconds_ago = parse_weibo_date_to_timestamp("30秒前");
        assert!(seconds_ago <= now && seconds_ago >= now - 60);

        let minutes_ago = parse_weibo_date_to_timestamp("5分钟前");
        assert!(minutes_ago <= now - 240 && minutes_ago >= now - 360);

        let today = parse_weibo_date_to_timestamp("今天 00:00");
        assert!(today <= now && today > now - 86400);

        let yesterday = parse_weibo_date_to_timestamp("昨天 10:00");
        assert!(yesterday < now && yesterday > now - 172800);

        assert!(parse_weibo_date_to_timestamp("04-07 10:00") > 0);
    }

    #[test]
    fn unparseable_dates_read_as_zero_so_the_post_is_kept_not_dropped() {
        assert_eq!(parse_weibo_date_to_timestamp(""), 0);
        assert_eq!(parse_weibo_date_to_timestamp("invalid date format"), 0);
        assert_eq!(parse_weibo_date_to_timestamp(" sometime "), 0);
    }

    #[test]
    fn counts_visible_characters_only() {
        assert_eq!(count_visible_chars("<p>Hello <b>world</b></p>"), 10);
        assert_eq!(count_visible_chars("Hello   world"), 10);
        assert_eq!(count_visible_chars(""), 0);
    }

    #[test]
    fn asks_for_the_long_text_when_the_flag_is_set_or_the_text_says_so() {
        assert!(needs_long_text(&RawPost {
            is_long_text: Some(true),
            text: "Short".to_string(),
            ..Default::default()
        }));
        assert!(needs_long_text(&RawPost {
            is_long_text: Some(false),
            text: "点击展开全文".to_string(),
            ..Default::default()
        }));
        assert!(!needs_long_text(&RawPost {
            is_long_text: Some(false),
            text: "Normal short post".to_string(),
            ..Default::default()
        }));
    }

    #[test]
    fn puts_the_long_text_on_the_post_and_on_the_retweeted_post() {
        let mut raw =
            normalize_raw_post_for_export(RawPost::default(), Some("Long text".to_string()), None);
        assert_eq!(raw.text, "Long text");

        raw = normalize_raw_post_for_export(raw, None, None);
        assert_eq!(raw.text, "Long text", "no long text leaves the text alone");

        raw.retweeted_status = Some(Box::new(RawPost {
            text: "Retweeted".to_string(),
            ..Default::default()
        }));
        let retweeted =
            normalize_raw_post_for_export(raw, None, Some("Long retweeted".to_string()));
        assert_eq!(
            retweeted.retweeted_status.as_ref().unwrap().text,
            "Long retweeted"
        );
    }

    #[test]
    fn reads_the_image_extension_and_defaults_to_jpg() {
        assert_eq!(image_extension("https://example.com/image.jpg"), "jpg");
        assert_eq!(
            image_extension("https://example.com/image.png?size=large"),
            "png"
        );
        assert_eq!(
            image_extension("https://example.com/image.jpeg#fragment"),
            "jpeg"
        );
        assert_eq!(image_extension("https://example.com/image"), "jpg");
        assert_eq!(image_extension(""), "jpg");
    }

    #[test]
    fn labels_a_date_window_and_the_absence_of_one() {
        assert_eq!(
            format_date_range_label(Some(1704067200), Some(1706745600)),
            "2024-01-01至2024-02-01"
        );
        assert_eq!(format_date_range_label(None, None), "全部时间");
        assert_eq!(format_date_range_label(Some(1704067200), None), "全部时间");
    }

    #[test]
    fn converts_a_raw_post_into_the_stored_shape() {
        let raw = RawPost {
            mblogid: "Oabc123".to_string(),
            created_at: "Thu Apr 02 09:30:36 +0800 2026".to_string(),
            text: "<a href=\"/k/话题\">#话题#</a> 正文 <a href=\"https://weibo.com/example\">#<b>链接</b>#</a>".to_string(),
            user: Some(crate::models::RawPostUser {
                id: 1738498871,
                screen_name: "测试用户".to_string(),
            }),
            pic_infos: Some(serde_json::json!({
                "a": { "large": { "url": "//wx1.sinaimg.cn/large/a.jpg", "width": 1080, "height": 1440 } },
                "b": { "thumbnail": { "url": "https://wx1.sinaimg.cn/thumb/b.jpg" } }
            })),
            ..Default::default()
        };

        let post = to_weibo_post(&raw, "1738498871");
        assert_eq!(post.source_url, "https://weibo.com/1738498871/Oabc123");
        assert_eq!(post.author, "测试用户");
        assert_eq!(
            post.tags,
            ["话题"],
            "a hashtag that spans markup is not a tag"
        );
        assert_eq!(
            post.images.len(),
            1,
            "an image without a large size is skipped"
        );
        assert_eq!(
            post.images[0].original_url,
            "https://wx1.sinaimg.cn/large/a.jpg"
        );

        let favourited = to_weibo_post(&raw, "");
        assert_eq!(
            favourited.source_url, "https://weibo.com/1738498871/Oabc123",
            "for favorites the author's own uid builds the link"
        );
    }

    #[test]
    fn parses_a_full_datetime_for_the_profile_statistics() {
        let dt = parse_weibo_datetime("2024-03-18 09:00:00").unwrap();
        assert_eq!(
            dt.timestamp(),
            FixedOffset::east_opt(8 * 3600)
                .unwrap()
                .with_ymd_and_hms(2024, 3, 18, 9, 0, 0)
                .single()
                .unwrap()
                .timestamp()
        );
    }

    #[test]
    fn preserves_pic_ids_order_and_accepts_flexible_image_dimensions() {
        let raw = RawPost {
            mblogid: "Qpic1".to_string(),
            created_at: "2024-03-18 09:00:00".to_string(),
            text: "多图测试".to_string(),
            pic_ids: Some(vec![
                "pic_z".to_string(),
                "pic_a".to_string(),
                "pic_m".to_string(),
            ]),
            pic_infos: Some(serde_json::json!({
                "pic_a": { "large": { "url": "https://wx1.sinaimg.cn/large/a.jpg", "width": "800", "height": "600" } },
                "pic_extra": { "original": { "url": "https://wx1.sinaimg.cn/original/extra.jpg" } },
                "pic_m": { "largest": { "url": "https://wx1.sinaimg.cn/largest/m.jpg" } },
                "pic_z": { "large": { "url": "https://wx1.sinaimg.cn/large/z.jpg", "width": 1080, "height": 1920 } }
            })),
            ..Default::default()
        };

        let post = to_weibo_post(&raw, "123");
        let urls: Vec<&str> = post
            .images
            .iter()
            .map(|img| img.original_url.as_str())
            .collect();
        assert_eq!(
            urls,
            [
                "https://wx1.sinaimg.cn/large/z.jpg",
                "https://wx1.sinaimg.cn/large/a.jpg",
                "https://wx1.sinaimg.cn/largest/m.jpg",
                "https://wx1.sinaimg.cn/original/extra.jpg",
            ]
        );
        assert_eq!((post.images[0].width, post.images[0].height), (1080, 1920));
        assert_eq!((post.images[1].width, post.images[1].height), (800, 600));
        assert_eq!((post.images[2].width, post.images[2].height), (0, 0));
        assert_eq!((post.images[3].width, post.images[3].height), (0, 0));
    }
}
