use jiff::Timestamp;
use needhound::{
    discover::{ASK_LIMIT, ASK_PATH, ISSUE_LIMIT, ISSUES_PATH, PublicScope, item_path},
    discover::{Page, Report},
};
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use serde_json::Value;
use sha2::{Digest, Sha256};
use unicode_general_category::{GeneralCategory, get_general_category};

use crate::public::{Endpoint, Error, Result};

pub type Fetch = dyn Fn(Endpoint, &str) -> Result<Vec<u8>> + Send + Sync;

type Reader<'a> = dyn Fn(Endpoint, &str) -> Result<Vec<u8>> + 'a;

pub fn collect(fetch: &Reader<'_>, topic: &str, github: bool) -> Page {
    let result = if github {
        issues(fetch, topic)
    } else {
        ask(fetch, topic)
    };
    let (error, mut reports) = match result {
        Ok(reports) => (None, reports),
        Err(Error::Limited) => (Some("Rate limited or denied".into()), vec![]),
        Err(Error::Invalid) => (Some("Incomplete or invalid response".into()), vec![]),
        Err(_) => (Some("Unavailable".into()), vec![]),
    };
    reports.sort_by(|a, b| a.id.cmp(&b.id));
    reports.dedup_by(|a, b| a.id == b.id);
    Page {
        checked: Timestamp::now().to_string(),
        error,
        reports,
    }
}

fn number(value: &Value) -> Result<u64> {
    value.as_u64().filter(|&n| n > 0).ok_or(Error::Invalid)
}

fn text(value: &Value) -> Result<&str> {
    value.as_str().ok_or(Error::Invalid)
}

fn clean(raw: &str) -> String {
    raw.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .filter(|&c| {
            !matches!(
                get_general_category(c),
                GeneralCategory::Control | GeneralCategory::Format
            )
        })
        .collect()
}

fn excerpt(text: &str, limit: usize) -> String {
    let mut chars = text.chars();
    let mut result: String = chars.by_ref().take(limit).collect();
    if chars.next().is_some() {
        result.push('…');
    }
    result
}

fn phrase(text: &str, needle: &str) -> Option<usize> {
    let lower = text.to_ascii_lowercase();
    lower.char_indices().find_map(|(i, _)| {
        let rest = lower[i..].strip_prefix(needle)?;
        let before = text[..i].chars().next_back();
        let after = rest.chars().next();
        (!before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric))
            .then_some(i)
    })
}

fn report(
    topic: &str,
    id: String,
    url: String,
    published: Timestamp,
    title: &str,
    body: &str,
) -> Result<Option<Report>> {
    let title = clean(title);
    let body = clean(body);
    if title.is_empty() || published.as_second() <= 0 {
        return Err(Error::Invalid);
    }
    let needle = topic.to_ascii_lowercase();
    let position = phrase(&body, &needle);
    if position.is_none() && phrase(&title, &needle).is_none() {
        return Ok(None);
    }
    let content = if body.is_empty() { &title } else { &body };
    let normalized = content
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let digest = Sha256::digest(if normalized.is_empty() {
        content
    } else {
        &normalized
    });
    let start = body.floor_char_boundary(position.unwrap_or(0).saturating_sub(100));
    let mut snippet = excerpt(&body[start..], 400);
    if start > 0 {
        snippet.insert(0, '…');
    }
    Ok(Some(Report {
        id,
        url,
        published: published.to_string(),
        title: excerpt(&title, 200),
        excerpt: snippet,
        digest: digest.iter().map(|b| format!("{b:02x}")).collect(),
    }))
}

