// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use common::{test_body, test_envelope};
use journal_core::cbor::Value;
use journal_core::identity::{
    Action, DeviceCert, DeviceKind, IdentityFacts, JournalScope, read_identity_facts,
};
use journal_core::registry::{device_cert_key, inception_key};
use journal_core::{
    EntryError, Envelope, Id, IdentityError, SecretKey, open_envelope, sign_envelope,
};

const TS: u64 = 1_700_000_000_000;
const ALL_ACTIONS: [Action; 8] = [
    Action::Post,
    Action::Comment,
    Action::Star,
    Action::Edit,
    Action::Delete,
    Action::Invite,
    Action::Moderate,
    Action::Sync,
];

fn root() -> SecretKey {
    SecretKey::from_bytes(&[3u8; 32])
}

fn device() -> SecretKey {
    SecretKey::from_bytes(&[4u8; 32])
}

/// An identity log envelope for these facts, signed-ready by the root key.
fn envelope_for(facts: &IdentityFacts) -> Envelope {
    let key = root();
    let mut envelope = test_envelope(&key, &test_body("profile words"));
    envelope.entry_type = facts.entry_type().to_string();
    envelope.facts = facts.to_value();
    if !facts.has_body() {
        envelope.body_hash = None;
        envelope.body_len = 0;
    }
    if matches!(facts, IdentityFacts::Inception { .. }) {
        envelope.log = None;
        envelope.author = None;
    } else {
        let identity = Id::hash_of(b"identity");
        envelope.log = Some(identity);
        envelope.author = Some(identity);
        envelope.seq = 1;
        envelope.prev = Some(Id::hash_of(b"prev"));
        envelope.parents = vec![Id::hash_of(b"prev")];
    }
    envelope
}

fn good_cert() -> DeviceCert {
    DeviceCert {
        device_pub: device().public_key(),
        kind: DeviceKind::App,
        label: "device 1".to_string(),
        journals: JournalScope::All,
        actions: vec![Action::Post, Action::Comment],
        expires: TS + 1,
    }
}

fn every_type() -> Vec<IdentityFacts> {
    vec![
        IdentityFacts::Inception {
            root_pub: root().public_key(),
            next_root_hash: Id::hash_of(b"next"),
        },
        IdentityFacts::Rotate {
            new_root_pub: device().public_key(),
            next_root_hash: Id::hash_of(b"next 2"),
        },
        IdentityFacts::Retire { cut: Vec::new() },
        IdentityFacts::Retire {
            cut: vec![Id::hash_of(b"a"), Id::hash_of(b"b")],
        },
        IdentityFacts::DeviceCert(good_cert()),
        IdentityFacts::DeviceRevoke {
            cert: Id::hash_of(b"cert"),
            cut: vec![Id::hash_of(b"last")],
        },
        IdentityFacts::Profile,
    ]
}

fn read_cert(cert: &DeviceCert) -> Result<IdentityFacts, IdentityError> {
    read_identity_facts(&envelope_for(&IdentityFacts::DeviceCert(cert.clone())))
}

#[test]
fn every_type_round_trips_through_signing() {
    for facts in every_type() {
        let signed = sign_envelope(envelope_for(&facts), &root()).unwrap();
        let opened = open_envelope(&signed.to_bytes()).unwrap();
        assert_eq!(read_identity_facts(&opened.envelope), Ok(facts.clone()));
    }
}

#[test]
fn non_identity_type_is_refused() {
    let mut envelope = envelope_for(&IdentityFacts::Profile);
    envelope.entry_type = "post.create".to_string();
    assert_eq!(
        read_identity_facts(&envelope),
        Err(IdentityError::NotAnIdentityType)
    );
}

#[test]
fn unknown_type_version_is_refused() {
    for facts in every_type() {
        let mut envelope = envelope_for(&facts);
        envelope.type_version = 2;
        assert_eq!(
            read_identity_facts(&envelope),
            Err(IdentityError::UnknownTypeVersion)
        );
    }
}

#[test]
fn only_profile_has_a_body() {
    for facts in every_type() {
        let mut envelope = envelope_for(&facts);
        let want = if facts.has_body() {
            envelope.body_hash = None;
            envelope.body_len = 0;
            IdentityError::BodyRequired
        } else {
            envelope.body_hash = Some(Id::hash_of(b"body"));
            envelope.body_len = 10;
            IdentityError::BodyNotAllowed
        };
        assert_eq!(read_identity_facts(&envelope), Err(want), "{facts:?}");
    }
}

