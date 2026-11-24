// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! May this device sign this? (SPEC §4.4, §4.5)

mod common;

use common::identity::*;
use journal_core::identity::{
    Action, DeviceCert, DeviceKind, IdentityFacts, IdentityState, JournalScope, LogStatus,
    Permission, check_device,
};
use journal_core::{Id, IdentityError, PublicKey, SecretKey};

const NOW: u64 = TS + 60_000;

fn device(n: u8) -> PublicKey {
    SecretKey::from_bytes(&[n; 32]).public_key()
}

fn journal(name: &str) -> Id {
    Id::hash_of(name.as_bytes())
}

fn cert(
    n: u8,
    kind: DeviceKind,
    journals: JournalScope,
    actions: &[Action],
    expires: u64,
) -> IdentityFacts {
    IdentityFacts::DeviceCert(DeviceCert {
        device_pub: device(n),
        kind,
        label: format!("device {n}"),
        journals,
        actions: actions.to_vec(),
        expires,
    })
}

fn app_cert(n: u8, actions: &[Action]) -> IdentityFacts {
    cert(n, DeviceKind::App, JournalScope::All, actions, u64::MAX)
}

fn check(state: &IdentityState, n: u8, action: Action) -> Result<Permission, IdentityError> {
    check_device(state, &device(n), &journal("rc forum"), action, NOW)
}

#[test]
fn certified_device_may_do_its_actions_anywhere() {
    let mut log = Log::new();
    let id = log.push(&root(0), &app_cert(10, &[Action::Post, Action::Comment]));
    let state = assert_same_in_any_order(&log);

    let want = Permission {
        cert: id,
        revoked_cut: None,
        retired_cut: None,
    };
    assert_eq!(check(&state, 10, Action::Post), Ok(want.clone()));
    assert_eq!(check(&state, 10, Action::Comment), Ok(want));
    let other = check_device(
        &state,
        &device(10),
        &journal("drone forum"),
        Action::Post,
        NOW,
    );
    assert!(other.is_ok());
}

#[test]
fn unknown_device_is_refused() {
    let mut log = Log::new();
    log.push(&root(0), &app_cert(10, &[Action::Post]));
    let state = log.build();
    assert_eq!(
        check(&state, 11, Action::Post),
        Err(IdentityError::NoCertForDevice)
    );
}

/// The root key itself never posts (SPEC §4.1).
#[test]
fn root_key_is_not_a_device() {
    let log = Log::new();
    let state = log.build();
    let got = check_device(
        &state,
        &root(0).public_key(),
        &journal("j"),
        Action::Post,
        NOW,
    );
    assert_eq!(got, Err(IdentityError::NoCertForDevice));
}

#[test]
fn every_action_not_granted_is_refused() {
    let granted = [Action::Post, Action::Star];
    let mut log = Log::new();
    log.push(&root(0), &app_cert(10, &granted));
    let state = log.build();
    let all = [
        Action::Post,
        Action::Comment,
        Action::Star,
        Action::Edit,
        Action::Delete,
        Action::Invite,
        Action::Moderate,
        Action::Sync,
    ];
    for action in all {
        let got = check(&state, 10, action);
        if granted.contains(&action) {
            assert!(got.is_ok(), "{action:?}");
        } else {
            assert_eq!(got, Err(IdentityError::ActionNotGranted), "{action:?}");
        }
    }
}

#[test]
fn journal_scope_is_checked() {
    let scope = JournalScope::Only(vec![journal("rc forum")]);
    let mut log = Log::new();
    log.push(
        &root(0),
        &cert(10, DeviceKind::App, scope, &[Action::Post], u64::MAX),
    );
    let state = log.build();
    assert!(check(&state, 10, Action::Post).is_ok());
    let other = check_device(
        &state,
        &device(10),
        &journal("drone forum"),
        Action::Post,
        NOW,
    );
    assert_eq!(other, Err(IdentityError::JournalNotCovered));
}

/// Expiry uses the entry's claimed time: before `expires` is fine, at or after is not.
#[test]
fn expiry_edges() {
    let expires = NOW + 1;
    let mut log = Log::new();
    log.push(
        &root(0),
        &cert(
            10,
            DeviceKind::Web,
            JournalScope::All,
            &[Action::Post],
            expires,
        ),
    );
    let state = log.build();
    let at = |ts| check_device(&state, &device(10), &journal("j"), Action::Post, ts);
    assert!(at(NOW).is_ok());
    assert_eq!(at(expires), Err(IdentityError::CertExpired));
    assert_eq!(at(u64::MAX), Err(IdentityError::CertExpired));
}

