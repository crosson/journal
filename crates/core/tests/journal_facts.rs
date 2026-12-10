// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use common::{test_body, test_envelope, test_key};
use journal_core::cbor::Value;
use journal_core::journal::{
    Admission, JournalFacts, KnobChanges, Knobs, Parent, ParentKind, PostRights, Visibility,
    read_journal_facts,
};
use journal_core::registry::{genesis_key, journal_knobs_key, knob_key, parent_key};
use journal_core::{EntryError, Envelope, Id, JournalError, open_envelope, sign_envelope};

fn founder() -> Id {
    Id::hash_of(b"founder")
}

fn knobs() -> Knobs {
    Knobs {
        protocol: 1,
        visibility: Visibility::Public,
        admission: Admission::Invite,
        invite_quota: 5,
        probation_posts: 3,
        probation_approval: true,
        post_max_bytes: 32 * 1024,
        archive_warn_bytes: 256 * 1024 * 1024,
        images: journal_core::journal::Images::Off,
    }
}

fn genesis(admins: Vec<Id>, knobs: Knobs) -> JournalFacts {
    JournalFacts::Genesis {
        admins,
        knobs,
        parent: None,
    }
}

/// A first entry with these facts and a body.
fn genesis_envelope(facts: Value) -> Envelope {
    let mut envelope = test_envelope(&test_key(), &test_body("name and description"));
    envelope.entry_type = "journal.genesis".to_string();
    envelope.log = None;
    envelope.author = Some(founder());
    envelope.facts = facts;
    envelope
}

/// A later entry in a journal, with or without a body.
fn later_envelope(entry_type: &str, facts: Value, has_body: bool) -> Envelope {
    let mut envelope = test_envelope(&test_key(), &test_body("words"));
    envelope.entry_type = entry_type.to_string();
    envelope.author = Some(founder());
    envelope.seq = 1;
    envelope.prev = Some(Id::hash_of(b"previous"));
    envelope.parents = vec![Id::hash_of(b"previous")];
    envelope.facts = facts;
    if !has_body {
        envelope.body_hash = None;
        envelope.body_len = 0;
    }
    envelope
}

fn read(envelope: &Envelope) -> Result<JournalFacts, JournalError> {
    read_journal_facts(envelope)
}

/// Facts survive signing, the wire, and reading back.
fn assert_round_trip(envelope: Envelope, facts: &JournalFacts) {
    let signed = sign_envelope(envelope, &test_key()).unwrap();
    let opened = open_envelope(&signed.to_bytes()).unwrap();
    assert_eq!(read(&opened.envelope).unwrap(), *facts);
}

/// Change one key inside a map, adding it if missing. `None` removes it.
fn with_key(map: &Value, key: u64, value: Option<Value>) -> Value {
    let Value::Map(pairs) = map else {
        panic!("not a map")
    };
    let mut pairs: Vec<_> = pairs
        .iter()
        .filter(|(k, _)| *k != Value::Uint(key))
        .cloned()
        .collect();
    if let Some(value) = value {
        pairs.push((Value::Uint(key), value));
    }
    Value::Map(pairs)
}

/// Genesis facts with one knob changed.
fn genesis_with_knob(knob: u64, value: Option<Value>) -> Envelope {
    let facts = genesis(vec![founder()], knobs()).to_value();
    let knobs = with_key(facts.map_get(genesis_key::KNOBS).unwrap(), knob, value);
    genesis_envelope(with_key(&facts, genesis_key::KNOBS, Some(knobs)))
}

fn knob_update(changes: Value, has_body: bool) -> Envelope {
    let facts = Value::Map(vec![(Value::Uint(journal_knobs_key::KNOBS), changes)]);
    later_envelope("journal.knobs", facts, has_body)
}

#[test]
fn genesis_round_trips() {
    let facts = genesis(vec![Id::hash_of(b"co-admin"), founder()], knobs());
    assert_round_trip(genesis_envelope(facts.to_value()), &facts);
}

#[test]
fn fork_genesis_round_trips() {
    let facts = JournalFacts::Genesis {
        admins: vec![founder()],
        knobs: knobs(),
        parent: Some(Parent {
            journal: Id::hash_of(b"parent journal"),
            split: vec![Id::hash_of(b"head 1"), Id::hash_of(b"head 2")],
            kind: ParentKind::Fork,
        }),
    };
    assert_round_trip(genesis_envelope(facts.to_value()), &facts);
}

