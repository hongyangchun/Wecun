//! The profile report as one Markdown file next to the backup.

use std::path::{Path, PathBuf};

use tokio::fs;

use crate::error::AppError;
use crate::services::cache;
use crate::services::file_naming::sanitize_filename;
use crate::services::profile::models::{
    GrowthArc, InterestingInsights, KeywordAnalysis, ProfileResult, SocialRoles, TimePeriodState,
};

use super::yaml_escape;
use crate::models::ExportContext;

/// Writes `{author}_画像分析.md` into the backup's directory and returns its path. The author is
/// read from the backup, since the analysis result may not carry one.
pub async fn export(output_dir: &str, profile: &ProfileResult) -> Result<PathBuf, AppError> {
    let bundle = cache::load_cache_bundle(output_dir).await?;
    let first_post = bundle
        .posts
        .first()
        .ok_or_else(|| AppError::ApiError("没有可导出的微博数据".to_string()))?;

    let screen_name = match first_post.author.trim() {
        "" => ExportContext::DEFAULT_AUTHOR,
        author => author,
    };
    let uid = extract_uid_from_source_url(&first_post.source_url);

    let target_dir = Path::new(output_dir);
    fs::create_dir_all(target_dir).await.map_err(AppError::Io)?;

    let profile_path = target_dir.join(format!("{}_画像分析.md", sanitize_filename(screen_name)));
    fs::write(
        &profile_path,
        build_profile_analysis_markdown(screen_name, &uid, profile),
    )
    .await
    .map_err(AppError::Io)?;

    Ok(profile_path)
}

