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
            images: journal_core::journal::Images::Off,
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

fn ids(n: u8) -> Value {
    Value::Array(
        (0..n)
            .map(|i| Value::Bytes(Id::hash_of(&[i]).to_bytes().to_vec()))
            .collect(),
    )
}

fn post() -> JournalFacts {
    JournalFacts::PostCreate {
        topic: Id::hash_of(b"topic"),
    }
}

fn comment() -> JournalFacts {
    JournalFacts::CommentCreate {
        post: Id::hash_of(b"post"),
    }
}

fn edit() -> JournalFacts {
    JournalFacts::ContentEdit {
        target: Id::hash_of(b"post"),
    }
}

/// Post words: 0 = title, 1 = body, 2 = mentions.
fn post_words(title: &str, body_text: &str) -> Vec<(u64, Value)> {
    vec![(0, text(title)), (1, text(body_text))]
}

#[test]
fn post_words_rules() {
    let good = body(post_words(
        "Which ESC firmware?",
        "My quad **twitches**.\n\nHelp!",
    ));
    assert_eq!(check_journal_words(&post(), &good), Ok(()));

    let no_title = body(vec![(1, text("body only"))]);
    assert_eq!(
        check_journal_words(&post(), &no_title),
        Err(JournalError::Entry(EntryError::MissingField(0)))
    );
    let no_body = body(vec![(0, text("title only"))]);
    assert_eq!(
        check_journal_words(&post(), &no_body),
        Err(JournalError::Entry(EntryError::MissingField(1)))
    );

    let cases = [
        (post_words(&"t".repeat(201), "b"), 0, TextError::TooLong),
        (
            post_words("two\nlines", "b"),
            0,
            TextError::ControlCharacter,
        ),
        (
            post_words("RC \u{202E}spoof", "b"),
            0,
            TextError::InvisibleCharacter,
        ),
        (post_words("   ", "b"), 0, TextError::Blank),
        (
            post_words("ok", "windows\r\nline"),
            1,
            TextError::ControlCharacter,
        ),
    ];
    for (words, key, problem) in cases {
        assert_eq!(
            check_journal_words(&post(), &body(words)),
            Err(JournalError::BadText(key, problem))
        );
    }
    assert_eq!(
        check_journal_words(&post(), &body(post_words(&"t".repeat(200), ""))),
        Ok(()),
        "200-character title and empty body are fine"
    );
}

#[test]
fn links_are_not_a_validity_rule() {
    // Rendering turns non-http links into plain text (SPEC §8).
    let words = post_words("Links", "[click](javascript:alert(1)) <script>x</script>");
    assert_eq!(check_journal_words(&post(), &body(words)), Ok(()));
}

#[test]
fn mention_and_quote_limits() {
    let mut ten = post_words("t", "b");
    ten.push((2, ids(10)));
    assert_eq!(check_journal_words(&post(), &body(ten)), Ok(()));

    let mut eleven = post_words("t", "b");
    eleven.push((2, ids(11)));
    assert_eq!(
        check_journal_words(&post(), &body(eleven)),
        Err(JournalError::BadIdList(2))
    );

    let same = Value::Bytes(Id::hash_of(b"dave").to_bytes().to_vec());
    let repeat = body(vec![
        (0, text("comment")),
        (1, Value::Array(vec![same.clone(), same])),
    ]);
    assert_eq!(
        check_journal_words(&comment(), &repeat),
        Err(JournalError::BadIdList(1))
    );

    let too_many_quotes = body(vec![(0, text("comment")), (1, ids(11))]);
    assert_eq!(
        check_journal_words(&comment(), &too_many_quotes),
        Err(JournalError::BadIdList(1))
    );

    let not_ids = body(vec![(0, text("comment")), (2, text("@dave"))]);
    assert_eq!(
        check_journal_words(&comment(), &not_ids),
        Err(JournalError::Entry(EntryError::WrongType(2)))
    );
}

#[test]
fn comment_words_rules() {
    let good = body(vec![(0, text("Same here.")), (1, ids(2)), (2, ids(1))]);
    assert_eq!(check_journal_words(&comment(), &good), Ok(()));
    assert_eq!(
        check_journal_words(&comment(), &body(vec![])),
        Err(JournalError::Entry(EntryError::MissingField(0)))
    );
}

#[test]
fn edit_words_rules() {
    use journal_core::journal::edit_has_title;
    let body_only = body(vec![(1, text("fixed a typo"))]);
    assert_eq!(check_journal_words(&edit(), &body_only), Ok(()));
    assert!(!edit_has_title(&body_only));

    let with_title = body(vec![(0, text("Better title")), (1, text("same body"))]);
    assert_eq!(check_journal_words(&edit(), &with_title), Ok(()));
    assert!(edit_has_title(&with_title));

    let title_only = body(vec![(0, text("Better title"))]);
    assert_eq!(
        check_journal_words(&edit(), &title_only),
        Err(JournalError::Entry(EntryError::MissingField(1)))
    );
}

fn with_parent(kind: journal_core::journal::ParentKind) -> JournalFacts {
    let JournalFacts::Genesis { admins, knobs, .. } = genesis() else {
        unreachable!()
    };
    JournalFacts::Genesis {
        admins,
        knobs,
        parent: Some(journal_core::journal::Parent {
            journal: Id::hash_of(b"old"),
            split: vec![Id::hash_of(b"tip")],
            kind,
        }),
    }
}

#[test]
fn volume_word_rules() {
    use journal_core::journal::ParentKind;
    let named = |volume: Value| {
        body(vec![
            (jw::NAME, text("RC")),
            (jw::DESCRIPTION, text("")),
            (jw::VOLUME, volume),
        ])
    };
    let successor = with_parent(ParentKind::Successor);
    assert_eq!(
        check_journal_words(&successor, &named(Value::Uint(2))),
        Ok(())
    );
    assert_eq!(
        check_journal_words(&successor, &named(Value::Uint(200))),
        Ok(())
    );

    let plain = body(vec![(jw::NAME, text("RC")), (jw::DESCRIPTION, text(""))]);
    assert_eq!(check_journal_words(&successor, &plain), Ok(()));

    let bad = Err(JournalError::BadVolume);
    assert_eq!(check_journal_words(&successor, &named(Value::Uint(1))), bad);
    assert_eq!(check_journal_words(&successor, &named(Value::Uint(0))), bad);
    assert_eq!(check_journal_words(&genesis(), &named(Value::Uint(2))), bad);
    let fork = with_parent(ParentKind::Fork);
    assert_eq!(check_journal_words(&fork, &named(Value::Uint(2))), bad);

    assert_eq!(
        check_journal_words(&successor, &named(text("2"))),
        Err(EntryError::WrongType(jw::VOLUME).into())
    );
}
