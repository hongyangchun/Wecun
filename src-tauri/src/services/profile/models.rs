use serde::{Deserialize, Serialize};

/// Complete profile analysis result.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileResult {
    #[serde(default)]
    pub author_name: Option<String>,
    pub basic_stats: BasicStats,
    pub content_analysis: ContentAnalysis,
    pub influence_metrics: InfluenceMetrics,
    pub deep_profile: Option<DeepProfile>,
    /// Whether the user has set a key for the AI analysis.
    #[serde(default)]
    pub ai_configured: bool,
    /// Why the AI part is missing although a key is set.
    #[serde(default)]
    pub ai_error: Option<String>,
}

/// Basic statistics computed locally from post data.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BasicStats {
    pub total_posts: usize,
    pub total_original: usize,
    pub avg_text_length: f64,
    pub max_text_length: usize,
    pub posts_per_day: f64,
    pub total_active_days: usize,
    pub most_active_date: String,
    pub active_hours: ActiveHours,
    pub hourly_distribution: Vec<usize>,
    pub weekly_distribution: Vec<usize>,
    /// Month string → post count, sorted chronologically.
    pub monthly_distribution: Vec<(String, usize)>,
}

/// Most active time window.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveHours {
    /// Hour (0-23) where posting peaks begin.
    pub peak_start: u8,
    /// Hour where posting peaks end.
    pub peak_end: u8,
}

/// Content analysis from local text processing.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContentAnalysis {
    /// Top hashtags with counts.
    pub top_hashtags: Vec<(String, usize)>,
    /// Top @mentions with counts.
    pub top_mentions: Vec<(String, usize)>,
    /// Ratio of posts that contain images.
    pub posts_with_images_ratio: f64,
}

/// Influence metrics derived from post metadata.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InfluenceMetrics {
    /// Region distribution from post region tags.
    pub region_distribution: Vec<(String, usize)>,
    /// Ratio of original vs repost content.
    pub original_ratio: f64,
}

fn null_or_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Default + serde::Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

/// AI-generated deep profile analysis.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeepProfile {
    #[serde(default, deserialize_with = "null_or_default")]
    pub personal_info: PersonalInfo,
    #[serde(default, deserialize_with = "null_or_default")]
    pub personality: PersonalityAnalysis,
    #[serde(default, deserialize_with = "null_or_default")]
    pub interests: InterestAnalysis,
    #[serde(default, deserialize_with = "null_or_default")]
    pub values: ValueAnalysis,
    #[serde(default, deserialize_with = "null_or_default")]
    pub keywords: KeywordAnalysis,
    #[serde(default, deserialize_with = "null_or_default")]
    pub sentiment: AiSentimentAnalysis,
    /// Interesting insights discovered by AI
    #[serde(default)]
    pub interesting_insights: Option<InterestingInsights>,
}

/// Interesting and surprising insights about the user.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InterestingInsights {
    /// Contradictions between stated beliefs and behaviors
    #[serde(default, deserialize_with = "null_or_default")]
    pub contradictions: Vec<Contradiction>,
    /// Growth trajectory over time
    #[serde(default)]
    pub growth_arc: Option<GrowthArc>,
    /// Social role positioning
    #[serde(default)]
    pub social_roles: Option<SocialRoles>,
    /// Hidden patterns only AI could discover
    #[serde(default, deserialize_with = "null_or_default")]
    pub hidden_patterns: Vec<String>,
}

/// A contradiction between what someone says and what they do.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Contradiction {
    /// Description of the contradiction
    #[serde(default, deserialize_with = "null_or_default")]
    pub what: String,
    /// Evidence from posts supporting this observation
    #[serde(default, deserialize_with = "null_or_default")]
    pub evidence: Vec<String>,
}

/// Growth trajectory over time.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GrowthArc {
    /// State at an earlier time
    #[serde(default, deserialize_with = "null_or_default")]
    pub then: TimePeriodState,
    /// Current state
    #[serde(default, deserialize_with = "null_or_default")]
    pub now: TimePeriodState,
    /// Narrative summary of the change
    #[serde(default, deserialize_with = "null_or_default")]
    pub narrative: String,
}

