use std::collections::BTreeMap;

use jiff::Timestamp;
use needhound::{
    discover::{ASK_LIMIT, ASK_PATH, ISSUE_LIMIT, ISSUES_PATH, PublicScope},
    discover::{Page, Report},
};
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use serde_json::Value;
use sha2::{Digest, Sha256};
use unicode_general_category::{GeneralCategory, get_general_category};

use crate::public::{Endpoint, Error, Result};

pub type Fetch = dyn Fn(Endpoint, &str) -> Result<Vec<u8>> + Send + Sync;

/// The length of an excerpt, and how much of it can stand before the topic. Then the words of the topic fit.
const EXCERPT: usize = 400;
const LEAD: usize = 100;
const SPAN: usize = EXCERPT - LEAD - 4;

/// The reports of one source, and the IDs of those that one person wrote.
type Found = (Vec<Report>, Vec<Vec<String>>);

type Reader<'a> = dyn Fn(Endpoint, &str) -> Result<Vec<u8>> + 'a;

pub fn collect(fetch: &Reader<'_>, topic: &str, github: bool) -> Page {
    let result = if github {
        issues(fetch, topic).map(|reports| (reports, vec![]))
    } else {
        ask(fetch, topic)
    };
    let failed = |why: &str| (Some(why.into()), Found::default());
    let (error, (mut reports, people)) = match result {
        Ok(found) => (None, found),
        Err(Error::Limited) => failed("Rate limited or denied"),
        // Both addresses are fixed. If one is gone or moved, waiting does not help.
        Err(Error::Invalid | Error::NotPublic) => failed("Incomplete or invalid response"),
        Err(Error::Unavailable) => failed("Unavailable"),
    };
    reports.sort_by(|a, b| a.id.cmp(&b.id));
    reports.dedup_by(|a, b| a.id == b.id);
    Page {
        checked: Timestamp::now().to_string(),
        error,
        reports,
        people,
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

/// `find` says where the text is about the topic, or that the report is not about it.
fn report(
    id: String,
    url: String,
    published: Timestamp,
    title: &str,
    body: &str,
    find: impl Fn(&str, &str) -> Option<usize>,
) -> Result<Option<Report>> {
    let title = clean(title);
    let body = clean(body);
    if title.is_empty() || published.as_second() <= 0 {
        return Err(Error::Invalid);
    }
    let Some(position) = find(&title, &body) else {
        return Ok(None);
    };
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
    let start = body.floor_char_boundary(position.saturating_sub(LEAD));
    let mut snippet = excerpt(&body[start..], EXCERPT);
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

/// The same place for the topic as one phrase, which is how GitHub is asked.
fn exact(title: &str, body: &str, topic: &str) -> Option<usize> {
    let topic = topic.to_ascii_lowercase();
    phrase(body, &topic).or_else(|| phrase(title, &topic).map(|_| 0))
}

fn issues(fetch: &Reader<'_>, topic: &str) -> Result<Vec<Report>> {
    let scope = PublicScope::new(topic).map_err(|_| Error::Invalid)?;
    let query = utf8_percent_encode(&scope.query, NON_ALPHANUMERIC).to_string();
    let path = format!("{ISSUES_PATH}?q={query}&per_page={ISSUE_LIMIT}");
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
            format!("github:{id}"),
            url,
            published,
            text(&issue["title"])?,
            body,
            |title, body| exact(title, body, topic),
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

/// Whether one word is the other, or its plural.
fn same(a: &str, b: &str) -> bool {
    let plural = |many: &str, one: &str| {
        many.strip_prefix(one)
            .is_some_and(|rest| rest == "s" || rest == "es")
            || (one.strip_suffix('y')).is_some_and(|stem| many.strip_suffix("ies") == Some(stem))
    };
    a == b || plural(a, b) || plural(b, a)
}

fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
}

/// Where the excerpt of a post starts to show the topic: every word is in the title or close together in the text.
fn close(title: &str, body: &str, topic: &str) -> Option<usize> {
    let topic = topic.to_ascii_lowercase();
    let wanted = words(&topic).collect::<Vec<_>>();
    // A topic has at most 64 characters, so it has at most 32 words.
    let mark = |word: &str| {
        let word = word.to_lowercase();
        let hits = wanted.iter().enumerate().filter(|(_, w)| same(w, &word));
        hits.fold(0_u32, |mark, (i, _)| mark | 1 << i)
    };
    let all = (0..wanted.len()).fold(0, |mark, i| mark | 1 << i);
    let missing = all & !words(title).fold(0, |found, word| found | mark(word));
    let marks = words(body)
        .map(|word| {
            (
                word.as_ptr() as usize - body.as_ptr() as usize,
                word.len(),
                mark(word),
            )
        })
        .filter(|&(_, _, mark)| mark != 0)
        .collect::<Vec<_>>();
    let shortest = |need: u32| {
        let spans = marks.iter().enumerate().filter_map(|(i, &(start, _, _))| {
            let mut found = 0;
            marks[i..]
                .iter()
                .map(|&(at, length, mark)| {
                    found |= mark;
                    (at + length - start, found)
                })
                .take_while(|&(span, _)| span <= SPAN)
                .find(|&(_, found)| found & need == need)
                .map(|(span, _)| (span, start))
        });
        spans.min().map(|(_, start)| start)
    };
    shortest(all).or_else(|| {
        if missing == 0 {
            Some(0)
        } else {
            shortest(missing)
        }
    })
}

/// One page of the Hacker News search. It holds the whole text of each post, so no second request is needed.
fn ask(fetch: &Reader<'_>, topic: &str) -> Result<Found> {
    let scope = PublicScope::new(topic).map_err(|_| Error::Invalid)?;
    let query = utf8_percent_encode(&scope.words, NON_ALPHANUMERIC).to_string();
    let path = format!(
        "{ASK_PATH}?query={query}&tags=ask_hn&hitsPerPage={ASK_LIMIT}&typoTolerance=false\
         &attributesToRetrieve=title,story_text,created_at_i,author,_tags&attributesToHighlight=%5B%5D"
    );
    let page: Value =
        serde_json::from_slice(&fetch(Endpoint::Ask, &path)?).map_err(|_| Error::Invalid)?;
    let hits = page["hits"].as_array().ok_or(Error::Invalid)?;
    if hits.len() > ASK_LIMIT {
        return Err(Error::Invalid);
    }
    let mut reports = vec![];
    let mut people = BTreeMap::<&str, Vec<String>>::new();
    for hit in hits {
        let post = text(&hit["objectID"])?;
        let tags = hit["_tags"].as_array().ok_or(Error::Invalid)?;
        if !post
            .parse()
            .is_ok_and(|id: u64| id > 0 && id.to_string() == post)
            || !tags.iter().any(|tag| tag == "ask_hn")
        {
            return Err(Error::Invalid);
        }
        let Some(title) = text(&hit["title"])?.strip_prefix("Ask HN:") else {
            continue;
        };
        let published = Timestamp::from_second(hit["created_at_i"].as_i64().ok_or(Error::Invalid)?)
            .map_err(|_| Error::Invalid)?;
        let body = match &hit["story_text"] {
            Value::Null => String::new(),
            value => plain_text(text(value)?),
        };
        let id = format!("hn:{post}");
        let url = format!("https://news.ycombinator.com/item?id={post}");
        let author = text(&hit["author"])?;
        if let Some(report) = report(id, url, published, title, &body, |title, body| {
            close(title, body, topic)
        })? {
            let ids = people.entry(author).or_default();
            if !ids.contains(&report.id) {
                ids.push(report.id.clone());
            }
            reports.push(report);
        }
    }
    let people = people.into_values().filter(|ids| ids.len() > 1).collect();
    Ok((reports, people))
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
    let make = |body: &str| {
        report(
            "hn:1".into(),
            String::new(),
            time,
            "Daily mail",
            body,
            |title, body| exact(title, body, "AI"),
        )
        .unwrap()
    };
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

#[test]
fn a_post_is_about_the_topic_when_its_words_are_seen_together() {
    let far = format!("webhook {} retries", "x".repeat(SPAN));
    for (topic, title, body, place) in [
        (
            "webhook retries",
            "Tests",
            "Our webhook has no retry",
            Some(4),
        ),
        ("webhook retry", "Webhooks", "Too many RETRIES", Some(9)),
        (
            "webhook retries",
            "A retry for each webhook",
            "Help",
            Some(0),
        ),
        ("webhook retries", "Tests", &far, None),
        ("webhook retries", "Webhook", &far, Some(8 + SPAN + 1)),
        ("webhook retries", "Tests", "Our webhook fails", None),
        ("movies", "Which movie?", "", Some(0)),
        ("mail box", "Mailboxes", "", None),
        ("mail box", "Boxes for mail", "", Some(0)),
        ("AI tools", "Daily tools", "It failed", None),
        ("end-to-end tests", "Slow end to end test", "", Some(0)),
        ("retry webhook", "", "retry it. é webhook, retry", Some(13)),
    ] {
        assert_eq!(
            close(title, body, topic),
            place,
            "{topic}: {title}, {body:.40}"
        );
    }
    let time = Timestamp::from_second(1).unwrap();
    let body = format!(
        "{} webhook {} retries {}",
        "é".repeat(300),
        "y".repeat(SPAN - 16),
        "z".repeat(300)
    );
    let find = |title: &str, body: &str| close(title, body, "webhook retries");
    let post = report("hn:1".into(), String::new(), time, "Tests", &body, find);
    let excerpt = post.unwrap().unwrap().excerpt;
    assert!(excerpt.contains(" webhook ") && excerpt.contains(" retries"));
}