#[test]
fn genesis_must_list_every_knob() {
    let all = [
        knob_key::PROTOCOL,
        knob_key::VISIBILITY,
        knob_key::ADMISSION,
        knob_key::INVITE_QUOTA,
        knob_key::PROBATION_POSTS,
        knob_key::PROBATION_APPROVAL,
        knob_key::POST_MAX_BYTES,
        knob_key::ARCHIVE_WARN_BYTES,
    ];
    for knob in all {
        let envelope = genesis_with_knob(knob, None);
        assert_eq!(
            read(&envelope),
            Err(JournalError::Entry(EntryError::MissingField(knob))),
            "knob {knob}"
        );
    }
}

#[test]
fn level_two_genesis_must_list_images() {
    let envelope = genesis_with_knob(knob_key::IMAGES, None);
    let Value::Map(entries) = envelope.facts else {
        panic!("genesis facts are a map");
    };
    let entries = Value::Map(entries);
    let old_knobs = entries.map_get(genesis_key::KNOBS).expect("knobs exist");
    let new_knobs = with_key(old_knobs, knob_key::PROTOCOL, Some(Value::Uint(2)));
    let envelope = genesis_envelope(with_key(&entries, genesis_key::KNOBS, Some(new_knobs)));
    assert_eq!(
        read(&envelope),
        Err(JournalError::Entry(EntryError::MissingField(
            knob_key::IMAGES
        )))
    );
}

#[test]
fn genesis_must_be_first() {
    let mut envelope = genesis_envelope(genesis(vec![founder()], knobs()).to_value());
    envelope.parents = vec![Id::hash_of(b"something earlier")];
    assert_eq!(read(&envelope), Err(JournalError::GenesisNotFirst));

    let mut envelope = genesis_envelope(genesis(vec![founder()], knobs()).to_value());
    envelope.seq = 1;
    envelope.prev = Some(Id::hash_of(b"something earlier"));
    assert_eq!(read(&envelope), Err(JournalError::GenesisNotFirst));
}

#[test]
fn genesis_admin_list_rules() {
    let other = Id::hash_of(b"someone else");
    let cases = [
        (vec![], JournalError::NoAdmins),
        (vec![other], JournalError::FounderNotAdmin),
        (vec![founder(), founder()], JournalError::RepeatedAdmin),
    ];
    for (admins, error) in cases {
        let envelope = genesis_envelope(genesis(admins, knobs()).to_value());
        assert_eq!(read(&envelope), Err(error));
    }
}

#[test]
fn genesis_allows_sixteen_admins_not_seventeen() {
    let mut admins: Vec<Id> = (0u8..15).map(|n| Id::hash_of(&[n])).collect();
    admins.push(founder());
    let envelope = genesis_envelope(genesis(admins.clone(), knobs()).to_value());
    assert!(read(&envelope).is_ok());

    admins.push(Id::hash_of(b"one too many"));
    let envelope = genesis_envelope(genesis(admins, knobs()).to_value());
    assert_eq!(read(&envelope), Err(JournalError::TooManyAdmins));
}

#[test]
fn genesis_needs_a_body() {
    let mut envelope = genesis_envelope(genesis(vec![founder()], knobs()).to_value());
    envelope.body_hash = None;
    envelope.body_len = 0;
    assert_eq!(read(&envelope), Err(JournalError::BodyRequired));
}

#[test]
fn private_journal_cannot_be_open() {
    let mut private_open = knobs();
    private_open.visibility = Visibility::Private;
    private_open.admission = Admission::Open;
    let envelope = genesis_envelope(genesis(vec![founder()], private_open).to_value());
    assert_eq!(read(&envelope), Err(JournalError::OpenWhilePrivate));

    let mut private_invite = private_open;
    private_invite.admission = Admission::Invite;
    let envelope = genesis_envelope(genesis(vec![founder()], private_invite).to_value());
    assert!(read(&envelope).is_ok());
}