fn issues(fetch: &Reader<'_>, topic: &str) -> Result<Vec<Report>> {
    let scope = PublicScope::new(topic).map_err(|_| Error::Invalid)?;
    let query = utf8_percent_encode(&scope.query, NON_ALPHANUMERIC).to_string();
    let path = format!("{ISSUES_PATH}?q={query}&sort=created&order=desc&per_page={ISSUE_LIMIT}");
    let page: Value =
        serde_json::from_slice(&fetch(Endpoint::GitHub, &path)?).map_err(|_| Error::Invalid)?;
    let items = page["items"].as_array().ok_or(Error::Invalid)?;
    if page["incomplete_results"] != false || items.len() > ISSUE_LIMIT {
        return Err(Error::Invalid);
    }
    let mut reports = vec![];
    for issue in items {
        if issue.get("pull_request").is_some() || issue["state"] == "closed" {
            continue;
        }
        let id = number(&issue["id"])?;
        let n = number(&issue["number"])?;
        let repo = text(&issue["repository_url"])?
            .strip_prefix("https://api.github.com/repos/")
            .filter(|name| crate::github::repository(name))
            .ok_or(Error::Invalid)?;
        let url = format!("https://github.com/{repo}/issues/{n}");
        if issue["state"] != "open"
            || issue["html_url"] != url
            || issue["url"] != format!("https://api.github.com/repos/{repo}/issues/{n}")
        {
            return Err(Error::Invalid);
        }
        let published = text(&issue["created_at"])?
            .parse()
            .map_err(|_| Error::Invalid)?;
        let body = if issue["body"].is_null() {
            ""
        } else {
            text(&issue["body"])?
        };
        if let Some(report) = report(
            topic,
            format!("github:{id}"),
            url,
            published,
            text(&issue["title"])?,
            body,
        )? {
            reports.push(report);
        }
    }
    Ok(reports)
}

fn plain_text(html: &str) -> String {
    let mut tag = false;
    let mut plain = String::new();
    for c in html.chars() {
        match c {
            '<' => tag = true,
            '>' if tag => {
                tag = false;
                plain.push(' ');
            }
            _ if !tag => plain.push(c),
            _ => {}
        }
    }
    plain
        .replace("&#x27;", "'")
        .replace("&#x2F;", "/")
        .replace("&quot;", "\"")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

fn ask(fetch: &Reader<'_>, topic: &str) -> Result<Vec<Report>> {
    let ids: Vec<u64> =
        serde_json::from_slice(&fetch(Endpoint::Ask, ASK_PATH)?).map_err(|_| Error::Invalid)?;
    let mut reports = vec![];
    for (i, &id) in ids.iter().take(ASK_LIMIT).enumerate() {
        if id == 0 {
            return Err(Error::Invalid);
        }
        if ids[..i].contains(&id) {
            continue;
        }
        let bytes = fetch(Endpoint::Ask, &item_path(id))?;
        let item: Value = serde_json::from_slice(&bytes).map_err(|_| Error::Invalid)?;
        if item.is_null() || item["deleted"] == true || item["dead"] == true {
            continue;
        }
        if number(&item["id"])? != id {
            return Err(Error::Invalid);
        }
        if text(&item["type"])? != "story" {
            continue;
        }
        let Some(title) = text(&item["title"])?.strip_prefix("Ask HN:") else {
            continue;
        };
        let published = Timestamp::from_second(item["time"].as_i64().ok_or(Error::Invalid)?)
            .map_err(|_| Error::Invalid)?;
        let body = match item.get("text") {
            Some(value) => plain_text(text(value)?),
            None => String::new(),
        };
        let url = format!("https://news.ycombinator.com/item?id={id}");
        if let Some(report) = report(topic, format!("hn:{id}"), url, published, title, &body)? {
            reports.push(report);
        }
    }
    Ok(reports)
}

#[test]
fn rejected_word_boundaries_do_not_hide_overlapping_phrases() {
    let find = |text: &str| phrase(text, "end to end");
    assert_eq!(
        find("Migrating from frontend to end to end tests"),
        Some("Migrating from frontend to ".len())
    );
    assert_eq!(
        find("Migrating from UI to end to end tests"),
        Some("Migrating from UI to ".len())
    );
    assert_eq!(find("Migrating from frontend to end tests"), None);
    assert_eq!(find("éEnd to END tests"), None);
    assert_eq!(find("End to ENDé tests"), None);
    assert_eq!(find("End to END tests"), Some(0));
}

#[test]
fn short_topics_require_whole_words_and_excerpts_keep_the_match() {
    let time = Timestamp::from_second(1).unwrap();
    let make =
        |body: &str| report("AI", "hn:1".into(), String::new(), time, "Daily mail", body).unwrap();
    assert!(make("failed again").is_none());
    let body = format!("{} AI tools {}", "é".repeat(500), "x".repeat(500));
    let item = make(&body).unwrap();
    assert!(item.excerpt.contains("AI tools") && item.excerpt.chars().count() <= 402);
    assert_eq!(item.digest, make(&body.to_lowercase()).unwrap().digest);
    assert_ne!(
        item.digest,
        make(&format!("{body} changed")).unwrap().digest
    );
}
