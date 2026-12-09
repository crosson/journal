#![no_main]
#![forbid(unsafe_code)]

use journal_daemon::markdown::{to_html, to_html_with_mentions};
use libfuzzer_sys::fuzz_target;

const TAGS: [&str; 25] = [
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
    "tr",
    "th",
    "td",
];

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    check(&to_html(text), false);
    check(&to_html_with_mentions(text, 10), true);
});

/// Text `<` is always escaped, so each `<` here opens a real tag.
fn check(html: &str, mentions: bool) {
    for part in html.split('<').skip(1) {
        let tag = part.split('>').next().unwrap_or("").trim_start_matches('/');
        let name = tag.split(' ').next().unwrap_or("");
        if mentions && name == "span" {
            let ok = tag == "span"
                || (tag.starts_with("span class=\"mention\" data-mention=\"")
                    && tag.ends_with('"'));
            assert!(ok, "span {tag:?}");
            continue;
        }
        assert!(TAGS.contains(&name), "tag {tag:?}");
        if let Some((_, href)) = tag.split_once("href=\"") {
            let href = href.to_ascii_lowercase();
            assert!(
                href.starts_with("http://") || href.starts_with("https://"),
                "{tag:?}"
            );
        }
    }
}