#[test]
fn knob_ranges() {
    let cases = [
        (knob_key::INVITE_QUOTA, 255),
        (knob_key::PROBATION_POSTS, 50),
        (knob_key::POST_MAX_BYTES, 64 * 1024),
    ];
    for (knob, max) in cases {
        let ok = genesis_with_knob(knob, Some(Value::Uint(max)));
        assert!(read(&ok).is_ok(), "knob {knob} at its max");
        let too_big = genesis_with_knob(knob, Some(Value::Uint(max + 1)));
        assert_eq!(
            read(&too_big),
            Err(JournalError::KnobOutOfRange(knob)),
            "knob {knob} over its max"
        );
    }
    let huge = genesis_with_knob(knob_key::ARCHIVE_WARN_BYTES, Some(Value::Uint(u64::MAX)));
    assert!(read(&huge).is_ok(), "archive warning has no limit");
}

#[test]
fn protocol_level_rules() {
    let zero = genesis_with_knob(knob_key::PROTOCOL, Some(Value::Uint(0)));
    assert_eq!(
        read(&zero),
        Err(JournalError::KnobOutOfRange(knob_key::PROTOCOL))
    );
    let too_new = genesis_with_knob(knob_key::PROTOCOL, Some(Value::Uint(3)));
    assert_eq!(read(&too_new), Err(JournalError::NeedsNewerProtocol));
}

#[test]
fn knob_values_must_have_the_right_kind() {
    let cases = [
        (knob_key::ADMISSION, Value::Uint(1), knob_key::ADMISSION),
        (
            knob_key::PROBATION_APPROVAL,
            Value::Uint(1),
            knob_key::PROBATION_APPROVAL,
        ),
        (
            knob_key::INVITE_QUOTA,
            Value::Text("5".to_string()),
            knob_key::INVITE_QUOTA,
        ),
    ];
    for (knob, value, key) in cases {
        let envelope = genesis_with_knob(knob, Some(value));
        assert_eq!(
            read(&envelope),
            Err(JournalError::Entry(EntryError::WrongType(key)))
        );
    }
    let unknown = genesis_with_knob(knob_key::ADMISSION, Some(Value::Text("closed".into())));
    assert_eq!(read(&unknown), Err(JournalError::UnknownAdmission));
    let unknown = genesis_with_knob(knob_key::VISIBILITY, Some(Value::Text("secret".into())));
    assert_eq!(read(&unknown), Err(JournalError::UnknownVisibility));
}

#[test]
fn parent_rules() {
    let good = JournalFacts::Genesis {
        admins: vec![founder()],
        knobs: knobs(),
        parent: Some(Parent {
            journal: Id::hash_of(b"parent"),
            split: vec![Id::hash_of(b"head")],
            kind: ParentKind::Successor,
        }),
    }
    .to_value();
    let parent = good.map_get(genesis_key::PARENT).unwrap();
    let head = Value::Bytes(Id::hash_of(b"head").to_bytes().to_vec());
    let cases = [
        (
            with_key(parent, parent_key::SPLIT, Some(Value::Array(vec![]))),
            JournalError::BadSplit,
        ),
        (
            with_key(
                parent,
                parent_key::SPLIT,
                Some(Value::Array(vec![head.clone(), head])),
            ),
            JournalError::BadSplit,
        ),
        (
            with_key(parent, parent_key::KIND, Some(Value::Text("copy".into()))),
            JournalError::UnknownParentKind,
        ),
    ];
    for (parent, error) in cases {
        let facts = with_key(&good, genesis_key::PARENT, Some(parent));
        assert_eq!(read(&genesis_envelope(facts)), Err(error));
    }
}

#[test]
fn knob_update_round_trips() {
    let changes = KnobChanges {
        invite_quota: Some(10),
        admission: Some(Admission::Approval),
        ..KnobChanges::default()
    };
    let facts = JournalFacts::Knobs(changes);
    let envelope = later_envelope("journal.knobs", facts.to_value(), false);
    assert_round_trip(envelope, &facts);
}

#[test]
fn knob_update_cannot_touch_visibility() {
    let changes = Value::Map(vec![(
        Value::Uint(knob_key::VISIBILITY),
        Value::Text("private".into()),
    )]);
    assert_eq!(
        read(&knob_update(changes, false)),
        Err(JournalError::VisibilityIsFixed)
    );
}

#[test]
fn knob_update_must_change_something() {
    let empty = Value::Map(vec![]);
    assert_eq!(
        read(&knob_update(empty.clone(), false)),
        Err(JournalError::NothingChanged)
    );
    let rename_only = knob_update(empty, true);
    assert_eq!(
        read(&rename_only),
        Ok(JournalFacts::Knobs(KnobChanges::default()))
    );
}

