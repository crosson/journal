//! Markdown to safe HTML for the app (SPEC §8, §15.3). Raw HTML shows as
//! plain text, only http and https links work, and images become links so
//! nothing loads by itself. Checked images carry a safe hash marker for the
//! desktop app's explicit click-to-load path. Then ammonia cleans the result.

use std::collections::HashSet;

use ammonia::{Builder, Url, UrlRelative};
use pulldown_cmark::{CowStr, Event, LinkType, Options, Parser, Tag, TagEnd, html};

/// The only tags markdown may make here.
const TAGS: [&str; 22] = [
    "p",
    "br",
    "hr",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "em",
    "strong",
    "del",
    "code",
    "pre",
    "blockquote",
    "ul",
    "ol",
    "li",
    "a",
    "table",
    "thead",
    "tbody",
];

/// Table rows and cells, kept apart so the list above stays readable.
const TABLE_CELLS: [&str; 3] = ["tr", "th", "td"];

/// Turn a post or comment's words into HTML that is safe to show.
pub fn to_html(text: &str) -> String {
    to_html_with_mentions(text, 0)
}

/// The same, where the entry lists `mentions` people: each `@[n]` with
/// n from 1 to `mentions`, outside code, becomes an empty
/// `<span class="mention" data-mention="n">` for the page to fill with a
/// name and sigil (SPEC §12.1).
pub fn to_html_with_mentions(text: &str, mentions: usize) -> String {
    render(text, mentions, false)
}

/// The same for web pages, which can't ask before opening a link: each
/// link's real domain comes after it (SPEC §3).
pub fn to_web_html(text: &str, mentions: usize) -> String {
    render(text, mentions, true)
}

fn render(text: &str, mentions: usize, show_domains: bool) -> String {
    let options = Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TABLES;
    let mut links = LinkStack {
        show_domains,
        open: Vec::new(),
    };
    let events: Vec<Event<'_>> = Parser::new_ext(text, options)
        .flat_map(|event| links.make_safe(event))
        .collect();
    let events = mark_mentions(events, mentions);
    let mut raw = String::new();
    html::push_html(&mut raw, events.into_iter());
    clean(&raw)
}

/// The second layer: drop anything that is not on the lists above.
fn clean(raw: &str) -> String {
    let mut tags: HashSet<&str> = TAGS.into_iter().collect();
    tags.extend(TABLE_CELLS);
    Builder::empty()
        .tags(tags)
        .add_tag_attributes("a", ["href", "data-image-hash"])
        .add_tag_attributes("ol", ["start"])
        .add_tags(["span"])
        .add_tag_attributes("span", ["data-mention"])
        .add_allowed_classes("span", ["mention"])
        .url_schemes(HashSet::from(["http", "https"]))
        .url_relative(UrlRelative::Deny)
        .link_rel(Some("noopener noreferrer nofollow"))
        .clean(raw)
        .to_string()
}

