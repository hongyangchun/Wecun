use crate::services::post::parse_weibo_datetime;

use crate::models::ExportContext;

use std::collections::HashSet;

pub fn sanitize_filename(input: &str) -> String {
    let forbidden = ['<', '>', ':', '"', '/', '\\', '|', '?', '*'];
    let mut result = String::with_capacity(input.len());

    for ch in input.chars() {
        if forbidden.contains(&ch) {
            result.push('_');
        } else if !ch.is_control() {
            result.push(ch);
        }
    }

    let trimmed = result.trim().trim_matches('.');
    if trimmed.is_empty() {
        "unnamed".to_string()
    } else {
        trimmed.chars().take(200).collect()
    }
}

pub fn dedupe_filenames(names: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut result = Vec::with_capacity(names.len());

    for name in names {
        let (base, ext) = match name.rfind('.') {
            Some(dot_pos) => (&name[..dot_pos], &name[dot_pos..]),
            None => (name.as_str(), ""),
        };

        let mut candidate = name.clone();
        let mut counter = 1;
        while seen.contains(&candidate) {
            candidate = if ext.is_empty() {
                format!("{name}_{counter}")
            } else {
                format!("{base}_{counter}{ext}")
            };
            counter += 1;
        }
        seen.insert(candidate.clone());
        result.push(candidate);
    }

    result
}

pub fn post_filename(created_at: &str, mblogid: &str, extension: &str) -> String {
    let date_prefix = parse_date_prefix(created_at);
    format!("{date_prefix}_{mblogid}.{extension}")
}

pub fn obsidian_post_filename(created_at: &str, title_hint: &str, extension: &str) -> String {
    let date_prefix = parse_date_prefix(created_at);
    let title = sanitize_filename(&truncate_chars(&normalize_title_hint(title_hint), 10));
    format!("{date_prefix}-{title}.{extension}")
}

/// Generate unified export filename with author name
/// Format: "AuthorName_Type-StartDate-EndDate.ext"
pub fn unified_export_filename(
    author_name: &str,
    type_label: &str,
    date_range_label: &str,
    extension: &str,
) -> String {
    let author = sanitize_filename(author_name);
    let type_part = sanitize_filename(type_label);
    let date_part = sanitize_filename(date_range_label);
    format!("{}_{}_{}.{}", author, type_part, date_part, extension)
}

/// Parse date range label into start-end format
/// Input: "2024-01-01至2024-12-31" or "全部时间"
/// Output: "2024-01-01-2024-12-31" or "all-time"
pub fn format_date_range_for_filename(date_range_label: &str) -> String {
    if date_range_label == ExportContext::ALL_TIME_LABEL {
        return date_range_label.to_string();
    }
    // Convert "2024-01-01至2024-12-31" to "2024-01-01-2024-12-31"
    date_range_label.replace("至", "-")
}

/// `YYYY-MM-DD` from a post's date, or "unknown" when it cannot be read. Used for image and
/// Obsidian file names, so a backup made by an earlier version keeps its names.
pub fn parse_date_prefix(created_at: &str) -> String {
    parse_weibo_datetime(created_at)
        .map(|date_time| date_time.format("%Y-%m-%d").to_string())
        .unwrap_or_else(|| "unknown".to_string())
}

fn normalize_title_hint(input: &str) -> String {
    let collapsed = input.split_whitespace().collect::<String>();
    let trimmed = collapsed.trim();
    if trimmed.is_empty() {
        "微博".to_string()
    } else {
        trimmed.to_string()
    }
}

fn truncate_chars(input: &str, limit: usize) -> String {
    input.chars().take(limit).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_date_shape_weibo_writes_gives_the_same_day_prefix() {
        assert_eq!(
            parse_date_prefix("Wed Mar 19 09:53:32 +0800 2014"),
            "2014-03-19"
        );
        assert_eq!(parse_date_prefix("2024-03-19 09:53:32"), "2024-03-19");
        assert_eq!(parse_date_prefix("2024-03-19"), "2024-03-19");
        assert_eq!(parse_date_prefix(" sometime "), "unknown");
    }

    #[test]
    fn file_names_are_safe_and_unique() {
        assert_eq!(sanitize_filename("a<b>:c/d\\e|f?*\"g"), "a_b__c_d_e_f___g");
        assert_eq!(sanitize_filename("  ...  "), "unnamed");
        assert_eq!(
            post_filename("2024-03-19 09:53:32", "Oabc", "jpg"),
            "2024-03-19_Oabc.jpg"
        );
        assert_eq!(
            obsidian_post_filename("2024-03-19 09:53:32", "  第一段 话 ", "md"),
            "2024-03-19-第一段话.md",
            "whitespace is dropped from the title"
        );
        assert_eq!(
            obsidian_post_filename("bad date", "", "md"),
            "unknown-微博.md"
        );
        assert_eq!(
            unified_export_filename("测试用户", "微博备份", "2024-01-01-2024-01-31", "html"),
            "测试用户_微博备份_2024-01-01-2024-01-31.html"
        );
    }

    #[test]
    fn colliding_names_get_a_counter_before_the_extension() {
        assert_eq!(
            dedupe_filenames(&[
                "a.md".to_string(),
                "a.md".to_string(),
                "a_1.md".to_string(),
                "b".to_string(),
                "b".to_string()
            ]),
            ["a.md", "a_1.md", "a_1_1.md", "b", "b_1"]
        );
    }

    #[test]
    fn the_date_label_keeps_its_wording_in_file_names() {
        assert_eq!(
            format_date_range_for_filename("2024-01-01至2024-01-31"),
            "2024-01-01-2024-01-31"
        );
        assert_eq!(format_date_range_for_filename("全部时间"), "全部时间");
    }
}
