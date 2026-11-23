//! The window may show only the app's own pages. A link in a post must
//! never turn the window into a web page (SPEC §8, §15).

use tauri::Url;

/// True for the app's own pages: `tauri://localhost` on Linux and macOS,
/// `http(s)://tauri.localhost` on Windows.
pub fn stays_in_app(url: &Url) -> bool {
    match url.scheme() {
        "tauri" => url.host_str() == Some("localhost"),
        "http" | "https" => url.host_str() == Some("tauri.localhost"),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::stays_in_app;
    use tauri::Url;

    fn check(text: &str) -> bool {
        match Url::parse(text) {
            Ok(url) => stays_in_app(&url),
            Err(_) => false,
        }
    }

    #[test]
    fn only_app_pages_are_allowed() {
        assert!(check("tauri://localhost/index.html"));
        assert!(check("http://tauri.localhost/index.html"));
        assert!(check("https://tauri.localhost/"));
        for outside in [
            "https://example.com/",
            "http://localhost/",
            "https://tauri.localhost.evil.com/",
            "https://evil.com/?tauri.localhost",
            "tauri://evil/",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "data:text/html,<b>x</b>",
            "about:blank",
        ] {
            assert!(!check(outside), "{outside}");
        }
    }
}