#[test]
fn knob_update_checks_ranges() {
    let changes = Value::Map(vec![(
        Value::Uint(knob_key::PROBATION_POSTS),
        Value::Uint(51),
    )]);
    assert_eq!(
        read(&knob_update(changes, false)),
        Err(JournalError::KnobOutOfRange(knob_key::PROBATION_POSTS))
    );
}

#[test]
fn topic_create_rules() {
    let facts = JournalFacts::TopicCreate {
        post_rights: PostRights::Mods,
    };
    assert_round_trip(
        later_envelope("topic.create", facts.to_value(), true),
        &facts,
    );

    let no_body = later_envelope("topic.create", facts.to_value(), false);
    assert_eq!(read(&no_body), Err(JournalError::BodyRequired));

    let bad = Value::Map(vec![(Value::Uint(0), Value::Text("everyone".into()))]);
    let envelope = later_envelope("topic.create", bad, true);
    assert_eq!(read(&envelope), Err(JournalError::UnknownPostRights));
}

#[test]
fn topic_update_rules() {
    let topic = Id::hash_of(b"topic");
    let facts = JournalFacts::TopicUpdate {
        topic,
        post_rights: None,
        archived: Some(true),
    };
    assert_round_trip(
        later_envelope("topic.update", facts.to_value(), false),
        &facts,
    );

    let nothing = JournalFacts::TopicUpdate {
        topic,
        post_rights: None,
        archived: None,
    };
    let envelope = later_envelope("topic.update", nothing.to_value(), false);
    assert_eq!(read(&envelope), Err(JournalError::NothingChanged));
    let words_only = later_envelope("topic.update", nothing.to_value(), true);
    assert_eq!(read(&words_only), Ok(nothing));
}

#[test]
fn unknown_type_and_version() {
    let facts = genesis(vec![founder()], knobs()).to_value();
    let mut envelope = genesis_envelope(facts);
    envelope.type_version = 2;
    assert_eq!(read(&envelope), Err(JournalError::UnknownTypeVersion));

    let envelope = later_envelope("journal.rename", Value::Map(vec![]), true);
    assert_eq!(read(&envelope), Err(JournalError::NotAJournalType));
}

fn invite_facts(uses: u64) -> Value {
    let key = journal_core::invite_key(&[1; 32]).public_key();
    Value::Map(vec![
        (Value::Uint(0), Value::Bytes(key.as_bytes().to_vec())),
        (Value::Uint(1), Value::Uint(uses)),
    ])
}

#[test]
fn invite_create_rules() {
    let facts = JournalFacts::InviteCreate {
        invite_pub: journal_core::invite_key(&[1; 32]).public_key(),
        uses: 3,
    };
    assert_round_trip(
        later_envelope("invite.create", facts.to_value(), false),
        &facts,
    );

    for bad in [0, 65_536] {
        let envelope = later_envelope("invite.create", invite_facts(bad), false);
        assert_eq!(read(&envelope), Err(JournalError::BadUses), "uses {bad}");
    }
    let max = later_envelope("invite.create", invite_facts(65_535), false);
    assert!(read(&max).is_ok());

    let with_body = later_envelope("invite.create", invite_facts(1), true);
    assert_eq!(read(&with_body), Err(JournalError::BodyNotAllowed));
}

#[test]
fn member_admit_rules() {
    let request = JournalFacts::MemberAdmit { invite: None };
    assert_round_trip(
        later_envelope("member.admit", request.to_value(), false),
        &request,
    );

    let key = journal_core::invite_key(&[1; 32]);
    let proof = journal_core::journal::InviteProof {
        invite: Id::hash_of(b"invite"),
        sig: key.sign_invite(&Id::hash_of(b"journal"), &founder()),
    };
    let with_invite = JournalFacts::MemberAdmit {
        invite: Some(proof),
    };
    assert_round_trip(
        later_envelope("member.admit", with_invite.to_value(), false),
        &with_invite,
    );

    let full = with_invite.to_value();
    for half in [0, 1] {
        let facts = with_key(&full, half, None);
        let envelope = later_envelope("member.admit", facts, false);
        assert_eq!(
            read(&envelope),
            Err(JournalError::InviteHalfMissing),
            "only key {half} removed"
        );
    }
}

