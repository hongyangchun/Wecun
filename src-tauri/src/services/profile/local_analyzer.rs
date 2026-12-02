//! Statistics over the saved posts that need no AI: how much, how long, when, where, about what.
//! Every number here is shown in the UI or written into the exported profile report.

use std::collections::{BTreeMap, HashMap};

use chrono::{DateTime, Datelike, FixedOffset, Timelike};

use crate::models::WeiboPost;
use crate::utils::html::strip_html_tags;

use super::models::*;

pub struct LocalAnalyzerResult {
    pub basic_stats: BasicStats,
    pub content_analysis: ContentAnalysis,
    pub influence_metrics: InfluenceMetrics,
}

pub struct LocalAnalyzer;

impl LocalAnalyzer {
    pub fn analyze(posts: &[WeiboPost]) -> LocalAnalyzerResult {
        let total_posts = posts.len();
        let total_original = posts.iter().filter(|post| !post.is_repost).count();

        let mut text_lengths = Vec::with_capacity(total_posts);
        let mut parsed_dates = Vec::with_capacity(total_posts);
        let mut active_date_counts: HashMap<String, usize> = HashMap::new();
        let mut hourly_distribution = vec![0usize; 24];
        let mut weekly_distribution = vec![0usize; 7];
        let mut monthly_counts: BTreeMap<(i32, u32), usize> = BTreeMap::new();
        let mut region_counts: HashMap<String, usize> = HashMap::new();
        let mut posts_with_images = 0usize;
        let mut hashtag_counts: HashMap<String, usize> = HashMap::new();
        let mut mention_counts: HashMap<String, usize> = HashMap::new();

        for post in posts {
            let plain_text = strip_html_tags(&post.text);
            text_lengths.push(plain_text.chars().count());

            if !post.images.is_empty() {
                posts_with_images += 1;
            }

            for hashtag in extract_hashtags(&plain_text) {
                *hashtag_counts.entry(hashtag).or_insert(0) += 1;
            }
            for mention in extract_mentions(&plain_text) {
                *mention_counts.entry(mention).or_insert(0) += 1;
            }

            if let Some(region) = post
                .region
                .as_deref()
                .map(|value| value.trim().trim_start_matches("发布于 ").trim())
                .filter(|value| !value.is_empty())
            {
                *region_counts.entry(region.to_string()).or_insert(0) += 1;
            }

            if let Some(date_time) = parse_post_datetime(&post.created_at) {
                let date_key = date_time.format("%Y-%m-%d").to_string();
                *active_date_counts.entry(date_key).or_insert(0) += 1;
                hourly_distribution[date_time.hour() as usize] += 1;
                weekly_distribution[date_time.weekday().num_days_from_monday() as usize] += 1;
                *monthly_counts
                    .entry((date_time.year(), date_time.month()))
                    .or_insert(0) += 1;
                parsed_dates.push(date_time);
            }
        }

        let avg_text_length = if total_posts == 0 {
            0.0
        } else {
            text_lengths.iter().sum::<usize>() as f64 / total_posts as f64
        };
        let max_text_length = text_lengths.iter().copied().max().unwrap_or(0);

        let most_active_date = active_date_counts
            .iter()
            .max_by(|left, right| left.1.cmp(right.1).then_with(|| right.0.cmp(left.0)))
            .map(|(date, _)| date.clone())
            .unwrap_or_default();

        let basic_stats = BasicStats {
            total_posts,
            total_original,
            avg_text_length,
            max_text_length,
            posts_per_day: posts_per_day(total_posts, &parsed_dates),
            total_active_days: active_date_counts.len(),
            most_active_date,
            active_hours: detect_active_hours(&hourly_distribution),
            hourly_distribution,
            weekly_distribution,
            monthly_distribution: monthly_counts
                .into_iter()
                .map(|((year, month), count)| (format!("{year:04}-{month:02}"), count))
                .collect(),
        };

        let content_analysis = ContentAnalysis {
            top_hashtags: sorted_frequency(hashtag_counts, 20),
            top_mentions: sorted_frequency(mention_counts, 20),
            posts_with_images_ratio: ratio(posts_with_images, total_posts),
        };

        let influence_metrics = InfluenceMetrics {
            region_distribution: sorted_frequency(region_counts, 20),
            original_ratio: ratio(total_original, total_posts),
        };

        LocalAnalyzerResult {
            basic_stats,
            content_analysis,
            influence_metrics,
        }
    }
}

