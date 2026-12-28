use super::*;

const STARTS: &[&str] = &[
    "want to ",
    "need to ",
    "would like to ",
    "would love to ",
    "i'd like to ",
    "i'd love to ",
    "trying to ",
    "able to ",
    "a way to ",
    "an option to ",
    "possible to ",
    "how can i ",
    "how do i ",
    "how to ",
    "can you please ",
    "please ",
    "let me ",
    "let users ",
    "allow users to ",
    "have to ",
    "has to ",
    "manually ",
    "we currently ",
    "i currently ",
];

const IMPERATIVES: &str = "archive|assign|attach|block|bookmark|browse|capture|change|check|choose|combine|compare|convert|copy|create|customize|delete|detect|display|download|edit|export|extract|filter|find|generate|group|hide|highlight|import|insert|link|list|load|manage|map|match|merge|move|open|order|organize|paste|pin|preview|print|read|record|remove|rename|replace|report|restore|save|scan|schedule|search|select|send|share|show|sort|split|store|sync|track|translate|update|upload|view";
const PREPOSITIONS: &str = "to|from|in|on|as|by|into|with|for|using|without|across|between|via|based|before|after|over|under|per|at|through";

fn listed(list: &str, word: &str) -> bool {
    list.split('|')
        .any(|entry| word.eq_ignore_ascii_case(entry))
}

struct Request<'a> {
    source: &'a Signal<'a>,
    quote: &'a str,
    action: String,
    detail: &'a str,
    manual: bool,
    step: bool,
}

fn request<'a>(source: &'a Signal<'a>, quote: &'a str, title: bool) -> Option<Request<'a>> {
    let quote = quote.trim().trim_end_matches(['.', '?', '!']);
    if quote.len() < 14
        || quote.contains("http")
        || quote.contains("```")
        || contains(
            &words(quote),
            "not|never|don t|doesn t|shouldn t|mustn t|no longer|won t|didn t",
        )
    {
        return None;
    }
    let lower = quote.to_ascii_lowercase();
    let start = STARTS
        .iter()
        .filter_map(|p| {
            lower
                .rfind(p)
                .filter(|&i| i == 0 || !lower.as_bytes()[i - 1].is_ascii_alphanumeric())
                .map(|i| i + p.len())
        })
        .max();
    let mut phrase = quote[start.unwrap_or(0)..].trim_start();
    if start.is_none() {
        if !source.report.id.starts_with("github:") {
            return None;
        }
        phrase = phrase.trim_start_matches(['-', ' ', '*']);
        if phrase.starts_with('[') {
            phrase = phrase.split_once(']')?.1.trim_start();
        }
        let verb = phrase.split_whitespace().next()?;
        if !listed(IMPERATIVES, verb) {
            return None;
        }
    }
    let phrase = phrase.split([',', ';', '(', ':', '?', '!']).next()?.trim();
    let (verb, rest) = phrase.split_once(' ')?;
    let rest = ["the ", "my ", "our "]
        .iter()
        .find_map(|p| rest.strip_prefix(p))
        .unwrap_or(rest);
    let verb = verb.to_ascii_lowercase();
    if !(3..=18).contains(&verb.len())
        || !verb.bytes().all(|b| b.is_ascii_lowercase())
        || contains(
            &words(&verb),
            "use|see|know|have|get|make|take|look|help|work|not|fix|add|support|build|keep|put|run|try|ask|set|write|understand|learn|start|stop|avoid|give|offer|allow",
        )
        || phrase.contains(['`', '#', '[', ']', '*', '…', '<', '>', '=', '/', '\\'])
        || contains(
            &words(rest),
            "cannot|instead|should|could|would|but|because|then|which|that|when|if|you|me|my|our|i|we|your|their|it|them|this|these|those",
        )
    {
        return None;
    }
    let parts: Vec<_> = rest.split_whitespace().collect();
    let at = parts.iter().position(|w| listed(PREPOSITIONS, w))?;
    if !(1..=4).contains(&at) || !(2..=11).contains(&(parts.len() - at)) {
        return None;
    }
    let object = parts[..at].join(" ");
    if object.len() < 3
        || contains(
            &words(&object),
            "thing|things|one|all|some|and|or|other|more|new|data|stuff|anything|something|people|users|app|tool|option|way|ability",
        )
    {
        return None;
    }
    let detail = rest.strip_prefix(&object)?.trim_start();
    if detail.len() > 90
        || listed(PREPOSITIONS, parts.last()?)
        || listed("the|a|an|and|of|or", parts.last()?)
    {
        return None;
    }
    let manual = contains(
        &words(quote),
        "manually|have to|has to|i currently|we currently",
    );
    let quote = if title {
        source.report.title.as_str()
    } else {
        quote
    };
    Some(Request {
        source,
        quote,
        action: format!("{verb} {object}"),
        detail,
        manual,
        step: false,
    })
}

