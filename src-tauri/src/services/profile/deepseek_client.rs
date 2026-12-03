//! The optional AI reading of a blogger's posts, through DeepSeek's chat API with a key the
//! user brings. Nothing is sent unless the user saved a key in the app.

use std::time::Duration;

use reqwest::{Client, StatusCode};
use serde::{Deserialize, Serialize};

use crate::models::WeiboPost;
use crate::services::post::parse_weibo_datetime;
use crate::utils::html::strip_html_tags;

use super::models::*;

const API_URL: &str = "https://api.deepseek.com/chat/completions";
const MODEL: &str = "deepseek-chat";
const MAX_SAMPLE_POSTS: usize = 200;
const MAX_CONTENT_CHARS: usize = 40_000;
const MAX_RETRIES: u32 = 2;
const SYSTEM_PROMPT: &str = r#"你是一名擅长做社交媒体人物画像的分析师，擅长发现有趣、细腻、让人会心一笑的洞察。你会根据微博样本输出一个严格合法的 JSON 对象，字段必须完整且与下面结构完全一致，字段名必须使用 camelCase，不要输出 Markdown、解释或代码块。

返回 JSON 结构：
{
  "personalInfo": {
    "estimatedAgeRange": "",
    "zodiacSign": "",
    "mbtiType": "",
    "gender": "",
    "possibleCities": [],
    "possibleOccupation": ""
  },
  "personality": {
    "traits": [],
    "communicationStyle": "",
    "socialOrientation": "",
    "humorStyle": ""
  },
  "interests": {
    "music": [],
    "books": [],
    "movies": [],
    "hobbies": [],
    "sports": [],
    "food": []
  },
  "values": {
    "politicalStance": "",
    "philosophy": "",
    "worldview": "",
    "coreValues": [],
    "attitudeTowardLife": ""
  },
  "keywords": {
    "topKeywords": [],
    "topicClusters": {
      "work": [],
      "life": [],
      "entertainment": [],
      "opinion": [],
      "emotion": []
    }
  },
  "sentiment": {
    "overallSentiment": "",
    "emotionalStability": "",
    "emotionalTriggers": [],
    "happinessIndex": 0.0
  },
  "interestingInsights": {
    "contradictions": [
      {
        "what": "矛盾点的简短描述，比如'自称社恐但频繁组局'",
        "evidence": ["支持这一观察的具体微博内容引用1", "引用2"]
      }
    ],
    "growthArc": {
      "then": {
        "period": "时间描述，如'三年前'或'早期'",
        "keywords": ["关键词1", "关键词2", "关键词3"],
        "typicalPost": "该时期的一条代表性微博原文"
      },
      "now": {
        "period": "时间描述，如'最近'或'现在'",
        "keywords": ["关键词1", "关键词2", "关键词3"],
        "typicalPost": "该时期的一条代表性微博原文"
      },
      "narrative": "用一句话概括这个人的成长变化，要有故事感，比如'从锐利的观察者变成温柔的记录者'"
    },
    "socialRoles": {
      "inFriendCircle": "在朋友圈里的角色，比如'被大家当成百科全书'或'组局担当'",
      "inComments": "在别人评论区的风格，比如'神回复担当'或'总是暖心的鼓励者'",
      "inCrisis": "出事时的反应模式，比如'最先站出来组织的人'或'默默提供帮助的人'"
    },
    "hiddenPatterns": [
      "只有仔细观察才能发现的模式1，比如'只在周二晚上发深度思考'",
      "模式2，比如'提到某个特定话题时语气会明显变化'",
      "模式3，比如'字数超过80字时一定是情绪到了'"
    ]
  }
}

分析要求：
1. 所有字段必须存在，不确定时使用"未知"、空数组或保守描述。
2. happinessIndex 返回 0 到 100 的浮点数。
3. 推断必须基于样本内容，避免夸张结论。
4. contradictions 要找真实的矛盾，不要编造，如果找不到明显的矛盾就返回空数组。
5. growthArc 要能看出时间上的变化，如果样本时间跨度太短或变化不明显，narrative 可以写"时间跨度不足以判断成长轨迹"。
6. socialRoles 要基于实际的社交行为模式，比如转发/评论/@他人的频率和内容。
7. hiddenPatterns 要找那些只有 AI 通过大量数据才能发现的模式，比如特定时间、特定话题、特定表达方式的相关性。
8. 关键词提取要求：
   - topKeywords 返回 15-20 个最有意义的关键词，基于语义重要性而非简单词频
   - 过滤掉所有停用词、语气词、助词、代词、连词等
   - 优先选择名词、有实际意义的词汇
   - topicClusters 按主题分组，每组 3-5 个关键词
   - 工作类：职业、技能、项目相关
   - 生活类：日常、家庭、健康相关
   - 娱乐类：游戏、影视、音乐相关
   - 观点类：价值观、看法、态度相关
   - 情感类：情绪表达、心理状态相关