/// Posts per day over the span from the first to the last dated post. A single day of posting
/// counts as one day, not zero.
fn posts_per_day(total_posts: usize, parsed_dates: &[DateTime<FixedOffset>]) -> f64 {
    let (Some(start), Some(end)) = (parsed_dates.iter().min(), parsed_dates.iter().max()) else {
        return 0.0;
    };
    let days = (end.date_naive() - start.date_naive()).num_days().max(0) + 1;
    total_posts as f64 / days.max(1) as f64
}

fn parse_post_datetime(created_at: &str) -> Option<DateTime<FixedOffset>> {
    crate::services::downloader::parse_weibo_datetime(created_at)
}

/// The three-hour window with the most posts, found over the whole day so that a window may run
/// past midnight.
fn detect_active_hours(hourly_distribution: &[usize]) -> ActiveHours {
    const WINDOW: usize = 3;

    if hourly_distribution.iter().all(|count| *count == 0) {
        return ActiveHours {
            peak_start: 0,
            peak_end: 0,
        };
    }

    // Ties go to the earliest window, so one post at midnight reads as "around 0", not "around 22".
    let (best_start, _) = (0..24)
        .map(|start| {
            let score: usize = (0..WINDOW)
                .map(|offset| hourly_distribution[(start + offset) % 24])
                .sum();
            (start, score)
        })
        .fold((0, 0), |best, candidate| {
            if candidate.1 > best.1 {
                candidate
            } else {
                best
            }
        });

    ActiveHours {
        peak_start: best_start as u8,
        peak_end: ((best_start + WINDOW - 1) % 24) as u8,
    }
}

fn extract_hashtags(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut hashtags = Vec::new();
    let mut index = 0usize;

    while index < chars.len() {
        if chars[index] == '#' {
            let start = index + 1;
            let mut end = start;
            while end < chars.len() && chars[end] != '#' {
                end += 1;
            }
            if end < chars.len() {
                let value: String = chars[start..end]
                    .iter()
                    .collect::<String>()
                    .trim()
                    .to_string();
                if !value.is_empty() {
                    hashtags.push(value);
                }
                index = end + 1;
                continue;
            }
        }
        index += 1;
    }

    hashtags
}

fn extract_mentions(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut mentions = Vec::new();
    let mut index = 0usize;

    while index < chars.len() {
        if chars[index] == '@' {
            let start = index + 1;
            let mut end = start;
            while end < chars.len() && !is_mention_delimiter(chars[end]) {
                end += 1;
            }
            let mention = chars[start..end].iter().collect::<String>();
            let mention = mention.trim_matches(|ch: char| {
                !ch.is_ascii_alphanumeric() && !is_cjk_char(ch) && ch != '_' && ch != '-'
            });
            if !mention.is_empty() {
                mentions.push(mention.to_string());
            }
            index = end;
            continue;
        }
        index += 1;
    }

    mentions
}

fn sorted_frequency(counts: HashMap<String, usize>, limit: usize) -> Vec<(String, usize)> {
    let mut pairs: Vec<(String, usize)> = counts.into_iter().collect();
    pairs.sort_by(|left, right| right.1.cmp(&left.1).then_with(|| left.0.cmp(&right.0)));
    pairs.truncate(limit);
    pairs
}

fn ratio(numerator: usize, denominator: usize) -> f64 {
    if denominator == 0 {
        0.0
    } else {
        numerator as f64 / denominator as f64
    }
}

fn is_mention_delimiter(ch: char) -> bool {
    ch.is_whitespace()
        || matches!(
            ch,
            '@' | '#'
                | ','
                | '.'
                | '!'
                | '?'
                | ';'
                | ':'
                | '，'
                | '。'
                | '！'
                | '？'
                | '；'
                | '：'
                | '（'
                | '）'
                | '('
                | ')'
                | '['
                | ']'
                | '【'
                | '】'
                | '<'
                | '>'
                | '《'
                | '》'
                | '/'
                | '\\'
                | '"'
                | '\''
                | '“'
                | '”'
                | '‘'
                | '’'
        )
}