#[test]
fn inception_must_be_signed_by_its_own_root() {
    let facts = IdentityFacts::Inception {
        root_pub: device().public_key(),
        next_root_hash: Id::hash_of(b"next"),
    };
    assert_eq!(
        read_identity_facts(&envelope_for(&facts)),
        Err(IdentityError::SignerNotRoot)
    );
}

#[test]
fn inception_must_be_first() {
    let facts = every_type().remove(0);

    let mut later = envelope_for(&facts);
    later.seq = 1;
    later.prev = Some(Id::hash_of(b"prev"));
    assert_eq!(
        read_identity_facts(&later),
        Err(IdentityError::InceptionNotFirst)
    );

    let mut with_parents = envelope_for(&facts);
    with_parents.parents = vec![Id::hash_of(b"parent")];
    assert_eq!(
        read_identity_facts(&with_parents),
        Err(IdentityError::InceptionNotFirst)
    );
}

#[test]
fn missing_or_wrong_facts_are_refused() {
    let facts = every_type().remove(0);
    let mut missing = envelope_for(&facts);
    missing.facts = Value::Map(vec![(
        Value::Uint(inception_key::ROOT_PUB),
        Value::Bytes(root().public_key().as_bytes().to_vec()),
    )]);
    assert_eq!(
        read_identity_facts(&missing),
        Err(IdentityError::Entry(EntryError::MissingField(
            inception_key::NEXT_ROOT_HASH
        )))
    );

    let mut short_key = envelope_for(&facts);
    short_key.facts = Value::Map(vec![
        (
            Value::Uint(inception_key::ROOT_PUB),
            Value::Bytes(vec![1; 31]),
        ),
        (
            Value::Uint(inception_key::NEXT_ROOT_HASH),
            Value::Bytes(Id::hash_of(b"n").to_bytes().to_vec()),
        ),
    ]);
    assert_eq!(
        read_identity_facts(&short_key),
        Err(IdentityError::Entry(EntryError::BadKeyLength))
    );
}

/// Unknown fact keys are ignored but kept (SPEC §13.5).
#[test]
fn unknown_fact_keys_are_ignored() {
    let facts = IdentityFacts::DeviceCert(good_cert());
    let mut envelope = envelope_for(&facts);
    let Value::Map(pairs) = &mut envelope.facts else {
        panic!("facts are not a map");
    };
    pairs.push((Value::Uint(99), Value::Bool(true)));
    assert_eq!(read_identity_facts(&envelope), Ok(facts));
}

/// Every kind with every action: web never moderates, seed only syncs.
#[test]
fn kind_limits_actions() {
    let kinds = [DeviceKind::App, DeviceKind::Web, DeviceKind::Seed];
    for kind in kinds {
        for action in ALL_ACTIONS {
            let allowed = match kind {
                DeviceKind::App => true,
                DeviceKind::Web => action != Action::Moderate,
                DeviceKind::Seed => action == Action::Sync,
            };
            let mut cert = good_cert();
            cert.kind = kind;
            cert.actions = vec![action];
            let got = read_cert(&cert);
            if allowed {
                assert!(got.is_ok(), "{kind:?} {action:?}");
            } else {
                assert_eq!(
                    got,
                    Err(IdentityError::ActionNotAllowedForKind),
                    "{kind:?} {action:?}"
                );
            }
        }
    }
}

/// A web cert can't sneak `moderate` in among allowed actions.
#[test]
fn web_cert_with_moderate_anywhere_is_refused() {
    let mut cert = good_cert();
    cert.kind = DeviceKind::Web;
    cert.actions = vec![Action::Post, Action::Comment, Action::Moderate];
    assert_eq!(
        read_cert(&cert),
        Err(IdentityError::ActionNotAllowedForKind)
    );
}

#[test]
fn app_cert_may_have_every_action() {
    let mut cert = good_cert();
    cert.actions = ALL_ACTIONS.to_vec();
    assert!(read_cert(&cert).is_ok());
}

#[test]
fn bad_action_lists_are_refused() {
    let mut empty = good_cert();
    empty.actions = Vec::new();
    assert_eq!(read_cert(&empty), Err(IdentityError::BadActions));

    let mut repeat = good_cert();
    repeat.actions = vec![Action::Post, Action::Comment, Action::Post];
    assert_eq!(read_cert(&repeat), Err(IdentityError::BadActions));
}

fn cert_with_raw(field: u64, value: Value) -> Envelope {
    let mut envelope = envelope_for(&IdentityFacts::DeviceCert(good_cert()));
    let Value::Map(pairs) = &mut envelope.facts else {
        panic!("facts are not a map");
    };
    for (k, v) in pairs.iter_mut() {
        if *k == Value::Uint(field) {
            *v = value.clone();
        }
    }
    envelope
}