9. 只返回 JSON 对象本身。"#;

pub struct DeepSeekClient {
    client: Client,
    api_key: String,
    api_url: String,
    retry_base_delay: Duration,
}

impl DeepSeekClient {
    /// `api_key` is the user's DeepSeek key. Without one there is no AI analysis.
    pub fn new(api_key: String) -> Self {
        Self::build(api_key, API_URL.to_string(), Duration::from_secs(2))
    }

    #[cfg(test)]
    pub(crate) fn with_endpoint(
        api_key: String,
        api_url: String,
        retry_base_delay: Duration,
    ) -> Self {
        Self::build(api_key, api_url, retry_base_delay)
    }

    fn build(api_key: String, api_url: String, retry_base_delay: Duration) -> Self {
        let client = Client::builder()
            .timeout(Duration::from_secs(90))
            .build()
            .unwrap_or_else(|_| Client::new());

        Self {
            client,
            api_key,
            api_url,
            retry_base_delay,
        }
    }

    pub async fn analyze(&self, posts: &[WeiboPost]) -> Result<DeepProfile, String> {
        let sampled = self.sample_posts(posts, MAX_SAMPLE_POSTS);
        let content = self.build_content(&sampled);
        let response = self.call_api(&content).await?;
        let normalized = normalize_json_response(&response);

        serde_json::from_str::<DeepProfile>(&normalized)
            .map_err(|error| format!("解析AI分析结果失败: {error}"))
    }

    fn sample_posts<'a>(&self, posts: &'a [WeiboPost], max: usize) -> Vec<&'a WeiboPost> {
        if posts.len() <= max {
            posts.iter().collect()
        } else {
            let step = posts.len() as f64 / max as f64;
            (0..max)
                .map(|index| {
                    let sample_index =
                        ((index as f64 * step).floor() as usize).min(posts.len() - 1);
                    &posts[sample_index]
                })
                .collect()
        }
    }

    fn build_content(&self, posts: &[&WeiboPost]) -> String {
        let mut content = String::from("微博内容样本：\n---\n");
        let mut char_count = content.chars().count();

        for (index, post) in posts.iter().enumerate() {
            let plain_text = strip_html_tags(&post.text).replace('\n', " ");
            let date_label = format_post_date(&post.created_at);
            let entry = format!("[{}] {}: {}\n", index + 1, date_label, plain_text);
            let entry_chars = entry.chars().count();

            if char_count + entry_chars > MAX_CONTENT_CHARS {
                break;
            }

            content.push_str(&entry);
            char_count += entry_chars;
        }

        content.push_str("---\n请基于这些样本完成博主画像分析。\n");
        content
    }

    async fn call_api(&self, content: &str) -> Result<String, String> {
        let request = ChatCompletionRequest {
            model: MODEL.to_string(),
            messages: vec![
                ChatMessage {
                    role: "system".to_string(),
                    content: SYSTEM_PROMPT.to_string(),
                },
                ChatMessage {
                    role: "user".to_string(),
                    content: content.to_string(),
                },
            ],
            temperature: 0.3,
            response_format: JsonMode {
                kind: "json_object".to_string(),
            },
        };

        let mut attempt = 0u32;
        loop {
            match self
                .client
                .post(&self.api_url)
                .bearer_auth(&self.api_key)
                .json(&request)
                .send()
                .await
            {
                Ok(response) => {
                    let status = response.status();
                    let body = response
                        .text()
                        .await
                        .map_err(|error| format!("读取 AI 响应失败: {error}"))?;

                    if status.is_success() {
                        let parsed: ChatCompletionResponse = serde_json::from_str(&body)
                            .map_err(|error| format!("解析 AI 响应失败: {error}"))?;

                        return parsed
                            .choices
                            .into_iter()
                            .next()
                            .map(|choice| choice.message.content)
                            .filter(|content| !content.trim().is_empty())
                            .ok_or_else(|| "AI 响应中没有可用内容".to_string());
                    }

                    if should_retry_status(status) && attempt < MAX_RETRIES {
                        attempt += 1;
                        tokio::time::sleep(retry_delay(self.retry_base_delay, attempt)).await;
                        continue;
                    }
                    return Err(format!("AI 接口返回错误 ({status}): {body}"));
                }
                Err(error) => {
                    if attempt < MAX_RETRIES {
                        attempt += 1;
                        tokio::time::sleep(retry_delay(self.retry_base_delay, attempt)).await;
                        continue;
                    }
                    return Err(format!("调用 AI 接口失败: {error}"));
                }
            }
        }
    }
}

