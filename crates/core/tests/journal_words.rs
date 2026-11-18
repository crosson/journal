// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use journal_core::cbor::Value;
use journal_core::journal::{JournalFacts, KnobChanges, PostRights, check_journal_words};
use journal_core::registry::{journal_words_key as jw, topic_words_key as tw};
use journal_core::{Body, EntryError, Id, JournalError, TextError};

fn body(pairs: Vec<(u64, Value)>) -> Body {
    Body {
        nonce: [5; 16],
        content: Value::Map(
            pairs
                .into_iter()
                .map(|(k, v)| (Value::Uint(k), v))
                .collect(),
        ),
    }
}

fn text(s: &str) -> Value {
    Value::Text(s.to_string())
}

fn genesis() -> JournalFacts {
    JournalFacts::Genesis {
        admins: vec![Id::hash_of(b"founder")],
        knobs: journal_core::journal::Knobs {
            protocol: 1,
            visibility: journal_core::journal::Visibility::Public,
            admission: journal_core::journal::Admission::Invite,
            invite_quota: 5,
            probation_posts: 3,
            probation_approval: true,
            post_max_bytes: 32 * 1024,
            archive_warn_bytes: 1,
        },
        parent: None,
    }
}

fn knob_change() -> JournalFacts {
    JournalFacts::Knobs(KnobChanges {
        invite_quota: Some(9),
        ..KnobChanges::default()
    })
}

fn topic() -> JournalFacts {
    JournalFacts::TopicCreate {
        post_rights: PostRights::Members,
    }
}

fn topic_update(archived: Option<bool>) -> JournalFacts {
    JournalFacts::TopicUpdate {
        topic: Id::hash_of(b"topic"),
        post_rights: None,
        archived,
    }
}

fn good_topic_words() -> Vec<(u64, Value)> {
    vec![
        (tw::TITLE, text("General")),
        (tw::DESCRIPTION, text("Talk about anything.\nBe kind.")),
        (tw::ORDER, Value::Uint(1)),
    ]
}

#[test]
fn genesis_words() {
    let good = body(vec![
        (jw::NAME, text("RC Hobbyist Forum")),
        (jw::DESCRIPTION, text("")),
    ]);
    assert_eq!(check_journal_words(&genesis(), &good), Ok(()));

    let no_description = body(vec![(jw::NAME, text("RC"))]);
    assert_eq!(
        check_journal_words(&genesis(), &no_description),
        Err(JournalError::Entry(EntryError::MissingField(
            jw::DESCRIPTION
        )))
    );

    let blank = body(vec![(jw::NAME, text("  ")), (jw::DESCRIPTION, text(""))]);
    assert_eq!(
        check_journal_words(&genesis(), &blank),
        Err(JournalError::BadText(jw::NAME, TextError::Blank))
    );

    let long = body(vec![
        (jw::NAME, text(&"x".repeat(65))),
        (jw::DESCRIPTION, text("")),
    ]);
    assert_eq!(
        check_journal_words(&genesis(), &long),
        Err(JournalError::BadText(jw::NAME, TextError::TooLong))
    );

    let long_description = body(vec![
        (jw::NAME, text("RC")),
        (jw::DESCRIPTION, text(&"x".repeat(501))),
    ]);
    assert_eq!(
        check_journal_words(&genesis(), &long_description),
        Err(JournalError::BadText(jw::DESCRIPTION, TextError::TooLong))
    );
}

#[test]
fn spoofed_journal_name_fails() {
    // A right-to-left override can make "RC Forum" display backwards text.
    let spoof = body(vec![
        (jw::NAME, text("RC \u{202E}muroF")),
        (jw::DESCRIPTION, text("")),
    ]);
    assert_eq!(
        check_journal_words(&genesis(), &spoof),
        Err(JournalError::BadText(
            jw::NAME,
            TextError::InvisibleCharacter
        ))
    );
}

#[test]
fn knob_change_words_are_optional() {
    assert_eq!(check_journal_words(&knob_change(), &body(vec![])), Ok(()));
    let rename = body(vec![(jw::NAME, text("New Name"))]);
    assert_eq!(check_journal_words(&knob_change(), &rename), Ok(()));
    let bad = body(vec![(jw::NAME, text("bad\nname"))]);
    assert_eq!(
        check_journal_words(&knob_change(), &bad),
        Err(JournalError::BadText(jw::NAME, TextError::ControlCharacter))
    );
}

#[test]
fn knob_change_with_no_knobs_needs_a_word() {
    let only_words = JournalFacts::Knobs(KnobChanges::default());
    assert_eq!(
        check_journal_words(&only_words, &body(vec![(99, text("future field"))])),
        Err(JournalError::NothingChanged)
    );
    let rename = body(vec![(jw::DESCRIPTION, text("New description"))]);
    assert_eq!(check_journal_words(&only_words, &rename), Ok(()));
}

#[test]
fn topic_words() {
    assert_eq!(
        check_journal_words(&topic(), &body(good_topic_words())),
        Ok(())
    );

    for missing in [tw::TITLE, tw::DESCRIPTION, tw::ORDER] {
        let words = good_topic_words()
            .into_iter()
            .filter(|(k, _)| *k != missing)
            .collect();
        assert_eq!(
            check_journal_words(&topic(), &body(words)),
            Err(JournalError::Entry(EntryError::MissingField(missing)))
        );
    }

    let mut long_title = good_topic_words();
    long_title[0].1 = text(&"x".repeat(101));
    assert_eq!(
        check_journal_words(&topic(), &body(long_title)),
        Err(JournalError::BadText(tw::TITLE, TextError::TooLong))
    );

    let mut big_order = good_topic_words();
    big_order[2].1 = Value::Uint(65_536);
    assert_eq!(
        check_journal_words(&topic(), &body(big_order)),
        Err(JournalError::BadOrder)
    );

    let mut text_order = good_topic_words();
    text_order[2].1 = text("first");
    assert_eq!(
        check_journal_words(&topic(), &body(text_order)),
        Err(JournalError::Entry(EntryError::WrongType(tw::ORDER)))
    );
}

#[test]
fn topic_update_words() {
    let retitle = body(vec![(tw::TITLE, text("Quad Talk"))]);
    assert_eq!(check_journal_words(&topic_update(None), &retitle), Ok(()));
    assert_eq!(
        check_journal_words(&topic_update(Some(true)), &body(vec![])),
        Ok(())
    );
    assert_eq!(
        check_journal_words(&topic_update(None), &body(vec![])),
        Err(JournalError::NothingChanged)
    );
}

#[test]
fn approve_note_words() {
    let approve = JournalFacts::ModApprove {
        target: Id::hash_of(b"request"),
    };
    assert_eq!(check_journal_words(&approve, &body(vec![])), Ok(()));
    let note = body(vec![(0, text("Welcome!\nKnown from the track."))]);
    assert_eq!(check_journal_words(&approve, &note), Ok(()));
    let long = body(vec![(0, text(&"x".repeat(501)))]);
    assert_eq!(
        check_journal_words(&approve, &long),
        Err(JournalError::BadText(0, TextError::TooLong))
    );
}