#[test]
fn mod_approve_note_is_optional() {
    let facts = JournalFacts::ModApprove {
        target: Id::hash_of(b"request"),
    };
    assert_round_trip(
        later_envelope("mod.approve", facts.to_value(), false),
        &facts,
    );
    assert_round_trip(
        later_envelope("mod.approve", facts.to_value(), true),
        &facts,
    );
}

#[test]
fn member_revoke_rules() {
    use journal_core::journal::{ReasonCode, Sweep};
    let facts = JournalFacts::MemberRevoke {
        target: Id::hash_of(b"spammer"),
        reason: ReasonCode::Spam,
        sweep: Sweep::Prune,
        branch: true,
    };
    assert_round_trip(
        later_envelope("member.revoke", facts.to_value(), false),
        &facts,
    );
    assert_round_trip(
        later_envelope("member.revoke", facts.to_value(), true),
        &facts,
    );

    let value = facts.to_value();
    let bare = with_key(&with_key(&value, 2, None), 3, None);
    let read_back = read(&later_envelope("member.revoke", bare, false)).unwrap();
    assert_eq!(
        read_back,
        JournalFacts::MemberRevoke {
            target: Id::hash_of(b"spammer"),
            reason: ReasonCode::Spam,
            sweep: Sweep::None,
            branch: false,
        },
        "sweep and branch may be left out"
    );

    let no_reason = with_key(&value, 1, None);
    assert_eq!(
        read(&later_envelope("member.revoke", no_reason, false)),
        Err(JournalError::Entry(EntryError::MissingField(1)))
    );
    let illegal = with_key(&value, 1, Some(Value::Text("illegal".into())));
    assert_eq!(
        read(&later_envelope("member.revoke", illegal, false)),
        Err(JournalError::UnknownReason)
    );
    let bad_sweep = with_key(&value, 2, Some(Value::Text("burn".into())));
    assert_eq!(
        read(&later_envelope("member.revoke", bad_sweep, false)),
        Err(JournalError::UnknownSweep)
    );
}

#[test]
fn invite_revoke_rules() {
    use journal_core::journal::ReasonCode;
    for reason in [None, Some(ReasonCode::OffTopic)] {
        let facts = JournalFacts::InviteRevoke {
            invite: Id::hash_of(b"invite"),
            reason,
        };
        assert_round_trip(
            later_envelope("invite.revoke", facts.to_value(), false),
            &facts,
        );
    }
}

#[test]
fn member_leave_rules() {
    use journal_core::journal::LeaveCut;
    let laptop = journal_core::SecretKey::from_bytes(&[1; 32]).public_key();
    let phone = journal_core::SecretKey::from_bytes(&[2; 32]).public_key();
    let facts = JournalFacts::MemberLeave {
        delete_content: true,
        cut: vec![
            LeaveCut {
                signer: laptop,
                seq: 7,
            },
            LeaveCut {
                signer: phone,
                seq: 2,
            },
        ],
    };
    assert_round_trip(
        later_envelope("member.leave", facts.to_value(), false),
        &facts,
    );

    let twice = JournalFacts::MemberLeave {
        delete_content: false,
        cut: vec![
            LeaveCut {
                signer: laptop,
                seq: 7,
            },
            LeaveCut {
                signer: laptop,
                seq: 8,
            },
        ],
    };
    assert_eq!(
        read(&later_envelope("member.leave", twice.to_value(), false)),
        Err(JournalError::BadCut)
    );
    assert_eq!(
        read(&later_envelope("member.leave", facts.to_value(), true)),
        Err(JournalError::BodyNotAllowed)
    );
}

#[test]
fn content_facts_round_trip() {
    let id = Id::hash_of(b"something");
    let with_words = [
        ("post.create", JournalFacts::PostCreate { topic: id }),
        ("comment.create", JournalFacts::CommentCreate { post: id }),
        ("content.edit", JournalFacts::ContentEdit { target: id }),
    ];
    for (name, facts) in with_words {
        assert_round_trip(later_envelope(name, facts.to_value(), true), &facts);
        assert_eq!(
            read(&later_envelope(name, facts.to_value(), false)),
            Err(JournalError::BodyRequired),
            "{name}"
        );
    }
    let no_words = [
        ("star.set", JournalFacts::StarSet { post: id, on: true }),
        (
            "star.set",
            JournalFacts::StarSet {
                post: id,
                on: false,
            },
        ),
        ("content.delete", JournalFacts::ContentDelete { target: id }),
    ];
    for (name, facts) in no_words {
        assert_round_trip(later_envelope(name, facts.to_value(), false), &facts);
        assert_eq!(
            read(&later_envelope(name, facts.to_value(), true)),
            Err(JournalError::BodyNotAllowed),
            "{name}"
        );
    }
}

