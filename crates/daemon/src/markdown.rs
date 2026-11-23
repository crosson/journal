//! Markdown to safe HTML for the app (SPEC §8, §15.3). Raw HTML shows as
//! plain text, only http and https links work, and images become links so
//! nothing loads by itself. Then ammonia cleans the result again.

use std::collections::HashSet;

use ammonia::{Builder, UrlRelative};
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
    let options = Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TABLES;
    let mut links = LinkStack::default();
    let events = Parser::new_ext(text, options).flat_map(|event| links.make_safe(event));
    let mut raw = String::new();
    html::push_html(&mut raw, events);
    clean(&raw)
}

/// The second layer: drop anything that is not on the lists above.
fn clean(raw: &str) -> String {
    let mut tags: HashSet<&str> = TAGS.into_iter().collect();
    tags.extend(TABLE_CELLS);
    Builder::empty()
        .tags(tags)
        .add_tag_attributes("a", ["href"])
        .add_tag_attributes("ol", ["start"])
        .url_schemes(HashSet::from(["http", "https"]))
        .url_relative(UrlRelative::Deny)
        .link_rel(Some("noopener noreferrer nofollow"))
        .clean(raw)
        .to_string()
}

/// Remembers, for each open link or image, whether we kept it as a link.
#[derive(Default)]
struct LinkStack {
    kept: Vec<bool>,
}

impl LinkStack {
    /// One event in, the safe events to use in its place out.
    fn make_safe<'a>(&mut self, event: Event<'a>) -> Vec<Event<'a>> {
        match event {
            Event::Start(Tag::Link { dest_url, .. }) => self.open(dest_url, None),
            Event::Start(Tag::Image { dest_url, .. }) => self.open(dest_url, Some("Image: ")),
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
        let inside_link = self.kept.contains(&true);
        let safe = is_web_link(&dest) && !inside_link;
        self.kept.push(safe);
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

    fn close<'a>(&mut self) -> Vec<Event<'a>> {
        match self.kept.pop() {
            Some(true) => vec![Event::End(TagEnd::Link)],
            _ => Vec::new(),
        }
    }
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

fn is_web_link(dest: &str) -> bool {
    let lower = dest.trim().to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://")
}