#[test]
fn raw_kind_and_action_values_are_checked() {
    let text = |t: &str| Value::Text(t.to_string());
    let cases = [
        (
            device_cert_key::KIND,
            text("desktop"),
            IdentityError::UnknownKind,
        ),
        (
            device_cert_key::KIND,
            text("App"),
            IdentityError::UnknownKind,
        ),
        (device_cert_key::KIND, text(""), IdentityError::UnknownKind),
        (
            device_cert_key::KIND,
            Value::Uint(0),
            IdentityError::Entry(EntryError::WrongType(device_cert_key::KIND)),
        ),
        (
            device_cert_key::ACTIONS,
            Value::Array(vec![text("post"), text("vote")]),
            IdentityError::UnknownAction,
        ),
        (
            device_cert_key::ACTIONS,
            Value::Array(vec![text("Post")]),
            IdentityError::UnknownAction,
        ),
        (
            device_cert_key::ACTIONS,
            text("post"),
            IdentityError::BadActions,
        ),
        (
            device_cert_key::ACTIONS,
            Value::Array(vec![Value::Uint(1)]),
            IdentityError::BadActions,
        ),
    ];
    for (field, value, want) in cases {
        let envelope = cert_with_raw(field, value.clone());
        assert_eq!(read_identity_facts(&envelope), Err(want), "{value:?}");
    }
}

#[test]
fn journal_scope_rules() {
    let a = Id::hash_of(b"journal a");
    let b = Id::hash_of(b"journal b");

    let mut only = good_cert();
    only.journals = JournalScope::Only(vec![a, b]);
    assert!(read_cert(&only).is_ok());

    let mut empty = good_cert();
    empty.journals = JournalScope::Only(Vec::new());
    assert_eq!(read_cert(&empty), Err(IdentityError::BadJournals));

    let mut repeat = good_cert();
    repeat.journals = JournalScope::Only(vec![a, b, a]);
    assert_eq!(read_cert(&repeat), Err(IdentityError::BadJournals));

    let text = |t: &str| Value::Text(t.to_string());
    let raw_cases = [
        (text("all"), IdentityError::BadJournals),
        (text(""), IdentityError::BadJournals),
        (Value::Null, IdentityError::BadJournals),
        (Value::Array(vec![text("*")]), IdentityError::BadJournals),
        (
            Value::Array(vec![Value::Bytes(vec![1; 5])]),
            IdentityError::Entry(EntryError::BadIdLength),
        ),
    ];
    for (value, want) in raw_cases {
        let envelope = cert_with_raw(device_cert_key::JOURNALS, value.clone());
        assert_eq!(read_identity_facts(&envelope), Err(want), "{value:?}");
    }
}

#[test]
fn label_rules() {
    let cases = [
        (String::new(), true),
        ("my laptop".to_string(), true),
        ("a".repeat(64), true),
        ("é".repeat(64), true),
        ("a".repeat(65), false),
        ("line\nbreak".to_string(), false),
        ("tab\there".to_string(), false),
        ("nul\0".to_string(), false),
        ("bell\u{7}".to_string(), false),
    ];
    for (label, ok) in cases {
        let mut cert = good_cert();
        cert.label = label.clone();
        let got = read_cert(&cert);
        if ok {
            assert!(got.is_ok(), "{label:?}");
        } else {
            assert_eq!(got, Err(IdentityError::BadLabel), "{label:?}");
        }
    }
}

#[test]
fn cert_must_expire_after_it_is_made() {
    for (expires, ok) in [
        (TS - 1, false),
        (TS, false),
        (TS + 1, true),
        (u64::MAX, true),
    ] {
        let mut cert = good_cert();
        cert.expires = expires;
        let got = read_cert(&cert);
        if ok {
            assert!(got.is_ok(), "{expires}");
        } else {
            assert_eq!(got, Err(IdentityError::CertAlreadyExpired), "{expires}");
        }
    }
}

#[test]
fn covers_checks_journal_and_action() {
    let a = Id::hash_of(b"journal a");
    let b = Id::hash_of(b"journal b");

    let everywhere = good_cert();
    assert!(everywhere.covers(&a, Action::Post));
    assert!(everywhere.covers(&b, Action::Comment));
    assert!(!everywhere.covers(&a, Action::Moderate));

    let mut only_a = good_cert();
    only_a.journals = JournalScope::Only(vec![a]);
    assert!(only_a.covers(&a, Action::Post));
    assert!(!only_a.covers(&b, Action::Post));
}
