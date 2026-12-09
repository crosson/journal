#![no_main]
#![forbid(unsafe_code)]

use journal_web::settings::{Settings, Writing};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    if let Ok(settings) = Settings::from_text(text, |_| None) {
        check(&settings);
        check_numbers(text);
    }
});

/// Number settings we accept are written in digits only, so `+80` is refused.
fn check_numbers(text: &str) {
    for line in text.lines().map(str::trim) {
        if line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        if ["port", "connections", "connections_each"].contains(&key.trim()) {
            let value = value.trim();
            assert!(value.bytes().all(|b| b.is_ascii_digit()), "{value:?}");
        }
    }
}

/// What the rest of the gateway counts on, for any settings we accept.
fn check(settings: &Settings) {
    let plain = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    if !settings.path.is_empty() {
        let rest = settings.path.strip_prefix('/').unwrap_or("");
        assert!(
            rest.split('/')
                .all(|p| !p.is_empty() && p.chars().all(plain))
        );
    }
    let public = &settings.public;
    if !public.is_empty() {
        let host = public
            .strip_prefix("https://")
            .or_else(|| public.strip_prefix("http://"))
            .unwrap_or("");
        let ok = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || ".-:[]".contains(c);
        assert!(!host.is_empty() && host.chars().all(ok), "{public:?}");
    }
    if settings.writing != Writing::Off {
        assert!(settings.path.is_empty());
        let local = ["http://localhost", "http://127.0.0.1", "http://[::1]"];
        let secure = public.starts_with("https://")
            || local.iter().any(|own| {
                public
                    .strip_prefix(own)
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with(':'))
            });
        assert!(secure, "{public:?}");
    }
    assert!(settings.journals.iter().all(|link| link.secret.is_none()));
    assert!((1..=100_000).contains(&settings.connections));
    assert!(settings.connections_each <= 100_000);
}
