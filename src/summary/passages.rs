//! Turns a README into passages that a person can choose one by one: each paragraph, list, table or code
//! block, with its nearest heading. The words stay as they are in the file. Markup, images, comments and
//! link addresses are left out, because nobody sees them on the rendered page.

use std::ops::Range;

use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};

use super::{LONGEST, secrets};

pub(super) struct Passage {
    pub(super) heading: Option<String>,
    pub(super) text: String,
    pub(super) key: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Paragraph,
    List,
    Code,
}

struct Block {
    section: usize,
    kind: Kind,
    passage: Passage,
}

#[derive(Default)]
struct Reader {
    blocks: Vec<Block>,
    heading: Option<String>,
    headings: Vec<String>,
    section: usize,
    text: String,
    html: String,
    lists: Vec<Option<u64>>,
    tables: usize,
    cells: usize,
    code: bool,
    silent: usize,
    hidden_tag: Option<&'static str>,
    links: usize,
    in_link: usize,
    outside: bool,
    only_anchors: bool,
    keys: Vec<Range<usize>>,
    from: usize,
}

pub(super) fn passages(text: &str) -> Vec<Passage> {
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_GFM
        | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS;
    let mut reader = Reader {
        keys: secrets::keys(text),
        ..Reader::default()
    };
    for (event, range) in Parser::new_ext(text, options).into_offset_iter() {
        reader.event(event, range);
    }
    if reader.blocks.is_empty() && !reader.headings.is_empty() {
        return vec![Passage {
            heading: None,
            text: reader.headings.join("\n"),
            key: false,
        }];
    }
    join(reader.blocks)
}

/// "Then run:" says nothing without the command below it.
fn join(blocks: Vec<Block>) -> Vec<Passage> {
    let mut joined: Vec<Block> = Vec::new();
    for block in blocks {
        match joined.last_mut() {
            Some(lead)
                if lead.kind == Kind::Paragraph
                    && (block.kind != Kind::Paragraph || lead.passage.text.len() <= 40)
                    && lead.section == block.section
                    && lead.passage.text.ends_with(':')
                    && lead.passage.text.len() + block.passage.text.len() < LONGEST =>
            {
                lead.kind = block.kind;
                lead.passage.text.push('\n');
                lead.passage.text.push_str(&block.passage.text);
                lead.passage.key |= block.passage.key;
            }
            _ => joined.push(block),
        }
    }
    joined.into_iter().map(|block| block.passage).collect()
}

impl Reader {
    fn event(&mut self, event: Event<'_>, range: Range<usize>) {
        match event {
            Event::Start(tag) => self.start(tag, range.start),
            Event::End(tag) => self.end(tag, range),
            Event::Text(text) if self.code => self.write_code(&text),
            Event::Text(text) => self.write(&text),
            Event::Code(text) => {
                self.write("`");
                self.write(&text);
                self.write("`");
            }
            Event::SoftBreak => self.write(" "),
            Event::HardBreak => self.line(),
            Event::InlineHtml(tag) => self.inline(&tag),
            Event::Html(html) => self.html.push_str(&html),
            Event::TaskListMarker(done) => self.text.push_str(if done { "[x] " } else { "[ ] " }),
            _ => (),
        }
    }

    fn nested(&self) -> bool {
        !self.lists.is_empty() || self.tables > 0
    }

    fn start(&mut self, tag: Tag<'_>, at: usize) {
        match tag {
            Tag::Heading { .. } | Tag::Paragraph if !self.nested() => self.begin(at),
            Tag::Paragraph if !self.fresh_item() => self.line(),
            Tag::CodeBlock(_) => {
                if !self.nested() {
                    self.begin(at);
                } else if !self.fresh_item() {
                    self.line();
                }
                self.code = true;
            }
            Tag::Table(_) => {
                if !self.nested() {
                    self.begin(at);
                }
                self.tables += 1;
            }
            Tag::TableHead | Tag::TableRow => {
                self.line();
                self.cells = 0;
            }
            Tag::TableCell => {
                if self.cells > 0 {
                    self.text.push_str(" | ");
                }
                self.cells += 1;
            }
            Tag::List(first) => {
                if !self.nested() {
                    self.begin(at);
                }
                self.lists.push(first);
            }
            Tag::Item => {
                let depth = self.lists.len().saturating_sub(1);
                if !self.text.is_empty() {
                    self.text.push('\n');
                }
                self.text.push_str(&"  ".repeat(depth));
                match self.lists.last_mut() {
                    Some(Some(number)) => {
                        self.text.push_str(&format!("{number}. "));
                        *number += 1;
                    }
                    _ => self.text.push_str("- "),
                }
            }
            Tag::Link { dest_url, .. } => {
                self.links += 1;
                self.in_link += 1;
                self.only_anchors &= dest_url.starts_with('#');
            }
            Tag::Image { .. } | Tag::MetadataBlock(_) => self.silent += 1,
            _ => (),
        }
    }

