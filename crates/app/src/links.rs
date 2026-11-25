//! Opening a link from a post in your browser (SPEC §15). Only on a click,
//! after the page shows the real address and you say yes. The domain is
//! shown in punycode, so a lookalike like "аpple.com" can't pass as real.

use serde::Serialize;
use tauri::Url;

type Reply<T> = Result<T, String>;

/// Longer than any real link; a longer one is refused.
const MAX_LINK_CHARS: usize = 4096;

/// A link checked and written out plainly, for the page to ask about.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct LinkOut {
    /// The whole address, as it will be opened.
    pub url: String,
    /// Its domain, in punycode for names in other scripts.
    pub host: String,
}

/// A web link (http or https, with a domain), written out plainly. None
/// for anything else.
pub fn web_link(text: &str) -> Option<LinkOut> {
    if text.chars().count() > MAX_LINK_CHARS {
        return None;
    }
    let url = Url::parse(text.trim()).ok()?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    let host = url.host_str()?.to_string();
    Some(LinkOut {
        url: url.to_string(),
        host,
    })
}

/// What the page shows before asking "Open this link?".
#[tauri::command]
pub async fn check_link(url: String) -> Reply<LinkOut> {
    web_link(&url).ok_or_else(|| "Only web links (http or https) can be opened.".to_string())
}

/// Open a web link in your browser. The page asked you first.
#[tauri::command]
pub async fn open_link(url: String) -> Reply<()> {
    let link = web_link(&url).ok_or("Only web links (http or https) can be opened.")?;
    open::that_detached(&link.url).map_err(|e| format!("Your browser didn't open: {e}"))
}

#[cfg(test)]
mod tests {
    use super::web_link;

    #[test]
    fn only_web_links_pass() {
        assert!(web_link("https://example.com/a?b=1&c=2").is_some());
        assert!(web_link("http://example.com").is_some());
        for bad in [
            "javascript:alert(1)",
            "file:///etc/passwd",
            "data:text/html,hi",
            "mailto:a@b.c",
            "ftp://example.com",
            "https://",
            "example.com",
            "",
        ] {
            assert!(web_link(bad).is_none(), "{bad}");
        }
        let long = format!("https://example.com/{}", "a".repeat(5000));
        assert!(web_link(&long).is_none(), "too long");
    }

    #[test]
    fn lookalike_domains_show_in_punycode() {
        // The first letter is Cyrillic.
        let link = web_link("https://\u{0430}pple.com/login").unwrap();
        assert_eq!(link.host, "xn--pple-43d.com");
        assert_eq!(link.url, "https://xn--pple-43d.com/login");
        let plain = web_link("https://Example.COM/Path").unwrap();
        assert_eq!(plain.host, "example.com");
        assert_eq!(plain.url, "https://example.com/Path");
    }
}