fn build_profile_analysis_markdown(
    screen_name: &str,
    uid: &str,
    profile: &ProfileResult,
) -> String {
    let deep = profile.deep_profile.as_ref();
    let top_hashtags =
        format_ranked_pairs(&profile.content_analysis.top_hashtags, 10, "暂无话题标签");
    let top_mentions =
        format_ranked_pairs(&profile.content_analysis.top_mentions, 10, "暂无互动对象");
    let regions = format_ranked_pairs(
        &profile.influence_metrics.region_distribution,
        10,
        "暂无地域线索",
    );

    let mut content = String::new();
    content.push_str("---\n");
    content.push_str(&format!("name: \"{}\"\n", yaml_escape(screen_name)));
    content.push_str(&format!("uid: \"{}\"\n", yaml_escape(uid)));
    content.push_str("---\n\n");
    content.push_str(&format!("# {} 的画像分析报告\n\n", screen_name));

    content.push_str("## 基础信息\n\n");
    content.push_str(&format!(
        "- 微博总数：{}\n",
        profile.basic_stats.total_posts
    ));
    content.push_str(&format!(
        "- 原创占比：{:.1}%\n",
        profile.influence_metrics.original_ratio * 100.0
    ));
    content.push_str(&format!(
        "- 活跃天数：{}\n",
        profile.basic_stats.total_active_days
    ));
    content.push_str(&format!(
        "- 最活跃日期：{}\n",
        fallback_text(&profile.basic_stats.most_active_date, "未知")
    ));
    content.push_str(&format!(
        "- 活跃时段：{:02}:00 - {:02}:59\n",
        profile.basic_stats.active_hours.peak_start, profile.basic_stats.active_hours.peak_end
    ));
    content.push_str(&format!("- 主要地域：{}\n\n", regions));

    content.push_str("## 写作风格\n\n");
    content.push_str(&format!(
        "- 沟通方式：{}\n",
        deep.map(|value| value.personality.communication_style.as_str())
            .filter(|value| !value.trim().is_empty())
            .unwrap_or("以微博原文为准")
    ));
    content.push_str(&format!(
        "- 幽默风格：{}\n\n",
        deep.map(|value| value.personality.humor_style.as_str())
            .filter(|value| !value.trim().is_empty())
            .unwrap_or("暂无明确结论")
    ));

    content.push_str("## 内容特征\n\n");
    content.push_str(&format!("- 热门话题：{}\n", top_hashtags));
    content.push_str(&format!("- 常互动对象：{}\n", top_mentions));
    content.push_str(&format!(
        "- 配图微博占比：{:.1}%\n\n",
        profile.content_analysis.posts_with_images_ratio * 100.0
    ));

    if let Some(deep) = deep {
        append_keywords_section(&mut content, &deep.keywords);
    }

    content.push_str("## 个人画像\n\n");
    content.push_str(&format!(
        "- 年龄区间：{}\n",
        deep.map(|value| value.personal_info.estimated_age_range.as_str())
            .filter(|value| !value.trim().is_empty())
            .unwrap_or("未知")
    ));
    content.push_str(&format!(
        "- 性别倾向：{}\n",
        deep.map(|value| value.personal_info.gender.as_str())
            .filter(|value| !value.trim().is_empty())
            .unwrap_or("未知")
    ));
    content.push_str(&format!(
        "- 星座：{}\n",
        deep.map(|value| value.personal_info.zodiac_sign.as_str())
            .filter(|value| !value.trim().is_empty())
            .unwrap_or("未知")
    ));
    content.push_str(&format!(
        "- MBTI：{}\n",
        deep.map(|value| value.personal_info.mbti_type.as_str())
            .filter(|value| !value.trim().is_empty())
            .unwrap_or("未知")
    ));
    content.push_str(&format!(
        "- 可能城市：{}\n",
        deep.map(|value| format_string_list(&value.personal_info.possible_cities, "未知"))
            .unwrap_or_else(|| "未知".to_string())
    ));
    content.push_str(&format!(
        "- 可能职业：{}\n",
        deep.map(|value| value.personal_info.possible_occupation.as_str())
            .filter(|value| !value.trim().is_empty())
            .unwrap_or("未知")
    ));
    content.push_str(&format!(
        "- 核心人格特质：{}\n\n",
        deep.map(|value| format_string_list(&value.personality.traits, "待 AI 分析补充"))
            .unwrap_or_else(|| "待 AI 分析补充".to_string())
    ));

    content.push_str("## 兴趣偏好\n\n");
    if let Some(deep) = deep {
        content.push_str(&format!(
            "- 音乐：{}\n",
            format_string_list(&deep.interests.music, "暂无明显偏好")
        ));
        content.push_str(&format!(
            "- 书籍：{}\n",
            format_string_list(&deep.interests.books, "暂无明显偏好")
        ));
        content.push_str(&format!(
            "- 电影：{}\n",
            format_string_list(&deep.interests.movies, "暂无明显偏好")
        ));
        content.push_str(&format!(
            "- 爱好：{}\n",
            format_string_list(&deep.interests.hobbies, "暂无明显偏好")
        ));
        content.push_str(&format!(
            "- 运动：{}\n",
            format_string_list(&deep.interests.sports, "暂无明显偏好")
        ));
        content.push_str(&format!(
            "- 食物：{}\n",
            format_string_list(&deep.interests.food, "暂无明显偏好")
        ));
    } else {
        content.push_str("- 待 AI 分析补充兴趣偏好信息。\n");
    }
    content.push('\n');

    content.push_str("## 价值观倾向\n\n");
    content.push_str(&format!(
        "- 核心价值：{}\n",
        deep.map(|value| format_string_list(&value.values.core_values, "待 AI 分析补充"))
            .unwrap_or_else(|| "待 AI 分析补充".to_string())
    ));
    content.push_str(&format!(
        "- 世界观：{}\n",
        deep.map(|value| value.values.worldview.as_str())
            .filter(|value| !value.trim().is_empty())
            .unwrap_or("待 AI 分析补充")
    ));
    content.push_str(&format!(
        "- 政治倾向：{}\n",
        deep.map(|value| value.values.political_stance.as_str())
            .filter(|value| !value.trim().is_empty())
            .unwrap_or("未知")
    ));
    content.push_str(&format!(
        "- 人生哲学：{}\n",
        deep.map(|value| value.values.philosophy.as_str())
            .filter(|value| !value.trim().is_empty())
            .unwrap_or("待 AI 分析补充")
    ));
    content.push_str(&format!(
        "- 生活态度：{}\n\n",
        deep.map(|value| value.values.attitude_toward_life.as_str())
            .filter(|value| !value.trim().is_empty())
            .unwrap_or("待 AI 分析补充")
    ));

    if let Some(insights) = deep.and_then(|value| value.interesting_insights.as_ref()) {
        append_insights_section(&mut content, insights);
    }

    content.push_str("## 情绪特征\n\n");
    content.push_str(&format!(
        "- 整体情绪：{}\n",
        deep.map(|value| value.sentiment.overall_sentiment.as_str())
            .filter(|value| !value.trim().is_empty())
            .unwrap_or("待 AI 分析补充")
    ));
    content.push_str(&format!(
        "- 情绪稳定性：{}\n",
        deep.map(|value| value.sentiment.emotional_stability.as_str())
            .filter(|value| !value.trim().is_empty())
            .unwrap_or("待 AI 分析补充")
    ));
    content.push_str(&format!(
        "- 情绪触发因素：{}\n",
        deep.map(|value| format_string_list(&value.sentiment.emotional_triggers, "暂无明显线索"))
            .unwrap_or_else(|| "暂无明显线索".to_string())
    ));
    content.push_str(&format!(
        "- 幸福指数：{}\n",
        deep.map(|value| format!("{:.1}/100", value.sentiment.happiness_index))
            .unwrap_or_else(|| "待 AI 分析补充".to_string())
    ));
    content.push('\n');

    content.push_str("---\n\n");
    content.push_str("*本报告由微存 Wecun 生成，基于微博内容的AI推测分析，仅供参考。*\n");

    content
}