    fn end(&mut self, tag: TagEnd, range: Range<usize>) {
        match tag {
            TagEnd::Heading(_) if !self.nested() => {
                let heading = tidy(&std::mem::take(&mut self.text));
                self.name(heading);
            }
            TagEnd::HtmlBlock => {
                let html = std::mem::take(&mut self.html);
                if self.nested() {
                    let mut inner = Self::default();
                    inner.read_html(&html, 0..0);
                    for block in inner.blocks {
                        if !self.fresh_item() {
                            self.line();
                        }
                        self.write(&block.passage.text);
                    }
                } else {
                    self.read_html(&html, range);
                }
            }
            TagEnd::Paragraph if !self.nested() => {
                if self.outside || self.links == 0 {
                    self.finish(Kind::Paragraph, range);
                }
            }
            TagEnd::CodeBlock => {
                self.code = false;
                self.text.truncate(self.text.trim_end().len());
                if !self.nested() {
                    self.finish(Kind::Code, range);
                }
            }
            TagEnd::Table => {
                self.tables -= 1;
                if !self.nested() {
                    self.finish(Kind::List, range);
                }
            }
            TagEnd::List(_) => {
                self.lists.pop();
                let contents = self.links > 0 && self.only_anchors && !self.outside;
                if !self.nested() && !contents {
                    self.finish(Kind::List, range);
                }
            }
            TagEnd::Link => self.in_link -= 1,
            TagEnd::Image | TagEnd::MetadataBlock(_) => self.silent -= 1,
            _ => (),
        }
    }

    fn begin(&mut self, at: usize) {
        self.text.clear();
        self.from = at;
        self.links = 0;
        self.outside = false;
        self.only_anchors = true;
        self.hidden_tag = None;
    }

    fn name(&mut self, heading: String) {
        if heading.chars().any(char::is_alphanumeric) {
            self.headings.push(heading.clone());
            self.heading = Some(heading.replace('`', ""));
            self.section += 1;
        }
    }

    fn finish(&mut self, kind: Kind, range: Range<usize>) {
        let text = std::mem::take(&mut self.text);
        let text = if kind == Kind::Code {
            text.trim_matches('\n').trim_end().to_owned()
        } else {
            tidy(&text)
        };
        let address = text.starts_with("https://") && !text.contains(char::is_whitespace);
        if text.chars().any(char::is_alphanumeric) && !address {
            let range = self.from.min(range.start)..range.end;
            let key = self
                .keys
                .iter()
                .any(|key| key.start < range.end && range.start < key.end);
            self.blocks.push(Block {
                section: self.section,
                kind,
                passage: Passage {
                    heading: self.heading.clone(),
                    text,
                    key,
                },
            });
        }
    }

    fn indent(&self) -> String {
        "  ".repeat(self.lists.len())
    }

    fn line(&mut self) {
        if !self.text.is_empty() {
            self.text.push('\n');
            self.text.push_str(&self.indent());
        }
    }

    /// The marker of a list item is written, but nothing after it.
    fn fresh_item(&self) -> bool {
        let line = self.text.rsplit('\n').next().unwrap_or_default().trim();
        line.is_empty()
            || line == "-"
            || line
                .strip_suffix('.')
                .is_some_and(|number| number.bytes().all(|b| b.is_ascii_digit()))
    }

    fn write(&mut self, text: &str) {
        if self.silent > 0 || self.hidden_tag.is_some() {
            return;
        }
        self.outside |= self.in_link == 0 && text.chars().any(char::is_alphanumeric);
        self.text.push_str(text);
    }

    fn write_code(&mut self, text: &str) {
        self.outside = true;
        if self.nested() {
            let indent = format!("\n{}", self.indent());
            self.text.push_str(&text.replace('\n', &indent));
        } else {
            self.text.push_str(text);
        }
    }

    fn inline(&mut self, tag: &str) {
        let (name, closing) = tag_name(tag);
        match self.hidden_tag {
            Some(hidden) if closing && name == hidden => self.hidden_tag = None,
            Some(_) => (),
            None if name == "br" => self.line(),
            None => self.hidden_tag = unseen(&name).filter(|_| !closing && !tag.ends_with("/>")),
        }
    }