#[test]
fn star_needs_on() {
    let facts = JournalFacts::StarSet {
        post: Id::hash_of(b"post"),
        on: true,
    }
    .to_value();
    let without_on = with_key(&facts, 1, None);
    assert_eq!(
        read(&later_envelope("star.set", without_on, false)),
        Err(JournalError::Entry(EntryError::MissingField(1)))
    );
}

#[test]
fn pin_lock_move_reasons() {
    use journal_core::journal::ReasonCode;
    let post = Id::hash_of(b"post");
    let topic = Id::hash_of(b"topic");
    let good = [
        JournalFacts::ModPin {
            post,
            position: Some(3),
            reason: Some(ReasonCode::Rules),
        },
        JournalFacts::ModPin {
            post,
            position: None,
            reason: None,
        },
        JournalFacts::ModLock {
            post,
            locked: true,
            reason: Some(ReasonCode::Spam),
        },
        JournalFacts::ModLock {
            post,
            locked: false,
            reason: None,
        },
        JournalFacts::ModMove {
            post,
            to_topic: topic,
            reason: ReasonCode::OffTopic,
        },
    ];
    for facts in good {
        let name = facts.entry_type();
        assert_round_trip(later_envelope(name, facts.to_value(), false), &facts);
        assert_round_trip(later_envelope(name, facts.to_value(), true), &facts);
    }

    let pin_no_reason = JournalFacts::ModPin {
        post,
        position: Some(1),
        reason: None,
    };
    assert_eq!(
        read(&later_envelope("mod.pin", pin_no_reason.to_value(), false)),
        Err(JournalError::ReasonRequired)
    );
    let lock_no_reason = JournalFacts::ModLock {
        post,
        locked: true,
        reason: None,
    };
    assert_eq!(
        read(&later_envelope(
            "mod.lock",
            lock_no_reason.to_value(),
            false
        )),
        Err(JournalError::ReasonRequired)
    );
    let moved = JournalFacts::ModMove {
        post,
        to_topic: topic,
        reason: ReasonCode::OffTopic,
    }
    .to_value();
    assert_eq!(
        read(&later_envelope(
            "mod.move",
            with_key(&moved, 2, None),
            false
        )),
        Err(JournalError::Entry(EntryError::MissingField(2)))
    );
    let pinned = JournalFacts::ModPin {
        post,
        position: Some(1),
        reason: Some(ReasonCode::Rules),
    }
    .to_value();
    let too_far = with_key(&pinned, 1, Some(Value::Uint(70_000)));
    assert_eq!(
        read(&later_envelope("mod.pin", too_far, false)),
        Err(JournalError::BadPosition)
    );
}

#[test]
fn hide_and_prune_reasons() {
    use journal_core::journal::ReasonCode;
    let target = Id::hash_of(b"post");
    let unhide = JournalFacts::ModHide {
        target,
        hidden: false,
        reason: None,
    };
    assert_round_trip(
        later_envelope("mod.hide", unhide.to_value(), false),
        &unhide,
    );
    let hide_no_reason = JournalFacts::ModHide {
        target,
        hidden: true,
        reason: None,
    };
    assert_eq!(
        read(&later_envelope(
            "mod.hide",
            hide_no_reason.to_value(),
            false
        )),
        Err(JournalError::ReasonRequired)
    );
    let pruned = JournalFacts::ModPrune {
        target,
        reason: ReasonCode::Spam,
    };
    assert_round_trip(
        later_envelope("mod.prune", pruned.to_value(), true),
        &pruned,
    );
    assert_eq!(
        read(&later_envelope(
            "mod.prune",
            with_key(&pruned.to_value(), 1, None),
            false
        )),
        Err(JournalError::Entry(EntryError::MissingField(1)))
    );
}

