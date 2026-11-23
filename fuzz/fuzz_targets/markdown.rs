#![no_main]

use journal_daemon::markdown::to_html;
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
    // Text `<` is always escaped, so each `<` here opens a real tag.
    for part in to_html(text).split('<').skip(1) {
        let tag = part.split('>').next().unwrap_or("").trim_start_matches('/');
        let name = tag.split(' ').next().unwrap_or("");
        assert!(TAGS.contains(&name), "tag {tag:?}");
        if let Some((_, href)) = tag.split_once("href=\"") {
            let href = href.to_ascii_lowercase();
            assert!(
                href.starts_with("http://") || href.starts_with("https://"),
                "{tag:?}"
            );
        }
    }
});
