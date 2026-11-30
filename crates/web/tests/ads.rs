// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Ads: off by default, and always in a locked box (SPEC §3).

mod support;

use journal_daemon::hex::id_to_hex;
use journal_web::ads::Ads;
use journal_web::look::{LookError, LookFiles};
use support::{ask, has_status, home, new_journal, shown, site, site_with_ads};

const BOX: &str = "sandbox=\"allow-scripts allow-popups allow-popups-to-escape-sandbox\"";
const PAGE_CSP: &str = "default-src 'none'; style-src 'self'; base-uri 'none'; \
                        form-action 'self'; frame-ancestors 'none'";
const OPENER: &str = "cross-origin-opener-policy: same-origin\r\n";

fn all_three() -> Ads {
    Ads {
        top: "<script>top_ad()</script>".to_string(),
        side: "<b>side ad</b>".to_string(),
        bottom: "<b>bottom ad</b>".to_string(),
    }
}

/// The Content-Security-Policy of an answer. There must be just one.
fn csp(answer: &str) -> &str {
    let mut found = answer
        .lines()
        .filter_map(|l| l.strip_prefix("content-security-policy: "));
    let one = found.next().unwrap();
    assert_eq!(found.next(), None);
    one
}

#[tokio::test]
async fn off_by_default() {
    let site = site("", Vec::new());
    let front = ask(&site, "GET /").await;
    assert!(!front.contains("<iframe") && !front.contains("class=\"ad"));
    assert_eq!(csp(&front), PAGE_CSP);
    assert!(has_status(&ask(&site, "GET /ad/top").await, 404));
}

#[tokio::test]
async fn each_slot_is_boxed_labeled_and_away_from_the_posts() {
    let site = site_with_ads("/f", Vec::new(), all_three());
    let front = ask(&site, "GET /f/").await;
    assert_eq!(front.matches("<iframe").count(), 3);
    assert_eq!(front.matches(BOX).count(), 3);
    assert_eq!(front.matches("referrerpolicy=\"no-referrer\"").count(), 3);
    assert_eq!(front.matches("<span class=\"quiet\">Ad</span>").count(), 3);
    let at = |text: &str| front.find(text).unwrap();
    assert!(at("/f/ad/top\"") < at("<main>"));
    assert!(at("</main>") < at("/f/ad/side\"") && at("/f/ad/side\"") < at("/f/ad/bottom\""));
    // The ad itself is never part of the page.
    assert!(!front.contains("top_ad()") && !front.contains("<b>side ad"));
}

#[tokio::test]
async fn a_page_with_ads_stays_strict() {
    let site = site_with_ads("", Vec::new(), all_three());
    for request in ["GET /", "GET /nope", "GET /style.css", "GET /ad/nope"] {
        let answer = ask(&site, request).await;
        assert_eq!(csp(&answer), format!("{PAGE_CSP}; frame-src 'self'"));
        assert!(answer.contains(OPENER), "{request}");
    }
}

#[tokio::test]
async fn a_boxed_ad_is_as_locked_on_its_own() {
    let site = site_with_ads("/f", Vec::new(), all_three());
    for (slot, words) in [
        ("top", "<script>top_ad()</script>"),
        ("side", "<b>side ad</b>"),
        ("bottom", "<b>bottom ad</b>"),
    ] {
        let answer = ask(&site, &format!("GET /f/ad/{slot}")).await;
        assert!(has_status(&answer, 200) && answer.contains(words));
        let rules = csp(&answer);
        let sandbox = "sandbox allow-scripts allow-popups allow-popups-to-escape-sandbox; ";
        assert!(rules.starts_with(sandbox), "{rules}");
        assert!(rules.ends_with("frame-ancestors 'self'"));
        assert!(!rules.contains("same-origin") && !rules.contains("navigation"));
        for always in [
            "cache-control: no-store",
            "referrer-policy: no-referrer",
            "x-content-type-options: nosniff",
            "x-robots-tag: noindex",
        ] {
            assert!(answer.contains(always), "{always}");
        }
        // Browsers refuse a sandboxed page that has this.
        assert!(!answer.contains("cross-origin-opener-policy"));
    }
}

#[tokio::test]
async fn one_slot_can_be_on_alone_and_blank_is_off() {
    let ads = Ads {
        side: "<b>side ad</b>".to_string(),
        bottom: " \n".to_string(),
        ..Ads::default()
    };
    let site = site_with_ads("", Vec::new(), ads);
    let front = ask(&site, "GET /").await;
    assert_eq!(front.matches("<iframe").count(), 1);
    assert!(front.contains("src=\"/ad/side\""));
    for off in ["top", "bottom", "middle"] {
        assert!(has_status(
            &ask(&site, &format!("GET /ad/{off}")).await,
            404
        ));
    }
}

/// The box is the same on every page, so it can't tell which one it is on.
#[tokio::test]
async fn the_box_says_nothing_about_the_page() {
    let dir = tempfile::tempdir().unwrap();
    let home = home(dir.path());
    let open = new_journal(&home, "Club", "Small drones.");
    let id = id_to_hex(&open.store.id());
    let journals = vec![shown(&home, "Club", open)];
    let site = site_with_ads("", journals, all_three());
    let boxes = |answer: &str| -> Vec<String> {
        let found = answer.lines().filter(|l| l.contains("<iframe"));
        found.map(str::to_string).collect()
    };
    let front = ask(&site, "GET /").await;
    for request in [
        format!("GET /j/{id}"),
        format!("GET /j/{id}/search?q=secret"),
    ] {
        let answer = ask(&site, &request).await;
        assert!(has_status(&answer, 200));
        assert_eq!(boxes(&answer).len(), 3);
        assert_eq!(boxes(&answer), boxes(&front), "{request}");
    }
}

#[test]
fn ads_come_from_the_files_set() {
    let dir = tempfile::tempdir().unwrap();
    let file = |name: &str| {
        let path = dir.path().join(name);
        std::fs::write(&path, name).unwrap();
        Some(path)
    };
    let mut files = LookFiles {
        ad_top: file("t"),
        ad_side: file("s"),
        ad_bottom: file("b"),
        ..LookFiles::default()
    };
    let ads = Ads::load(&files).unwrap();
    assert_eq!([ads.top, ads.side, ads.bottom], ["t", "s", "b"]);
    let gone = dir.path().join("gone");
    files.ad_side = Some(gone.clone());
    assert_eq!(Ads::load(&files), Err(LookError::NoFile(gone)));
}