fn quorum(admins: &[&[u8]]) -> journal_core::journal::Quorum {
    let key = journal_core::SecretKey::from_bytes(&[3; 32]);
    journal_core::journal::Quorum {
        nonce: [4; 16],
        approvals: admins
            .iter()
            .map(|name| journal_core::journal::Approval {
                admin: Id::hash_of(name),
                signer: key.public_key(),
                sig: key.sign_entry_id(&Id::hash_of(b"anything")),
            })
            .collect(),
    }
}

#[test]
fn role_facts_round_trip() {
    use journal_core::journal::{ReasonCode, Role};
    let target = Id::hash_of(b"dave");
    let cases = [
        JournalFacts::RoleGrant {
            target,
            role: Role::Mod,
            quorum: None,
        },
        JournalFacts::RoleGrant {
            target,
            role: Role::Admin,
            quorum: Some(quorum(&[b"bob", b"carol"])),
        },
        JournalFacts::RoleRevoke {
            target,
            role: Role::Mod,
            reason: Some(ReasonCode::Rules),
            quorum: None,
        },
        JournalFacts::RoleRevoke {
            target,
            role: Role::Admin,
            reason: Some(ReasonCode::Other),
            quorum: Some(quorum(&[b"bob"])),
        },
        JournalFacts::RoleRevoke {
            target: founder(),
            role: Role::Admin,
            reason: None,
            quorum: None,
        },
    ];
    for facts in cases {
        let name = facts.entry_type();
        assert_round_trip(later_envelope(name, facts.to_value(), false), &facts);
    }
}

#[test]
fn role_facts_rules() {
    use journal_core::journal::{ReasonCode, Role};
    let target = Id::hash_of(b"dave");
    let cases = [
        (
            JournalFacts::RoleGrant {
                target,
                role: Role::Admin,
                quorum: None,
            },
            JournalError::QuorumNeeded,
        ),
        (
            JournalFacts::RoleGrant {
                target,
                role: Role::Mod,
                quorum: Some(quorum(&[b"bob"])),
            },
            JournalError::QuorumNotAllowed,
        ),
        (
            JournalFacts::RoleRevoke {
                target,
                role: Role::Mod,
                reason: None,
                quorum: None,
            },
            JournalError::ReasonRequired,
        ),
        (
            JournalFacts::RoleRevoke {
                target: founder(),
                role: Role::Admin,
                reason: None,
                quorum: Some(quorum(&[b"bob"])),
            },
            JournalError::QuorumNotAllowed,
        ),
        (
            JournalFacts::RoleRevoke {
                target,
                role: Role::Admin,
                reason: Some(ReasonCode::Other),
                quorum: Some(quorum(&[b"bob", b"bob"])),
            },
            JournalError::BadApprovals,
        ),
    ];
    for (facts, error) in cases {
        let name = facts.entry_type();
        assert_eq!(
            read(&later_envelope(name, facts.to_value(), false)),
            Err(error),
            "{facts:?}"
        );
    }

    let grant = JournalFacts::RoleGrant {
        target,
        role: Role::Admin,
        quorum: Some(quorum(&[b"bob"])),
    }
    .to_value();
    let short_nonce = with_key(&grant, 2, Some(Value::Bytes(vec![1; 8])));
    assert_eq!(
        read(&later_envelope("role.grant", short_nonce, false)),
        Err(JournalError::BadNonce)
    );
    let no_approvals = with_key(&grant, 3, None);
    assert_eq!(
        read(&later_envelope("role.grant", no_approvals, false)),
        Err(JournalError::QuorumNeeded)
    );
    let owner = with_key(&grant, 1, Some(Value::Text("owner".into())));
    assert_eq!(
        read(&later_envelope("role.grant", owner, false)),
        Err(JournalError::UnknownRole)
    );
}

#[test]
fn default_knobs_match_the_spec_table() {
    let knobs = Knobs::defaults();
    assert_eq!(knobs.visibility, Visibility::Public);
    assert_eq!(knobs.admission, Admission::Invite);
    assert_eq!(knobs.invite_quota, 5);
    assert_eq!(knobs.probation_posts, 3);
    assert!(knobs.probation_approval);
    assert_eq!(knobs.post_max_bytes, 32 * 1024);
    assert_eq!(knobs.archive_warn_bytes, 256 * 1024 * 1024);
}