fn append_keywords_section(content: &mut String, keywords: &KeywordAnalysis) {
    let clusters = [
        ("工作", &keywords.topic_clusters.work),
        ("生活", &keywords.topic_clusters.life),
        ("娱乐", &keywords.topic_clusters.entertainment),
        ("观点", &keywords.topic_clusters.opinion),
        ("情感", &keywords.topic_clusters.emotion),
    ];
    let has_keywords = !keywords.top_keywords.is_empty();
    let has_clusters = clusters.iter().any(|(_, items)| !items.is_empty());
    if !has_keywords && !has_clusters {
        return;
    }

    content.push_str("## 语义关键词\n\n");
    if has_keywords {
        content.push_str(&format!(
            "- 核心关键词：{}\n",
            keywords.top_keywords.join("、")
        ));
    }
    for (label, items) in clusters {
        if !items.is_empty() {
            content.push_str(&format!("- {label}：{}\n", items.join("、")));
        }
    }
    content.push('\n');
}

fn append_insights_section(content: &mut String, insights: &InterestingInsights) {
    let has_contradictions = !insights.contradictions.is_empty();
    let has_growth = insights
        .growth_arc
        .as_ref()
        .is_some_and(growth_arc_has_content);
    let has_roles = insights
        .social_roles
        .as_ref()
        .is_some_and(social_roles_has_content);
    let has_patterns = insights
        .hidden_patterns
        .iter()
        .any(|pattern| !pattern.trim().is_empty());

    if !has_contradictions && !has_growth && !has_roles && !has_patterns {
        return;
    }

    content.push_str("## 有趣发现\n\n");

    if has_contradictions {
        content.push_str("### 矛盾点\n\n");
        for item in &insights.contradictions {
            if item.what.trim().is_empty() {
                continue;
            }
            content.push_str(&format!("- {}\n", item.what.trim()));
            for evidence in &item.evidence {
                let trimmed = evidence.trim();
                if !trimmed.is_empty() {
                    content.push_str(&format!("  - 引用：{trimmed}\n"));
                }
            }
        }
        content.push('\n');
    }

    if let Some(arc) = insights
        .growth_arc
        .as_ref()
        .filter(|arc| growth_arc_has_content(arc))
    {
        content.push_str("### 成长轨迹\n\n");
        if !arc.narrative.trim().is_empty() {
            content.push_str(&format!("- 变化概述：{}\n", arc.narrative.trim()));
        }
        append_period_state(content, "早期", &arc.then);
        append_period_state(content, "现在", &arc.now);
        content.push('\n');
    }

    if let Some(roles) = insights
        .social_roles
        .as_ref()
        .filter(|roles| social_roles_has_content(roles))
    {
        content.push_str("### 社交角色\n\n");
        for (label, value) in [
            ("朋友圈", roles.in_friend_circle.as_str()),
            ("评论区", roles.in_comments.as_str()),
            ("出事时", roles.in_crisis.as_str()),
        ] {
            let trimmed = value.trim();
            if !trimmed.is_empty() {
                content.push_str(&format!("- {label}：{trimmed}\n"));
            }
        }
        content.push('\n');
    }

    if has_patterns {
        content.push_str("### 隐藏模式\n\n");
        for pattern in &insights.hidden_patterns {
            let trimmed = pattern.trim();
            if !trimmed.is_empty() {
                content.push_str(&format!("- {trimmed}\n"));
            }
        }
        content.push('\n');
    }
}