/// State description for a time period.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimePeriodState {
    /// Time period description
    #[serde(default, deserialize_with = "null_or_default")]
    pub period: String,
    /// Keywords characterizing this period
    #[serde(default, deserialize_with = "null_or_default")]
    pub keywords: Vec<String>,
    /// A representative post from this period
    #[serde(default)]
    pub typical_post: Option<String>,
}

/// Social role positioning.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SocialRoles {
    /// Role in friend circle
    #[serde(default, deserialize_with = "null_or_default")]
    pub in_friend_circle: String,
    /// Role in comments sections
    #[serde(default, deserialize_with = "null_or_default")]
    pub in_comments: String,
    /// Role during crisis situations
    #[serde(default, deserialize_with = "null_or_default")]
    pub in_crisis: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersonalInfo {
    #[serde(default, deserialize_with = "null_or_default")]
    pub estimated_age_range: String,
    #[serde(default, deserialize_with = "null_or_default")]
    pub zodiac_sign: String,
    #[serde(default, deserialize_with = "null_or_default")]
    pub mbti_type: String,
    #[serde(default, deserialize_with = "null_or_default")]
    pub gender: String,
    #[serde(default, deserialize_with = "null_or_default")]
    pub possible_cities: Vec<String>,
    #[serde(default, deserialize_with = "null_or_default")]
    pub possible_occupation: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersonalityAnalysis {
    #[serde(default, deserialize_with = "null_or_default")]
    pub traits: Vec<String>,
    #[serde(default, deserialize_with = "null_or_default")]
    pub communication_style: String,
    #[serde(default, deserialize_with = "null_or_default")]
    pub social_orientation: String,
    #[serde(default, deserialize_with = "null_or_default")]
    pub humor_style: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InterestAnalysis {
    #[serde(default, deserialize_with = "null_or_default")]
    pub music: Vec<String>,
    #[serde(default, deserialize_with = "null_or_default")]
    pub books: Vec<String>,
    #[serde(default, deserialize_with = "null_or_default")]
    pub movies: Vec<String>,
    #[serde(default, deserialize_with = "null_or_default")]
    pub hobbies: Vec<String>,
    #[serde(default, deserialize_with = "null_or_default")]
    pub sports: Vec<String>,
    #[serde(default, deserialize_with = "null_or_default")]
    pub food: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ValueAnalysis {
    #[serde(default, deserialize_with = "null_or_default")]
    pub political_stance: String,
    #[serde(default, deserialize_with = "null_or_default")]
    pub philosophy: String,
    #[serde(default, deserialize_with = "null_or_default")]
    pub worldview: String,
    #[serde(default, deserialize_with = "null_or_default")]
    pub core_values: Vec<String>,
    #[serde(default, deserialize_with = "null_or_default")]
    pub attitude_toward_life: String,
}

/// Keywords grouped by thematic categories
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TopicClusters {
    /// Work/career related keywords
    #[serde(default, deserialize_with = "null_or_default")]
    pub work: Vec<String>,
    /// Daily life related keywords
    #[serde(default, deserialize_with = "null_or_default")]
    pub life: Vec<String>,
    /// Entertainment related keywords
    #[serde(default, deserialize_with = "null_or_default")]
    pub entertainment: Vec<String>,
    /// Opinion/viewpoint related keywords
    #[serde(default, deserialize_with = "null_or_default")]
    pub opinion: Vec<String>,
    /// Emotional expression related keywords
    #[serde(default, deserialize_with = "null_or_default")]
    pub emotion: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeywordAnalysis {
    /// Top 15-20 most meaningful keywords based on semantic significance
    #[serde(default, deserialize_with = "null_or_default")]
    pub top_keywords: Vec<String>,
    /// Keywords grouped by topic/theme
    #[serde(default, deserialize_with = "null_or_default")]
    pub topic_clusters: TopicClusters,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiSentimentAnalysis {
    #[serde(default, deserialize_with = "null_or_default")]
    pub overall_sentiment: String,
    #[serde(default, deserialize_with = "null_or_default")]
    pub emotional_stability: String,
    #[serde(default, deserialize_with = "null_or_default")]
    pub emotional_triggers: Vec<String>,
    #[serde(default, deserialize_with = "null_or_default")]
    pub happiness_index: f64,
}