fn steps<'a>(source: &'a Signal<'a>) -> Vec<Request<'a>> {
    let report = source.report;
    let title = report.title.trim_end_matches('.').trim();
    let Some((verb, object)) = title.split_once(' ') else {
        return vec![];
    };
    if !report.id.starts_with("github:")
        || !listed(IMPERATIVES, verb)
        || object.split_whitespace().count() > 4
        || !object
            .chars()
            .all(|c| c.is_alphanumeric() || c == ' ' || c == '-')
        || object.split_whitespace().any(|w| listed(PREPOSITIONS, w))
        || contains(
            &words(object),
            "it|this|that|these|them|support|all|and|not|any|data|things",
        )
    {
        return vec![];
    }
    let concrete = |s: &str| {
        (15..=110).contains(&s.len())
            && s.split_whitespace().count() >= 4
            && !s.contains(['`', '…', '#', '<', '>', '*', '=', '/', '\\'])
            && s.split_whitespace()
                .next()
                .is_some_and(|w| listed(IMPERATIVES, w) && !w.eq_ignore_ascii_case(verb))
            && !contains(
                &words(s),
                "not|never|instead|must|don t|test|tests|this|them|it|should|if|we|i",
            )
    };
    report
        .excerpt
        .split(['.', '!', '?', ':', ',', ';', '[', ']'])
        .map(|s| {
            s.trim()
                .trim_start_matches("- ")
                .trim_end_matches('-')
                .trim_end()
        })
        .filter(|s| concrete(s))
        .map(|s| Request {
            source,
            quote: s,
            action: format!("{} {object}", verb.to_ascii_lowercase()),
            detail: s,
            manual: false,
            step: true,
        })
        .collect()
}

fn complementary_steps(a: &Request<'_>, b: &Request<'_>) -> bool {
    let verb = |s: &str| {
        s.split_whitespace()
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase()
    };
    if verb(a.detail) == verb(b.detail) {
        return false;
    }
    let action = words(&a.action);
    words(&format!("{} {}", a.detail, b.detail))
        .split_whitespace()
        .any(|w| {
            w.len() >= 4
                && !listed(
                    "then|each|with|from|have|that|before|after|when|will|only|first",
                    w,
                )
                && !contains(&action, w)
                && contains(&a.source.text, w)
                && contains(&b.source.text, w)
        })
}

fn details(input: &str) -> Vec<String> {
    words(input)
        .split_whitespace()
        .skip(1)
        .filter(|w| w.len() > 2 && !listed("the|and|all|for|with|any|one|each|from|into|more", w))
        .map(|w| w.trim_end_matches('s').to_owned())
        .collect()
}

fn constraint(r: &Request<'_>) -> Option<String> {
    if r.quote != r.source.report.title {
        return None;
    }
    let terms = words(&format!("{} {}", r.action, r.detail));
    r.source
        .report
        .excerpt
        .split_inclusive(". ")
        .map(str::trim)
        .filter(|line| {
            (25..=150).contains(&line.len())
                && line.starts_with(char::is_uppercase)
                && line.matches('(').count() == line.matches(')').count()
                && !line.contains(['…', '#', '*', '`', '[', ']'])
                && !line.contains("http")
        })
        .find(|line| {
            let text = words(line);
            contains(
                &text,
                "should|must|needs to|have to|has to|without|cannot|so that",
            ) && !contains(&text, "pr|pull request|commit|unit tests|test coverage")
                && terms.split_whitespace().any(|word| {
                    word.len() >= 3
                        && !listed(PREPOSITIONS, word)
                        && !listed("the|and|all|one|any|each", word)
                        && contains(&text, word)
                })
        })
        .map(str::to_owned)
}