/// A renewed cert takes over when the old one runs out.
#[test]
fn renewed_cert_keeps_the_device_working() {
    let mut log = Log::new();
    let short = cert(10, DeviceKind::App, JournalScope::All, &[Action::Post], NOW);
    log.push(&root(0), &short);
    let renewed = log.push(&root(0), &app_cert(10, &[Action::Post]));
    let state = assert_same_in_any_order(&log);
    assert_eq!(check(&state, 10, Action::Post).unwrap().cert, renewed);
}

#[test]
fn revoked_cert_passes_its_cut_to_the_journal() {
    let mut log = Log::new();
    let id = log.push(&root(0), &app_cert(10, &[Action::Post]));
    log.push(&root(0), &revoke(id));
    let state = assert_same_in_any_order(&log);
    let got = check(&state, 10, Action::Post).unwrap();
    assert_eq!(got.cert, id);
    assert_eq!(got.revoked_cut, Some(vec![Id::hash_of(b"last good post")]));
    assert_eq!(got.retired_cut, None);
}

/// If one matching cert is still good, there is no cut to check.
#[test]
fn an_unrevoked_cert_wins_over_a_revoked_one() {
    let mut log = Log::new();
    let old = log.push(&root(0), &app_cert(10, &[Action::Post]));
    log.push(&root(0), &revoke(old));
    let fresh = log.push(&root(0), &app_cert(10, &[Action::Post]));
    let state = assert_same_in_any_order(&log);
    let got = check(&state, 10, Action::Post).unwrap();
    assert_eq!(got.cert, fresh);
    assert_eq!(got.revoked_cut, None);
}

#[test]
fn two_revoked_certs_join_their_cuts() {
    let mut log = Log::new();
    let a = log.push(&root(0), &app_cert(10, &[Action::Post]));
    let b = log.push(&root(0), &app_cert(10, &[Action::Post]));
    let cut_a = Id::hash_of(b"cut a");
    let cut_b = Id::hash_of(b"cut b");
    log.push(
        &root(0),
        &IdentityFacts::DeviceRevoke {
            cert: a,
            cut: vec![cut_a],
        },
    );
    log.push(
        &root(0),
        &IdentityFacts::DeviceRevoke {
            cert: b,
            cut: vec![cut_b, cut_a],
        },
    );
    let state = assert_same_in_any_order(&log);
    let mut want = vec![cut_a, cut_b];
    want.sort();
    assert_eq!(
        check(&state, 10, Action::Post).unwrap().revoked_cut,
        Some(want)
    );
}

#[test]
fn retired_identity_passes_its_cut() {
    let mut log = Log::new();
    log.push(&root(0), &app_cert(10, &[Action::Post]));
    let cut = vec![Id::hash_of(b"final post")];
    log.push(&root(0), &IdentityFacts::Retire { cut: cut.clone() });
    let state = assert_same_in_any_order(&log);
    assert_eq!(
        check(&state, 10, Action::Post).unwrap().retired_cut,
        Some(cut)
    );
}

#[test]
fn certs_survive_rotation() {
    let mut log = Log::new();
    log.push(&root(0), &app_cert(10, &[Action::Post]));
    log.push(&root(1), &rotate_to(1));
    log.push(&root(1), &app_cert(11, &[Action::Post]));
    let state = assert_same_in_any_order(&log);
    assert!(check(&state, 10, Action::Post).is_ok());
    assert!(check(&state, 11, Action::Post).is_ok());
}

/// Devices certified before a problem slot keep working; later certs don't count.
#[test]
fn disputed_identity_keeps_earlier_devices_only() {
    let mut log = Log::new();
    log.push(&root(0), &app_cert(10, &[Action::Post]));
    let rotate_a = log.next(&root(1), &rotate_to(1));
    let rotate_b = log.next(
        &root(1),
        &IdentityFacts::Rotate {
            new_root_pub: root(1).public_key(),
            next_root_hash: Id::hash_of(b"other"),
        },
    );
    log.entries.push(rotate_a);
    log.entries.push(rotate_b);
    log.push(&root(1), &app_cert(11, &[Action::Post]));

    let state = assert_same_in_any_order(&log);
    assert!(matches!(state.status, LogStatus::Disputed { .. }));
    assert!(check(&state, 10, Action::Post).is_ok());
    assert_eq!(
        check(&state, 11, Action::Post),
        Err(IdentityError::NoCertForDevice)
    );
}

#[test]
fn seed_cert_only_syncs() {
    let mut log = Log::new();
    log.push(
        &root(0),
        &cert(
            12,
            DeviceKind::Seed,
            JournalScope::All,
            &[Action::Sync],
            u64::MAX,
        ),
    );
    let state = log.build();
    assert!(check(&state, 12, Action::Sync).is_ok());
    assert_eq!(
        check(&state, 12, Action::Post),
        Err(IdentityError::ActionNotGranted)
    );
}
