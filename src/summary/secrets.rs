//! A safety net, not a guarantee: finds text that looks like a password, a token or a private key, and text
//! with characters that a person cannot see.

use std::ops::Range;

use unicode_general_category::{GeneralCategory, get_general_category};

/// The start of a token, the shortest rest that counts, and whether the rest must hold a digit, because the
/// start alone is also an ordinary word.
const TOKENS: [(&str, usize, bool); 35] = [
    ("ghp_", 16, false),
    ("gho_", 16, false),
    ("ghu_", 16, false),
    ("ghs_", 16, false),
    ("ghr_", 16, false),
    ("github_pat_", 16, false),
    ("glpat-", 16, false),
    ("gldt-", 16, false),
    ("sk-ant-", 16, false),
    ("sk-proj-", 16, false),
    ("sk-", 20, true),
    ("sk_live_", 12, false),
    ("sk_test_", 12, false),
    ("rk_live_", 12, false),
    ("whsec_", 16, false),
    ("xoxb-", 12, false),
    ("xoxp-", 12, false),
    ("xoxa-", 12, false),
    ("xoxr-", 12, false),
    ("xoxs-", 12, false),
    ("xapp-", 12, false),
    ("npm_", 30, true),
    ("pypi-", 30, true),
    ("hf_", 20, true),
    ("AIza", 30, false),
    ("ya29.", 16, true),
    ("GOCSPX-", 16, false),
    ("SG.", 30, true),
    ("shpat_", 16, false),
    ("dop_v1_", 16, false),
    ("lin_api_", 16, false),
    ("figd_", 16, false),
    ("AGE-SECRET-KEY-", 16, false),
    ("eyJ", 40, true),
    ("cio", 32, true),
];

const NAMES: [&str; 15] = [
    "password",
    "passwd",
    "passphrase",
    "secret",
    "secretkey",
    "secretkeybase",
    "apikey",
    "token",
    "accesskey",
    "accesskeyid",
    "privatekey",
    "authkey",
    "encryptionkey",
    "signingkey",
    "credentials",
];

pub(crate) fn found(text: &str) -> bool {
    !keys(text).is_empty()
        || text
            .split(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.')))
            .any(token)
        || text
            .lines()
            .any(|line| assigned(line) || signed_in(line) || authorized(line))
}

/// Where private keys stand. A key that never ends covers only the line where it starts.
pub(super) fn keys(text: &str) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    let mut at = 0;
    while let Some(start) = text[at..].find("-----BEGIN ").map(|n| at + n) {
        let line = text[start..].find('\n').map_or(text.len(), |n| start + n);
        at = line;
        if !text[start..line].contains("PRIVATE KEY") {
            continue;
        }
        if let Some(end) = text[line..].find("PRIVATE KEY").map(|n| line + n)
            && text[..end]
                .rfind("-----")
                .is_some_and(|dash| text[dash..end].starts_with("-----END "))
        {
            at = text[end..].find('\n').map_or(text.len(), |n| end + n);
        }
        found.push(start..at);
    }
    found
}

fn varied(value: &str) -> bool {
    let mut seen = value.to_ascii_lowercase().into_bytes();
    seen.sort_unstable();
    seen.dedup();
    seen.len() >= 6
}

fn token(word: &str) -> bool {
    let amazon = |start: &str| {
        word.strip_prefix(start).is_some_and(|rest| {
            rest.len() == 16
                && rest
                    .bytes()
                    .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
        })
    };
    amazon("AKIA")
        || amazon("ASIA")
        || TOKENS.iter().any(|&(start, shortest, digit)| {
            word.match_indices(start).any(|(at, _)| {
                let rest = &word[at + start.len()..];
                !word[..at].ends_with(|c: char| c.is_ascii_alphanumeric())
                    && rest.len() >= shortest
                    && varied(rest)
                    && (!digit || rest.bytes().any(|b| b.is_ascii_digit()))
            })
        })
}

