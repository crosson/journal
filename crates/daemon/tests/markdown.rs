//! Markdown to safe HTML (SPEC §8, §15.3). Fixed inputs and the exact
//! HTML they must give, then a sweep of nasty inputs.

use journal_daemon::markdown::{to_html, to_html_with_mentions, to_web_html};

const REL: &str = "rel=\"noopener noreferrer nofollow\"";

fn check(input: &str, want: &str) {
    assert_eq!(to_html(input), want, "input: {input:?}");
}

#[test]
fn plain_markdown_works() {
    check(
        "Hello **world** and *you*",
        "<p>Hello <strong>world</strong> and <em>you</em></p>\n",
    );
    check(
        "~~gone~~ `code`",
        "<p><del>gone</del> <code>code</code></p>\n",
    );
    check("> quoted", "<blockquote>\n<p>quoted</p>\n</blockquote>\n");
    check(
        "1. one\n2. two\n\n3) three\n",
        "<ol>\n<li>one</li>\n<li>two</li>\n</ol>\n<ol start=\"3\">\n<li>three</li>\n</ol>\n",
    );
}

#[test]
fn a_new_line_stays_a_new_line() {
    check("one\ntwo", "<p>one<br>\ntwo</p>\n");
}

#[test]
fn raw_html_shows_as_text() {
    check(
        "<script>alert(1)</script>",
        "<p>&lt;script&gt;alert(1)&lt;/script&gt;</p>\n",
    );
    check(
        "a <b onclick=x>bold</b> c",
        "<p>a &lt;b onclick=x&gt;bold&lt;/b&gt; c</p>\n",
    );
    check(
        "<div>\n*hi*\n</div>",
        "<p>&lt;div&gt;<br>\n*hi*<br>\n&lt;/div&gt;</p>\n",
    );
}

#[test]
fn code_blocks_drop_the_language_class() {
    check(
        "```html\n<b>x</b>\n```",
        "<pre><code>&lt;b&gt;x&lt;/b&gt;\n</code></pre>\n",
    );
}

#[test]
fn web_links_work_and_drop_their_title() {
    check(
        "[ok](https://example.com \"title\")",
        &format!("<p><a href=\"https://example.com\" {REL}>ok</a></p>\n"),
    );
    check(
        "<https://example.com>",
        &format!("<p><a href=\"https://example.com\" {REL}>https://example.com</a></p>\n"),
    );
}

#[test]
fn other_links_are_only_text() {
    check("[click](javascript:alert(1))", "<p>click</p>\n");
    check("<javascript:alert(1)>", "<p>javascript:alert(1)</p>\n");
    check("[file](file:///etc/passwd)", "<p>file</p>\n");
    check("[rel](/etc/passwd)", "<p>rel</p>\n");
    check("[mail](mailto:a@b.c)", "<p>mail</p>\n");
}

#[test]
fn images_become_links_and_never_load() {
    check(
        "![cat](https://i.imgur.com/cat.png)",
        &format!("<p><a href=\"https://i.imgur.com/cat.png\" {REL}>Image: cat</a></p>\n"),
    );
    check("![x](data:image/png;base64,AAAA)", "<p>Image: x</p>\n");
}

#[test]
fn checked_images_keep_only_a_valid_digest_marker() {
    let hash = "a".repeat(64);
    let html = to_html(&format!(
        "![cat](https://i.imgur.com/cat.png \"jrnl-image:blake3:{hash}\")"
    ));
    assert!(
        html.contains(&format!("data-image-hash=\"{hash}\"")),
        "{html}"
    );
    assert!(html.contains("Image: cat"), "{html}");
    assert!(!html.contains("jrnl-image:"), "{html}");
    let bad = to_html("![cat](https://i.imgur.com/cat.png \"jrnl-image:blake3:BAD\")");
    assert!(!bad.contains("data-image-hash"), "{bad}");
    let insecure = to_html(&format!(
        "![cat](http://i.imgur.com/cat.png \"jrnl-image:blake3:{hash}\")"
    ));
    assert!(!insecure.contains("data-image-hash"), "{insecure}");
    assert!(
        insecure.contains("href=\"http://i.imgur.com/cat.png\""),
        "{insecure}"
    );
}

#[test]
fn links_inside_checked_image_alt_text_stay_plain_text() {
    let hash = "a".repeat(64);
    let html = to_html(&format!(
        "![ [click](https://evil.example) ](https://images.example/cat.png \"jrnl-image:blake3:{hash}\")"
    ));
    assert_eq!(html.matches("<a ").count(), 1, "{html}");
    assert!(!html.contains("evil.example"), "{html}");
}

#[test]
fn a_link_inside_a_link_is_text() {
    check(
        "[![img](https://a.com/b.png)](https://c.com)",
        &format!("<p><a href=\"https://c.com\" {REL}>Image: img</a></p>\n"),
    );
}

#[test]
fn tables_keep_no_style() {
    check(
        "| a | b |\n|:-|-:|\n| 1 | 2 |",
        "<table><thead><tr><th>a</th><th>b</th></tr></thead><tbody>\n\
         <tr><td>1</td><td>2</td></tr>\n</tbody></table>\n",
    );
}