fn append_period_state(content: &mut String, default_label: &str, state: &TimePeriodState) {
    if !period_has_content(state) {
        return;
    }
    let period = fallback_text(state.period.trim(), default_label);
    if state.keywords.is_empty() {
        content.push_str(&format!("- {period}\n"));
    } else {
        content.push_str(&format!("- {period}：{}\n", state.keywords.join("、")));
    }
    if let Some(typical) = state
        .typical_post
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        content.push_str(&format!("  - 代表微博：{typical}\n"));
    }
}

fn period_has_content(state: &TimePeriodState) -> bool {
    !state.period.trim().is_empty()
        || !state.keywords.is_empty()
        || state
            .typical_post
            .as_deref()
            .is_some_and(|text| !text.trim().is_empty())
}

fn growth_arc_has_content(arc: &GrowthArc) -> bool {
    !arc.narrative.trim().is_empty()
        || period_has_content(&arc.then)
        || period_has_content(&arc.now)
}

fn social_roles_has_content(roles: &SocialRoles) -> bool {
    !roles.in_friend_circle.trim().is_empty()
        || !roles.in_comments.trim().is_empty()
        || !roles.in_crisis.trim().is_empty()
}

fn format_ranked_pairs(items: &[(String, usize)], limit: usize, fallback: &str) -> String {
    if items.is_empty() {
        return fallback.to_string();
    }

    items
        .iter()
        .take(limit)
        .map(|(value, count)| format!("{}({})", value, count))
        .collect::<Vec<_>>()
        .join("、")
}

fn format_string_list(items: &[String], fallback: &str) -> String {
    if items.is_empty() {
        fallback.to_string()
    } else {
        items.join("、")
    }
}

fn fallback_text<'a>(value: &'a str, fallback: &'a str) -> &'a str {
    if value.trim().is_empty() {
        fallback
    } else {
        value
    }
}

fn extract_uid_from_source_url(source_url: &str) -> String {
    source_url
        .split('/')
        .filter(|segment| !segment.trim().is_empty())
        .find(|segment| segment.chars().all(|ch| ch.is_ascii_digit()))
        .map(|segment| segment.to_string())
        .unwrap_or_else(|| "unknown".to_string())
}

#[cfg(test)]
mod tests {
    use super::build_profile_analysis_markdown;
    use crate::services::profile::models::*;

    fn sample_local_profile() -> ProfileResult {
        ProfileResult {
            author_name: Some("测试博主".to_string()),
            basic_stats: BasicStats {
                total_posts: 10,
                total_original: 8,
                avg_text_length: 42.0,
                max_text_length: 120,
                posts_per_day: 1.5,
                total_active_days: 6,
                most_active_date: "2024-03-18".to_string(),
                active_hours: ActiveHours {
                    peak_start: 20,
                    peak_end: 22,
                },
                hourly_distribution: vec![0; 24],
                weekly_distribution: vec![0; 7],
                monthly_distribution: vec![("2024-03".to_string(), 10)],
            },
            content_analysis: ContentAnalysis {
                top_hashtags: vec![("春天".to_string(), 4)],
                top_mentions: vec![("朋友".to_string(), 2)],
                posts_with_images_ratio: 0.5,
            },
            influence_metrics: InfluenceMetrics {
                region_distribution: vec![("北京".to_string(), 6)],
                original_ratio: 0.8,
            },
            deep_profile: None,
            ai_configured: false,
            ai_error: None,
        }
    }