/// `password=` or `"token": ` with a value that is not only a placeholder.
fn assigned(line: &str) -> bool {
    line.match_indices(['=', ':']).any(|(at, sign)| {
        let (before, after) = (&line[..at], &line[at + 1..]);
        if after.starts_with(['=', ':', '~', '>'])
            || before.ends_with(['=', '!', '<', '>', ':', '~'])
        {
            return false;
        }
        let name = before
            .trim_end_matches(['"', '\'', '`', ' ', '\t'])
            .rsplit(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.')))
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();
        // Alone, "pass" is an ordinary word and PWD is a folder.
        let short = ["_pass", "-pass", "_pwd", "-pwd"]
            .iter()
            .any(|end| name.ends_with(end));
        let name = name.replace(['_', '-', '.'], "");
        if !short && !NAMES.iter().any(|known| name.ends_with(known)) {
            return false;
        }
        let spaced = before.ends_with(' ') || after.starts_with([' ', '\t']);
        let value = after.trim_start();
        let quoted = value.starts_with(['"', '\'', '`']);
        let value = value.trim_start_matches(['"', '\'', '`']);
        let end = value
            .find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '`' | ',' | ';' | '&'))
            .unwrap_or(value.len());
        let (value, rest) = value.split_at(end);
        if placeholder(value) {
            return false;
        }
        // Without quotes, "token: the one from your account" and "token = read()" are prose and code.
        let alone = rest
            .trim_start_matches(['"', '\'', '`', ',', ';', '}', ' '])
            .is_empty();
        quoted || (sign == "=" && !spaced) || (alone && value.len() >= 4)
    })
}

fn placeholder(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    let first = lower.chars().next();
    first.is_none_or(|c| matches!(c, '$' | '<' | '{' | '%' | '[' | '*' | '(' | '#' | '.' | '…'))
        || lower.chars().all(|c| Some(c) == first)
        || value.contains(['(', '<', '['])
        || value.contains("${")
        || lower.contains("your")
        || [
            "process.env",
            "os.environ",
            "env.",
            "secrets.",
            "import.meta",
        ]
        .iter()
        .any(|start| lower.starts_with(start))
        || [
            "none",
            "null",
            "nil",
            "true",
            "false",
            "undefined",
            "string",
            "str",
            "text",
            "bytes",
            "required",
            "optional",
            "enabled",
            "disabled",
            "yes",
            "no",
            "number",
            "boolean",
        ]
        .contains(&lower.trim_end_matches('.'))
}

/// `https://name:password@host`
fn signed_in(line: &str) -> bool {
    line.match_indices("://").any(|(at, _)| {
        let rest = &line[at + 3..];
        let end = rest
            .find(|c: char| c.is_whitespace() || matches!(c, '/' | '"' | '\'' | '`' | '<' | '>'))
            .unwrap_or(rest.len());
        rest[..end]
            .rsplit_once('@')
            .and_then(|(user, _)| user.split_once(':'))
            .is_some_and(|(_, password)| !placeholder(password))
    })
}

fn authorized(line: &str) -> bool {
    ["bearer ", "basic "].iter().any(|start| {
        let lower = line.to_ascii_lowercase();
        lower.match_indices(start).any(|(at, _)| {
            let word = line[at + start.len()..]
                .split(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '`'))
                .next()
                .unwrap_or_default();
            word.len() >= 16
                && varied(word)
                && word.bytes().any(|b| b.is_ascii_digit())
                && !placeholder(word)
        })
    })
}

/// Characters that nobody sees, or that change the order of the text on the screen. The parts of an emoji
/// are allowed only next to the emoji they belong to.
pub(super) fn hidden(text: &str) -> bool {
    use GeneralCategory::*;
    let mut before = None;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let symbol = |c: Option<char>| {
            c.is_some_and(|c| {
                matches!(
                    get_general_category(c),
                    OtherSymbol | MathSymbol | ModifierSymbol
                )
            })
        };
        let bad = match c {
            '\n' | '\t' => false,
            '\u{fe0e}' | '\u{fe0f}' => {
                !symbol(before)
                    && !before.is_some_and(|c| {
                        c.is_ascii_digit() || matches!(c, '#' | '*' | '\u{203c}' | '\u{2049}')
                    })
            }
            '\u{200d}' => {
                !(symbol(before) || before == Some('\u{fe0f}')) || !symbol(chars.peek().copied())
            }
            '\u{fe00}'..='\u{fe0d}'
            | '\u{e0100}'..='\u{e01ef}'
            | '\u{034f}'
            | '\u{115f}'
            | '\u{1160}'
            | '\u{17b4}'
            | '\u{17b5}'
            | '\u{180b}'..='\u{180f}'
            | '\u{2800}'
            | '\u{3164}'
            | '\u{ffa0}' => true,
            c => matches!(
                get_general_category(c),
                Control | Format | LineSeparator | ParagraphSeparator
            ),
        };
        if bad {
            return true;
        }
        before = Some(c);
    }
    false
}