/// Inputs that try to sneak in something active. None may get through.
const NASTY: [&str; 16] = [
    "<img src=x onerror=alert(1)>",
    "<iframe src=https://evil.com></iframe>",
    "<svg><script>alert(1)</script></svg>",
    "<math><mi xlink:href=\"javascript:alert(1)\">x</mi></math>",
    "[x](  javascript:alert(1))",
    "[x](JaVaScRiPt:alert(1))",
    "[x](java\tscript:alert(1))",
    "[x](&#106;avascript:alert(1))",
    "[x](https://a.com/\"onmouseover=\"alert(1))",
    "![x](https://a.com/x.png\" onerror=\"alert(1))",
    "<a href=\"javascript:alert(1)\">x</a>",
    "<style>body{display:none}</style>",
    "<p style=\"background:url(https://evil.com)\">x</p>",
    "<!-- <script>alert(1)</script> -->",
    "<form action=https://evil.com><input name=x></form>",
    "[x]: javascript:alert(1)\n\n[go][x]",
];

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

/// The real tags in the output, as (name, [(attribute, value)]). Escaped
/// text like `&lt;b&gt;` has no `<`, so it never counts as a tag.
fn tags(html: &str) -> Vec<(String, Vec<(String, String)>)> {
    let mut found = Vec::new();
    for part in html.split('<').skip(1) {
        let inside = part.split('>').next().unwrap_or("");
        let inside = inside.trim_start_matches('/');
        let (name, mut rest) = inside.split_once(' ').unwrap_or((inside, ""));
        let mut attributes = Vec::new();
        while let Some((key, after)) = rest.split_once("=\"") {
            let (value, after) = after.split_once('"').unwrap_or((after, ""));
            attributes.push((key.trim().to_string(), value.to_string()));
            rest = after;
        }
        found.push((name.to_string(), attributes));
    }
    found
}

#[test]
fn only_listed_tags_and_attributes_get_through() {
    for input in NASTY {
        let out = to_html(input);
        for (name, attributes) in tags(&out) {
            assert!(
                TAGS.contains(&name.as_str()),
                "tag {name} for {input:?}: {out}"
            );
            for (key, value) in attributes {
                let ok = match key.as_str() {
                    "href" => value.starts_with("https://") || value.starts_with("http://"),
                    "rel" => value == "noopener noreferrer nofollow",
                    "start" => value.chars().all(|c| c.is_ascii_digit()),
                    _ => false,
                };
                assert!(ok, "{key}={value:?} for {input:?}: {out}");
            }
        }
    }
}

fn marker(n: usize) -> String {
    format!("<span class=\"mention\" data-mention=\"{n}\"></span>")
}

fn check_mentions(input: &str, mentions: usize, want: &str) {
    assert_eq!(
        to_html_with_mentions(input, mentions),
        want,
        "input: {input:?}"
    );
}

#[test]
fn mention_placeholders_become_markers() {
    let (one, two) = (marker(1), marker(2));
    check_mentions(
        "thanks @[1], ask @[2]",
        2,
        &format!("<p>thanks {one}, ask {two}</p>\n"),
    );
    check_mentions("**@[1]**", 1, &format!("<p><strong>{one}</strong></p>\n"));
    check_mentions("@[1]@[1]", 1, &format!("<p>{one}{one}</p>\n"));
}

#[test]
fn mention_placeholders_out_of_range_or_in_code_stay_text() {
    check_mentions("ask @[3]", 2, "<p>ask @[3]</p>\n");
    check_mentions("ask @[0]", 2, "<p>ask @[0]</p>\n");
    check_mentions("ask @[x] and @[", 2, "<p>ask @[x] and @[</p>\n");
    check_mentions("`@[1]`", 2, "<p><code>@[1]</code></p>\n");
    check_mentions("```\n@[1]\n```\n", 2, "<pre><code>@[1]\n</code></pre>\n");
    check_mentions("no list @[1]", 0, "<p>no list @[1]</p>\n");
    check("plain to_html @[1]", "<p>plain to_html @[1]</p>\n");
}

#[test]
fn a_hand_made_mention_span_is_only_text() {
    let out = to_html_with_mentions("<span class=\"mention\" data-mention=\"1\"></span>", 1);
    assert!(!out.contains("<span"), "{out}");
    for input in NASTY {
        let out = to_html_with_mentions(&format!("{input} @[1]"), 1);
        assert_eq!(out.matches("<span").count(), 1, "{input:?}: {out}");
        assert!(out.contains(&marker(1)), "{input:?}: {out}");
    }
}

fn check_web(input: &str, want: &str) {
    assert_eq!(to_web_html(input, 0), want, "input: {input:?}");
}

#[test]
fn web_links_show_their_real_domain() {
    check_web(
        "[google.com](https://evil.example/x)",
        &format!("<p><a href=\"https://evil.example/x\" {REL}>google.com</a> (evil.example)</p>\n"),
    );
    check_web(
        "![cat](http://pics.example/c.png)!",
        &format!(
            "<p><a href=\"http://pics.example/c.png\" {REL}>Image: cat</a> (pics.example)!</p>\n"
        ),
    );
    // A name before "@" is not the domain. The first letter here is Cyrillic.
    let tricky = to_web_html("[a](https://google.com@evil.example/)", 0);
    assert!(tricky.ends_with("</a> (evil.example)</p>\n"), "{tricky}");
    let lookalike = to_web_html("[a](https://\u{0430}pple.com/)", 0);
    assert!(
        lookalike.ends_with("</a> (xn--pple-43d.com)</p>\n"),
        "{lookalike}"
    );
}

#[test]
fn web_links_with_no_domain_are_text() {
    check_web("[a](https://)", "<p>a</p>\n");
    check_web("[a](javascript:alert(1))", "<p>a</p>\n");
}

#[test]
fn the_app_shows_links_as_before() {
    check(
        "[a](https://evil.example/)",
        &format!("<p><a href=\"https://evil.example/\" {REL}>a</a></p>\n"),
    );
}