/// Mark each `@[n]` in plain text. The parser may split text around `[`,
/// so runs of text are joined first. Code is left alone.
fn mark_mentions(events: Vec<Event<'_>>, mentions: usize) -> Vec<Event<'_>> {
    if mentions == 0 {
        return events;
    }
    let mut out = Vec::new();
    let mut text = String::new();
    let mut in_code = false;
    for event in events {
        if let Event::Text(part) = &event
            && !in_code
        {
            text.push_str(part);
            continue;
        }
        push_marked(&text, mentions, &mut out);
        text.clear();
        match &event {
            Event::Start(Tag::CodeBlock(_)) => in_code = true,
            Event::End(TagEnd::CodeBlock) => in_code = false,
            _ => {}
        }
        out.push(event);
    }
    push_marked(&text, mentions, &mut out);
    out
}

/// `text` as text events, with a marker for each `@[n]` in range.
fn push_marked(text: &str, mentions: usize, out: &mut Vec<Event<'_>>) {
    let mut rest = text;
    while let Some(at) = rest.find("@[") {
        let after = &rest[at + 2..];
        let digits = after.chars().take_while(char::is_ascii_digit).count();
        let n: usize = after[..digits].parse().unwrap_or(0);
        let closed = after[digits..].starts_with(']');
        if digits == 0 || digits > 2 || !closed || n == 0 || n > mentions {
            out.push(Event::Text(CowStr::from(rest[..at + 2].to_string())));
            rest = after;
            continue;
        }
        if at > 0 {
            out.push(Event::Text(CowStr::from(rest[..at].to_string())));
        }
        let marker = format!("<span class=\"mention\" data-mention=\"{n}\"></span>");
        out.push(Event::InlineHtml(CowStr::from(marker)));
        rest = &after[digits + 1..];
    }
    if !rest.is_empty() {
        out.push(Event::Text(CowStr::from(rest.to_string())));
    }
}

/// What became of an open link or image.
enum Opened {
    AsText,
    AsLink { domain: Option<String> },
    CheckedImageLink { domain: Option<String> },
}

/// Remembers each open link or image, the innermost last.
struct LinkStack {
    show_domains: bool,
    open: Vec<Opened>,
}

impl LinkStack {
    /// One event in, the safe events to use in its place out.
    fn make_safe<'a>(&mut self, event: Event<'a>) -> Vec<Event<'a>> {
        match event {
            Event::Start(Tag::Link { dest_url, .. }) => self.open(dest_url, None),
            Event::Start(Tag::Image {
                dest_url, title, ..
            }) => match image_hash(&title) {
                Some(hash) => self.open_checked_image(dest_url, hash),
                None => self.open(dest_url, Some("Image: ")),
            },
            Event::End(TagEnd::Link | TagEnd::Image) => self.close(),
            // Raw HTML is shown as the text it is (SPEC §8).
            Event::Html(text) | Event::InlineHtml(text) => as_text(text),
            Event::Start(Tag::HtmlBlock) => vec![Event::Start(Tag::Paragraph)],
            Event::End(TagEnd::HtmlBlock) => vec![Event::End(TagEnd::Paragraph)],
            // A forum reader expects a new line where the writer made one.
            Event::SoftBreak => vec![Event::HardBreak],
            other => vec![other],
        }
    }

    /// Start a plain link for http and https; anything else is just text.
    /// An image becomes a link with a label, so it never loads by itself.
    fn open<'a>(&mut self, dest: CowStr<'a>, label: Option<&'static str>) -> Vec<Event<'a>> {
        // A link inside a link is not allowed, so an inner one is text.
        let inside_link = self.open.iter().any(|opened| {
            matches!(
                opened,
                Opened::AsLink { .. } | Opened::CheckedImageLink { .. }
            )
        });
        let domain = if self.show_domains {
            web_domain(&dest)
        } else {
            None
        };
        let lacks_domain = self.show_domains && domain.is_none();
        let safe = is_web_link(&dest) && !inside_link && !lacks_domain;
        self.open.push(match safe {
            true => Opened::AsLink { domain },
            false => Opened::AsText,
        });
        let mut events = Vec::new();
        if safe {
            events.push(Event::Start(Tag::Link {
                link_type: LinkType::Inline,
                dest_url: dest,
                title: CowStr::Borrowed(""),
                id: CowStr::Borrowed(""),
            }));
        }
        if let Some(label) = label {
            events.push(Event::Text(CowStr::Borrowed(label)));
        }
        events
    }

    fn open_checked_image<'a>(&mut self, dest: CowStr<'a>, hash: &str) -> Vec<Event<'a>> {
        let inside_link = self
            .open
            .iter()
            .any(|o| matches!(o, Opened::AsLink { .. } | Opened::CheckedImageLink { .. }));
        let domain = if self.show_domains {
            web_domain(&dest)
        } else {
            None
        };
        let is_https = dest
            .get(..8)
            .is_some_and(|scheme| scheme.eq_ignore_ascii_case("https://"));
        if !is_https && !inside_link {
            return self.open(dest, Some("Image: "));
        }
        let safe = is_https && !inside_link && (!self.show_domains || domain.is_some());
        if !safe {
            self.open.push(Opened::AsText);
            return vec![Event::Text(CowStr::Borrowed("Image: "))];
        }
        self.open.push(Opened::CheckedImageLink { domain });
        let href = escape_attribute(&dest);
        let marker = format!("<a href=\"{href}\" data-image-hash=\"{hash}\">");
        vec![
            Event::InlineHtml(CowStr::from(marker)),
            Event::Text(CowStr::Borrowed("Image: ")),
        ]
    }

    fn close<'a>(&mut self) -> Vec<Event<'a>> {
        let Some(opened) = self.open.pop() else {
            return Vec::new();
        };
        match opened {
            Opened::AsLink { domain } => {
                let mut events = vec![Event::End(TagEnd::Link)];
                if let Some(domain) = domain {
                    events.push(Event::Text(CowStr::from(format!(" ({domain})"))));
                }
                events
            }
            Opened::CheckedImageLink { domain } => {
                let mut events = vec![Event::InlineHtml(CowStr::Borrowed("</a>"))];
                if let Some(domain) = domain {
                    events.push(Event::Text(CowStr::from(format!(" ({domain})"))));
                }
                events
            }
            Opened::AsText => Vec::new(),
        }
    }
}

fn image_hash(title: &str) -> Option<&str> {
    let hash = title.strip_prefix("jrnl-image:blake3:")?;
    (hash.len() == 64
        && hash
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)))
    .then_some(hash)
}

fn escape_attribute(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Raw HTML as plain text, keeping its line breaks.
fn as_text(text: CowStr<'_>) -> Vec<Event<'_>> {
    match text.strip_suffix('\n') {
        Some(line) => vec![
            Event::Text(CowStr::from(line.to_string())),
            Event::HardBreak,
        ],
        None => vec![Event::Text(text)],
    }
}

/// A web link's domain, in punycode for names in other scripts.
fn web_domain(dest: &str) -> Option<String> {
    let url = Url::parse(dest.trim()).ok()?;
    url.host_str().map(str::to_string)
}

fn is_web_link(dest: &str) -> bool {
    let lower = dest.trim().to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://")
}