fn should_retry_status(status: StatusCode) -> bool {
    status == StatusCode::TOO_MANY_REQUESTS || status.is_server_error()
}

fn retry_delay(base: Duration, attempt: u32) -> Duration {
    base.saturating_mul(2u32.saturating_pow(attempt.saturating_sub(1)))
}

fn format_post_date(created_at: &str) -> String {
    parse_weibo_datetime(created_at)
        .map(|date_time| date_time.format("%Y-%m-%d").to_string())
        .unwrap_or_else(|| created_at.to_string())
}

fn normalize_json_response(content: &str) -> String {
    let trimmed = content.trim().trim_matches('`').trim();
    let without_json_prefix = trimmed
        .strip_prefix("json")
        .map(str::trim)
        .unwrap_or(trimmed);

    match (
        without_json_prefix.find('{'),
        without_json_prefix.rfind('}'),
    ) {
        (Some(start), Some(end)) if start <= end => without_json_prefix[start..=end].to_string(),
        _ => without_json_prefix.to_string(),
    }
}

#[derive(Debug, Serialize)]
struct ChatCompletionRequest {
    model: String,
    messages: Vec<ChatMessage>,
    temperature: f32,
    /// Asks for a JSON object straight away, instead of JSON inside a Markdown code block.
    response_format: JsonMode,
}

#[derive(Debug, Serialize)]
struct JsonMode {
    #[serde(rename = "type")]
    kind: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct ChatMessage {
    role: String,
    content: String,
}

#[derive(Debug, Deserialize)]
struct ChatCompletionResponse {
    choices: Vec<ChatChoice>,
}

#[derive(Debug, Deserialize)]
struct ChatChoice {
    message: ChatMessage,
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use std::time::Duration;

    use super::*;

    fn sample_post(id: &str, created_at: &str, text: &str) -> WeiboPost {
        WeiboPost {
            mblogid: id.to_string(),
            created_at: created_at.to_string(),
            text: text.to_string(),
            images: Vec::new(),
            is_repost: false,
            repost_user: None,
            repost_text: None,
            region: None,
            source_url: format!("https://weibo.com/1/{id}"),
            author: "博主".to_string(),
            tags: Vec::new(),
        }
    }