#[test]
fn text_that_looks_like_a_secret_is_found() {
    let made = |start: &str| format!("Use {start}{} here", "a1B2c3D4".repeat(5));
    for text in [
        "-----BEGIN PRIVATE KEY-----".into(),
        "-----BEGIN OPENSSH PRIVATE KEY-----\nabc\n-----END OPENSSH PRIVATE KEY-----".into(),
        "-----BEGIN PGP PRIVATE KEY BLOCK-----".into(),
        made("ghp_"),
        made("github_pat_"),
        made("sk-ant-"),
        made("sk-"),
        made("TOKEN='npm_"),
        made("x=AIza"),
        format!("ghp_{}", "abcdefghijklmnopqrstuvwxyz"),
        ["AKIA", "QWERTYUIOP123456"].concat(),
        "password=hunter2".into(),
        "DB_PASSWORD=changeme npm start".into(),
        "export KITE_TOKEN=password=example-not-real".into(),
        r#"{ "apiKey": "k2j3h4", "on": true }"#.into(),
        "client-secret: 8f7a6b".into(),
        "password = hunter2".into(),
        "DB_PASS=hunter2".into(),
        "MYSQL_PWD: hunter2".into(),
        "SECRET_KEY_BASE=9f8e7d6c5b4a".into(),
        "https://api.example/?token=8f7a6b&page=2".into(),
        "postgres://app:hunter2@localhost/app".into(),
        "curl -H 'Authorization: Bearer 8f7a6b5c4d3e2f1a0b9c'".into(),
    ] {
        assert!(found(&text), "{text}");
    }
}

#[test]
fn ordinary_text_is_not_called_a_secret() {
    for text in [
        "Set a password. The token expires after 5 minutes.",
        "token: the token from your account",
        "password: required",
        "export TOKEN=$OTHER",
        "TOKEN=<your token>",
        "API_KEY=your-api-key",
        "token = read_token()",
        "const token = process.env.TOKEN",
        "password: ${{ secrets.PASSWORD }}",
        "GITHUB_TOKEN=xxxxxxxxxxxxxxxxxxxx",
        "ghp_xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx",
        "Max tokens: 4096",
        "if password == other",
        "PWD=/srv/tide",
        "Second pass: slower",
        "SMTP_PASS=$PASS",
        "sk-learn is a wrapper for scikit-learn",
        "npm_config_registry changes the registry of npm",
        "https://example.org:8080/a@b",
        "git@github.com:example/tide.git",
        "-----BEGIN CERTIFICATE-----",
        "Lockfile hash 9f31c2d4e5f60718293a4b5c6d7e8f90",
    ] {
        assert!(!found(text), "{text}");
    }
}

#[test]
fn only_unseen_characters_make_text_unavailable() {
    for text in [
        "a\u{202e}b",
        "a\u{200b}b",
        "a\u{2066}b",
        "a\u{ad}b",
        "a\u{feff}b",
        "a\u{e0041}",
        "a\u{fe0f}",
        "a\u{fe01}",
        "a\u{200d}b",
        "🙂\u{200d}b",
        "\u{3164}",
        "a\u{7}",
        "a\u{2028}b",
    ] {
        assert!(hidden(text), "{text:?}");
    }
    for text in [
        "Oʻquv markazi, gʻazna",
        "Учёт смен: 2 клиники",
        "⚙\u{fe0f} Settings, 1\u{fe0f}\u{20e3}, ❤\u{fe0f}",
        "👩\u{200d}💻 and 👩🏽\u{200d}💻 and 🏳\u{fe0f}\u{200d}🌈",
        "one\n\ttwo",
        "日本語 العربية",
    ] {
        assert!(!hidden(text), "{text:?}");
    }
}
