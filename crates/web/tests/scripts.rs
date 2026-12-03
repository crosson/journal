// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Our script files: served only while writing is on, and the copied
//! noble files are exactly the pinned ones.

mod support;

use journal_core::Id;
use journal_daemon::hex::id_to_hex;
use journal_web::pages::scripts::FILES;
use support::writer::*;
use support::*;

/// BLAKE3 of each copied file, as an ID. Change only when updating them.
const PINNED: [(&str, &str); 7] = [
    (
        "noble/blake3.js",
        "01f72d8e292bd3c0577e403751626f311ea255b62fc19fda08feb09654265160c3",
    ),
    (
        "noble/blake2.js",
        "0128041d68adf5e7f27d3240d7875bc7ce828d81cd87dec4b70a9ecd66852bc7d8",
    ),
    (
        "noble/_blake.js",
        "01b3c007eb409be24936a8f4f3c2b022c83fac79ee98eab3ca61d17a706304c48e",
    ),
    (
        "noble/_md.js",
        "01d0fedf61cb69f7a7cd5a1ee6ece06b3efe98087952bd87b9988aa110dfa0598d",
    ),
    (
        "noble/_u64.js",
        "013e740fd442ca5fa0840914f0150e4a0c120578df457f035e3908c0981dd157d6",
    ),
    (
        "noble/utils.js",
        "017f670108afa3f82270e8552d089c02c1dc138c4c373e9c846e88d57fa757aecb",
    ),
    (
        "noble/sha2.js",
        "01df95795ef6bfeccb7d5b2e5297122cc2cabacad4eb95b47ef6640ffcf599ac05",
    ),
];

#[test]
fn the_noble_files_are_the_pinned_ones() {
    let mut wrong = Vec::new();
    for (name, hash) in PINNED {
        let (_, text) = FILES.iter().find(|(file, _)| *file == name).unwrap();
        let found = id_to_hex(&Id::hash_of(text.as_bytes()));
        if found != hash {
            wrong.push(format!("(\"{name}\", \"{found}\"),"));
        }
    }
    assert!(wrong.is_empty(), "changed:\n{}", wrong.join("\n"));
}

#[tokio::test]
async fn script_files_are_served_only_while_writing_is_on() {
    let setup = setup();
    let site = writing_site(&setup);
    for path in ["/js/keys.js", "/js/noble/blake3.js", "/js/words.js"] {
        let answer = ask(&site, &format!("GET {path}")).await;
        assert!(has_status(&answer, 200), "{path}: {answer}");
        assert!(answer.contains("text/javascript"), "{path}");
    }
    let words = ask(&site, "GET /js/words.js").await;
    assert!(body(&words).contains("export const WORDS = [\"abandon\",\"ability\","));
    assert_eq!(body(&words).matches(',').count(), 2047);
    for path in [
        "/js/nothing.js",
        "/js/noble/index.js",
        "/js/noble/../keys.js",
        "/js/web.js",
    ] {
        let answer = ask(&site, &format!("GET {path}")).await;
        assert!(has_status(&answer, 404), "{path}: {answer}");
    }

    // The server's tasks may still hold the first site, so use a new journal.
    let other = support::writer::setup();
    let reading = new_site(&other, |site| {
        site.writing = journal_web::settings::Writing::Off
    });
    let answer = ask(&reading, "GET /js/keys.js").await;
    assert!(has_status(&answer, 404), "{answer}");
}

#[test]
fn the_words_file_is_the_apps_word_list() {
    let (_, text) = FILES.iter().find(|(file, _)| *file == "words.js").unwrap();
    let wanted = journal_web::pages::scripts::words_js();
    if *text != wanted {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/src/js/words.js.new");
        std::fs::write(path, &wanted).unwrap();
        panic!("words.js is out of date; the right text is in {path}");
    }
}