    fn read_html(&mut self, html: &str, range: Range<usize>) {
        self.begin(range.start);
        let mut rest = html;
        while let Some(at) = rest.find('<') {
            self.write(&entities(&rest[..at]));
            rest = &rest[at..];
            if let Some(comment) = rest.strip_prefix("<!--") {
                rest = comment.find("-->").map_or("", |end| &comment[end + 3..]);
                continue;
            }
            let after = rest[1..].chars().next();
            if !after.is_some_and(|c| c.is_ascii_alphabetic() || matches!(c, '/' | '!' | '?')) {
                self.write("<");
                rest = &rest[1..];
                continue;
            }
            let end = tag_end(rest);
            let (name, closing) = tag_name(&rest[..end]);
            rest = &rest[end..];
            if !closing && let Some(name) = unseen(&name) {
                let close = format!("</{name}");
                rest = rest
                    .to_ascii_lowercase()
                    .find(&close)
                    .map_or("", |at| &rest[at..]);
                continue;
            }
            match name.as_str() {
                "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "summary" => {
                    if closing {
                        let heading = tidy(&std::mem::take(&mut self.text));
                        self.name(heading);
                    } else {
                        self.end_html(&range);
                    }
                }
                "a" if closing => self.in_link = self.in_link.saturating_sub(1),
                "a" => {
                    self.links += 1;
                    self.in_link += 1;
                }
                "br" => self.write(" "),
                "li" if !closing => self.text.push_str("\n- "),
                "tr" if !closing => self.text.push('\n'),
                "td" | "th" if !closing && !self.text.trim_end_matches(' ').ends_with('\n') => {
                    self.text.push_str(" | ");
                }
                "p" | "div" | "table" | "ul" | "ol" | "details" | "blockquote" | "pre"
                | "section" | "dl" => self.end_html(&range),
                _ => (),
            }
        }
        self.write(&entities(rest));
        self.end_html(&range);
        self.in_link = 0;
    }

    fn end_html(&mut self, range: &Range<usize>) {
        if self.outside || self.links == 0 {
            // A line break in HTML is only a space. The marks for rows and list items are kept.
            self.finish(Kind::Paragraph, range.clone());
        }
        self.begin(range.start);
    }
}

fn unseen(name: &str) -> Option<&'static str> {
    ["script", "style", "svg", "template", "picture"]
        .into_iter()
        .find(|hidden| *hidden == name)
}

fn tag_name(tag: &str) -> (String, bool) {
    let inner = tag.trim_start_matches('<');
    let closing = inner.starts_with('/');
    let name = inner
        .trim_start_matches('/')
        .chars()
        .take_while(char::is_ascii_alphanumeric)
        .collect::<String>();
    (name.to_ascii_lowercase(), closing)
}

fn tag_end(tag: &str) -> usize {
    let mut quote = None;
    for (at, c) in tag.char_indices() {
        match (quote, c) {
            (Some(open), c) if c == open => quote = None,
            (None, '"' | '\'') => quote = Some(c),
            (None, '>') => return at + 1,
            _ => (),
        }
    }
    tag.len()
}

fn entities(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let known = rest[1..]
            .find(';')
            .filter(|end| (1..=8).contains(end))
            .and_then(|end| Some((entity(&rest[1..=end])?, end + 2)));
        let (c, used) = known.unwrap_or(('&', 1));
        out.push(c);
        rest = &rest[used..];
    }
    out.push_str(rest);
    out.replace('\n', " ")
}

fn entity(name: &str) -> Option<char> {
    if let Some(number) = name.strip_prefix('#') {
        let code = match number.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, 16),
            None => number.parse(),
        };
        return char::from_u32(code.ok()?);
    }
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => ' ',
        "middot" => '·',
        "bull" => '•',
        "mdash" => '—',
        "ndash" => '–',
        "hellip" => '…',
        "copy" => '©',
        _ => return None,
    })
}

/// One space between words. Lines and their indents stay, empty lines go.
fn tidy(text: &str) -> String {
    let mut lines = Vec::new();
    for line in text.split('\n') {
        let words = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if words.is_empty() || words == "-" {
            continue;
        }
        let indent = line.len() - line.trim_start_matches(' ').len();
        lines.push(format!(
            "{}{words}",
            " ".repeat(if lines.is_empty() { 0 } else { indent })
        ));
    }
    lines.join("\n")
}