    fn read_http_request(stream: &std::net::TcpStream) {
        let mut reader = BufReader::new(stream);
        let mut content_length = 0usize;
        loop {
            let mut line = String::new();
            if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" || line == "\n" {
                break;
            }
            if let Some(len_str) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                content_length = len_str.trim().parse().unwrap_or(0);
            }
        }
        if content_length > 0 {
            let mut body = vec![0u8; content_length];
            let _ = reader.read_exact(&mut body);
        }
    }

    fn spawn_mock_server(
        responses: Vec<(&'static str, String)>,
    ) -> (String, Arc<AtomicUsize>, std::thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let hits = Arc::new(AtomicUsize::new(0));
        let hits_clone = Arc::clone(&hits);

        let handle = std::thread::spawn(move || {
            for (status_line, body) in responses {
                let Ok((mut stream, _)) = listener.accept() else {
                    break;
                };
                hits_clone.fetch_add(1, Ordering::SeqCst);
                read_http_request(&stream);
                let reply = format!(
                    "HTTP/1.1 {status_line}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(reply.as_bytes());
                let _ = stream.flush();
            }
        });

        (format!("http://{addr}/chat/completions"), hits, handle)
    }

    #[test]
    fn tolerates_missing_and_null_fields_in_deep_profile_json() {
        let partial = r#"{
            "personalInfo": { "mbtiType": "INFJ", "possibleCities": null },
            "personality": null,
            "keywords": { "topKeywords": ["设计", "写作"], "topicClusters": null },
            "sentiment": { "happinessIndex": null },
            "interestingInsights": {
                "contradictions": null,
                "growthArc": {
                    "then": { "period": "早期", "keywords": null, "typicalPost": null },
                    "now": null,
                    "narrative": null
                },
                "hiddenPatterns": null
            }
        }"#;

        let parsed: DeepProfile = serde_json::from_str(partial).expect("partial JSON should parse");
        assert_eq!(parsed.personal_info.mbti_type, "INFJ");
        assert!(parsed.personal_info.possible_cities.is_empty());
        assert_eq!(parsed.keywords.top_keywords, ["设计", "写作"]);
        assert_eq!(parsed.sentiment.happiness_index, 0.0);
        let insights = parsed.interesting_insights.unwrap();
        assert!(insights.contradictions.is_empty());
        assert_eq!(insights.growth_arc.unwrap().then.period, "早期");
    }

    #[test]
    fn normalizes_json_responses_with_fences_or_surrounding_text() {
        assert_eq!(normalize_json_response(r#"{"a":1}"#), r#"{"a":1}"#);
        assert_eq!(
            normalize_json_response("```json\n{\"a\": 1}\n```"),
            "{\"a\": 1}"
        );
        assert_eq!(
            normalize_json_response("分析如下：{\"a\": {\"b\": 2}} 以上。"),
            "{\"a\": {\"b\": 2}}"
        );
    }

    #[test]
    fn samples_uniformly_truncates_at_char_limit_and_formats_weibo_dates() {
        let client = DeepSeekClient::new("sk-test".to_string());
        let many: Vec<WeiboPost> = (0..250)
            .map(|i| sample_post(&format!("p{i}"), "2024-03-19 09:53:32", "短内容"))
            .collect();
        let sampled = client.sample_posts(&many, MAX_SAMPLE_POSTS);
        assert_eq!(sampled.len(), MAX_SAMPLE_POSTS);
        assert_eq!(sampled[0].mblogid, "p0");
        assert_eq!(sampled[199].mblogid, "p248");

        let p1 = sample_post("1", "Tue Mar 19 09:53:32 +0800 2024", "标准格式");
        let p2 = sample_post("2", "2024-03-20 12:00:00", "ISO格式");
        let p3 = sample_post("3", "unparseable", "兜底格式");
        let built = client.build_content(&[&p1, &p2, &p3]);
        assert!(built.contains("[1] 2024-03-19: 标准格式"), "{built}");
        assert!(built.contains("[2] 2024-03-20: ISO格式"));
        assert!(built.contains("[3] unparseable: 兜底格式"));

        let long_text = "测".repeat(25_000);
        let big1 = sample_post("b1", "2024-03-20", &long_text);
        let big2 = sample_post("b2", "2024-03-21", &long_text);
        let truncated = client.build_content(&[&big1, &big2]);
        assert!(truncated.contains("[1]"));
        assert!(!truncated.contains("[2]"));
    }

    #[tokio::test]
    async fn retries_transient_server_errors_and_succeeds() {
        let ok_body = serde_json::json!({
            "choices": [{
                "message": {
                    "role": "assistant",
                    "content": r#"{"personalInfo":{"mbtiType":"INTP"}}"#
                }
            }]
        })
        .to_string();

        let (url, hits, server) = spawn_mock_server(vec![
            ("503 Service Unavailable", "busy".to_string()),
            ("200 OK", ok_body),
        ]);

        let client =
            DeepSeekClient::with_endpoint("sk-test".to_string(), url, Duration::from_millis(10));
        let posts = vec![sample_post("p1", "2024-03-19 09:00:00", "测试正文")];
        let profile = client
            .analyze(&posts)
            .await
            .expect("should recover on retry");

        assert_eq!(profile.personal_info.mbti_type, "INTP");
        assert_eq!(hits.load(Ordering::SeqCst), 2);
        let _ = server.join();
    }

    #[tokio::test]
    async fn does_not_retry_unauthorized_responses() {
        let (url, hits, server) = spawn_mock_server(vec![(
            "401 Unauthorized",
            r#"{"error":"invalid api key"}"#.to_string(),
        )]);

        let client =
            DeepSeekClient::with_endpoint("sk-bad".to_string(), url, Duration::from_millis(10));
        let posts = vec![sample_post("p1", "2024-03-19 09:00:00", "测试正文")];
        let err = client.analyze(&posts).await.unwrap_err();

        assert!(err.contains("401"), "{err}");
        assert_eq!(hits.load(Ordering::SeqCst), 1);
        let _ = server.join();
    }
}