    #[test]
    fn exports_keywords_and_interesting_insights_when_deep_profile_is_present() {
        let mut profile = sample_local_profile();
        profile.deep_profile = Some(DeepProfile {
            personal_info: PersonalInfo {
                mbti_type: "INTJ".to_string(),
                ..Default::default()
            },
            keywords: KeywordAnalysis {
                top_keywords: vec!["架构".to_string(), "咖啡".to_string()],
                topic_clusters: TopicClusters {
                    work: vec!["Rust".to_string(), "重构".to_string()],
                    life: vec!["手冲".to_string()],
                    ..Default::default()
                },
            },
            interesting_insights: Some(InterestingInsights {
                contradictions: vec![Contradiction {
                    what: "自称早睡却常在凌晨发微博".to_string(),
                    evidence: vec!["昨晚两点还在写代码".to_string()],
                }],
                growth_arc: Some(GrowthArc {
                    then: TimePeriodState {
                        period: "三年前".to_string(),
                        keywords: vec!["吐槽".to_string()],
                        typical_post: Some("加班到十点".to_string()),
                    },
                    now: TimePeriodState {
                        period: "最近".to_string(),
                        keywords: vec!["平静".to_string()],
                        typical_post: None,
                    },
                    narrative: "从焦虑追赶变得更笃定".to_string(),
                }),
                social_roles: Some(SocialRoles {
                    in_friend_circle: "冷笑话贡献者".to_string(),
                    in_comments: "认真回复者".to_string(),
                    in_crisis: "冷静协调者".to_string(),
                }),
                hidden_patterns: vec!["周二晚上常发长思考".to_string()],
            }),
            ..Default::default()
        });

        let md = build_profile_analysis_markdown("测试博主", "123456", &profile);
        assert!(md.starts_with("---\nname: \"测试博主\"\nuid: \"123456\"\n---\n"));
        assert!(md.contains("## 语义关键词"));
        assert!(md.contains("- 核心关键词：架构、咖啡"));
        assert!(md.contains("- 工作：Rust、重构"));
        assert!(md.contains("- 生活：手冲"));
        assert!(!md.contains("- 娱乐："));
        assert!(md.contains("## 有趣发现"));
        assert!(md.contains("### 矛盾点"));
        assert!(md.contains("自称早睡却常在凌晨发微博"));
        assert!(md.contains("引用：昨晚两点还在写代码"));
        assert!(md.contains("### 成长轨迹"));
        assert!(md.contains("从焦虑追赶变得更笃定"));
        assert!(md.contains("代表微博：加班到十点"));
        assert!(md.contains("### 社交角色"));
        assert!(md.contains("冷笑话贡献者"));
        assert!(md.contains("### 隐藏模式"));
        assert!(md.contains("周二晚上常发长思考"));
    }

    #[test]
    fn omits_ai_only_sections_when_only_local_stats_exist() {
        let profile = sample_local_profile();
        let md = build_profile_analysis_markdown("测试博主", "123456", &profile);

        assert!(md.contains("## 基础信息"));
        assert!(md.contains("春天(4)"));
        assert!(md.contains("北京(6)"));
        assert!(!md.contains("## 语义关键词"));
        assert!(!md.contains("## 有趣发现"));
    }

    #[tokio::test]
    async fn export_writes_profile_markdown_named_after_author() {
        let dir = std::env::temp_dir().join(format!(
            "wecun-profile-export-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let post = crate::models::WeiboPost {
            mblogid: "abc".to_string(),
            created_at: "2024-03-19 09:53:32".to_string(),
            text: "测试内容".to_string(),
            images: vec![],
            is_repost: false,
            repost_user: None,
            repost_text: None,
            region: None,
            source_url: "https://weibo.com/123456/abc".to_string(),
            author: "测试博主".to_string(),
            tags: vec![],
        };
        let meta = crate::models::BackupMeta {
            uid: "123456".to_string(),
            source_type: crate::models::SourceType::Profile,
            post_count: 1,
            author: "测试博主".to_string(),
            filter: crate::models::PostFilter::All,
            min_text_length: 0,
            ignore_deleted: false,
            start_timestamp: None,
            end_timestamp: None,
        };
        crate::services::cache::save_finished_backup(
            &[post],
            dir.to_str().unwrap(),
            crate::models::ExportContext::default(),
            &meta,
            vec![],
        )
        .await
        .unwrap();

        let written = super::export(dir.to_str().unwrap(), &sample_local_profile())
            .await
            .unwrap();
        assert_eq!(written, dir.join("测试博主_画像分析.md"));
        let content = std::fs::read_to_string(&written).unwrap();
        assert!(content.starts_with("---\nname: \"测试博主\"\nuid: \"123456\"\n---\n"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