fn is_cjk_char(ch: char) -> bool {
    matches!(
        ch as u32,
        0x4E00..=0x9FFF | 0x3400..=0x4DBF | 0x20000..=0x2A6DF | 0x2A700..=0x2B73F
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{WeiboImage, WeiboPost};

    fn post(
        id: &str,
        created_at: &str,
        text: &str,
        repost: bool,
        region: Option<&str>,
    ) -> WeiboPost {
        WeiboPost {
            mblogid: id.to_string(),
            created_at: created_at.to_string(),
            text: text.to_string(),
            images: Vec::new(),
            is_repost: repost,
            repost_user: None,
            repost_text: None,
            region: region.map(|value| value.to_string()),
            source_url: format!("https://weibo.com/123/{id}"),
            author: "测试博主".to_string(),
            tags: Vec::new(),
        }
    }

    #[test]
    fn counts_posts_tags_and_when_they_were_published() {
        let mut with_image = post(
            "p2",
            "2024-03-18 09:00:00",
            "早安",
            false,
            Some("发布于 北京"),
        );
        with_image.images.push(WeiboImage {
            original_url: "https://example.com/a.jpg".to_string(),
            local_path: None,
            width: 1,
            height: 1,
        });
        let posts = vec![
            post(
                "p1",
                "2024-03-15 14:30:00",
                "<p>你好#春天#@朋友</p>",
                false,
                None,
            ),
            with_image,
            post("p3", "2024-03-18 21:00:00", "转发", true, None),
            // Its date cannot be parsed: it is counted, but takes part in no distribution.
            post("p4", " sometime ", "😀", false, None),
            post("p5", "2024-03-19 15:00:00", "下午", false, None),
        ];

        let result = LocalAnalyzer::analyze(&posts);
        let stats = result.basic_stats;

        assert_eq!((stats.total_posts, stats.total_original), (5, 4));
        assert_eq!(stats.avg_text_length, 3.2);
        assert_eq!(stats.max_text_length, 9);
        assert_eq!(
            (stats.total_active_days, stats.most_active_date.as_str()),
            (3, "2024-03-18")
        );
        assert_eq!(
            stats.posts_per_day, 1.0,
            "five posts over the five days from the 15th to the 19th"
        );
        // 09:00, 14:30, 15:00 and 21:00.
        assert_eq!(
            stats
                .hourly_distribution
                .iter()
                .filter(|count| **count > 0)
                .count(),
            4
        );
        assert_eq!(stats.hourly_distribution[14], 1);
        // A Friday, then two Mondays and a Tuesday.
        assert_eq!(stats.weekly_distribution, [2, 1, 0, 0, 1, 0, 0]);
        assert_eq!(stats.monthly_distribution, [("2024-03".to_string(), 4)]);
        assert_eq!(
            (stats.active_hours.peak_start, stats.active_hours.peak_end),
            (13, 15)
        );

        assert_eq!(
            result.content_analysis.top_hashtags,
            [("春天".to_string(), 1)]
        );
        assert_eq!(
            result.content_analysis.top_mentions,
            [("朋友".to_string(), 1)]
        );
        assert_eq!(result.content_analysis.posts_with_images_ratio, 0.2);
        assert_eq!(
            result.influence_metrics.region_distribution,
            [("北京".to_string(), 1)]
        );
        assert_eq!(result.influence_metrics.original_ratio, 0.8);
    }

    #[test]
    fn a_window_over_midnight_is_found() {
        // 23:00, 00:00 and 01:00 carry everything: the peak starts at 23.
        let mut hourly = vec![0usize; 24];
        hourly[23] = 3;
        hourly[0] = 2;
        hourly[1] = 1;
        hourly[12] = 4;

        let peak = detect_active_hours(&hourly);
        assert_eq!((peak.peak_start, peak.peak_end), (23, 1));
    }

    #[test]
    fn an_empty_backup_yields_zeros_instead_of_dividing_by_nothing() {
        let result = LocalAnalyzer::analyze(&[]);

        assert_eq!(result.basic_stats.total_posts, 0);
        assert_eq!(result.basic_stats.posts_per_day, 0.0);
        assert_eq!(result.basic_stats.hourly_distribution, vec![0; 24]);
        assert_eq!(
            (
                result.basic_stats.active_hours.peak_start,
                result.basic_stats.active_hours.peak_end
            ),
            (0, 0)
        );
    }
}