pub(super) fn matches(signals: &[Signal<'_>], changed: &[String]) -> Vec<Candidate> {
    let mut requests = Vec::new();
    for signal in signals {
        let r = signal.report;
        if r.excerpt.len() < 25 || r.excerpt.to_ascii_lowercase().contains("[x]") {
            continue;
        }
        requests.extend(steps(signal));
        if contains(
            &words(&r.excerpt),
            "please|request|requested|need|would|should|manually|want|allow|expected|missing|currently|cannot|unable|instead|support|let|could|wish",
        ) {
            requests.extend(request(signal, &r.title, true));
        }
        requests.extend(
            r.excerpt
                .split_inclusive(['.', '?', '!', ';'])
                .filter_map(|s| request(signal, s, false)),
        );
    }
    let mut best = std::collections::BTreeMap::new();
    for (i, a) in requests.iter().enumerate() {
        for b in &requests[i + 1..] {
            if !a.source.separate(b.source)
                || !a.action.eq_ignore_ascii_case(&b.action)
                || a.step != b.step
            {
                continue;
            }
            if a.step && !complementary_steps(a, b) {
                continue;
            }
            let (left, right) = (details(a.detail), details(b.detail));
            if (!a.step && left.last() == right.last())
                || !left.iter().any(|x| !right.contains(x))
                || !right.iter().any(|x| !left.contains(x))
            {
                continue;
            }
            let pair = [a, b];
            let score = (
                pair.iter()
                    .filter(|r| changed.contains(&r.source.report.id))
                    .count(),
                a.manual || b.manual,
                a.detail.split_whitespace().next() == b.detail.split_whitespace().next(),
                std::cmp::Reverse(a.detail.len() + b.detail.len()),
            );
            let action = a.action.to_ascii_lowercase();
            if best
                .get(&action)
                .is_none_or(|(previous, _)| &score > previous)
            {
                best.insert(action, (score, pair));
            }
        }
    }
    let mut ranked: Vec<_> = best.into_values().collect();
    ranked.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
    ranked.into_iter().map(|(_, pair)| combine(pair)).collect()
}

fn combine(pair @ [a, b]: [&Request<'_>; 2]) -> Candidate {
    let mut title = a.action.clone();
    title[..1].make_ascii_uppercase();
    let first = a.detail.split_once(' ');
    let second = b.detail.split_once(' ');
    let variants = match (first, second) {
        (Some((prefix, _)), Some((other, tail))) if prefix == other => {
            format!("{} or {tail}", a.detail)
        }
        _ => format!("{} or {}", a.detail, b.detail),
    };
    let mut proposal = if a.step {
        let mut parts = pair.map(|r| r.detail.to_owned());
        for part in &mut parts {
            part[..1].make_ascii_uppercase();
        }
        parts.join(". ") + "."
    } else if a.manual || b.manual {
        format!(
            "Automate the repeated step: {} {variants}. Save each setup for the next run.",
            a.action
        )
    } else {
        match (first, second) {
            (Some(("by", _)), Some(("by", _))) => format!(
                "{title} {variants}. Let people combine both criteria and save the result as a preset."
            ),
            (Some(("as" | "in", _)), Some(("as" | "in", _)))
                if ["export", "download", "save", "convert", "print"]
                    .contains(&a.action.split_whitespace().next().unwrap_or_default()) =>
            {
                format!("{title} {variants}. Preview the selected output before committing to it.")
            }
            _ => format!("Let people {} {variants}.", a.action),
        }
    };
    let mut reports = pair.map(|r| Citation {
        id: r.source.report.id.clone(),
        quote: r.quote.into(),
    });
    for (report, request) in reports.iter_mut().zip(pair) {
        if let Some(line) = constraint(request) {
            proposal.push_str(&format!(" Check this condition from the report: “{line}”"));
            report.quote = line;
            break;
        }
    }
    candidate(
        pair.map(|r| r.source.report),
        Box::new(reports),
        title,
        format!("People who need to {}", a.action),
        if a.step {
            format!(
                "Both issues ask for a way to {}. The proposed steps come from the two passages below.",
                a.action
            )
        } else {
            format!(
                "Both passages describe the same action, “{}”. One specifies “{}”, the other “{}”.",
                a.action, a.detail, b.detail
            )
        },
        proposal,
        &a.action,
    )
}
