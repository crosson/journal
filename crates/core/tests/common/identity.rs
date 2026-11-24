//! Helpers for building identity logs in tests.

use journal_core::cbor::Value;
use journal_core::identity::{
    Action, DeviceCert, DeviceKind, IdentityFacts, IdentityState, JournalScope, build_identity,
};
use journal_core::registry::{ENVELOPE_V1, SIG_ED25519};
use journal_core::{
    Body, Envelope, Id, IdentityError, SecretKey, Seed, SignedEnvelope, next_root_hash, root_key,
    sign_envelope,
};

pub const TS: u64 = 1_700_000_000_000;

pub fn seed() -> Seed {
    Seed::from_bytes([7u8; 32])
}

pub fn root(n: u32) -> SecretKey {
    root_key(&seed(), 0, n)
}

pub fn commitment(n: u32) -> Id {
    next_root_hash(&root(n).public_key())
}

/// Builds an identity log one entry at a time, like an honest client would.
pub struct Log {
    pub entries: Vec<SignedEnvelope>,
}

impl Log {
    pub fn new() -> Log {
        let inception = IdentityFacts::Inception {
            root_pub: root(0).public_key(),
            next_root_hash: commitment(1),
        };
        let entry = sign(&root(0), &inception, None, None, 0, TS);
        Log {
            entries: vec![entry],
        }
    }

    pub fn id(&self) -> Id {
        self.entries[0].id
    }

    pub fn head(&self) -> &SignedEnvelope {
        self.entries.last().unwrap()
    }

    /// Make the next entry on the line, without adding it.
    pub fn next(&self, key: &SecretKey, facts: &IdentityFacts) -> SignedEnvelope {
        let head = self.head();
        let seq = head.envelope.seq + 1;
        let ts = head.envelope.ts + 1000;
        sign(key, facts, Some(self.id()), Some(head.id), seq, ts)
    }

    pub fn push(&mut self, key: &SecretKey, facts: &IdentityFacts) -> Id {
        let entry = self.next(key, facts);
        let id = entry.id;
        self.entries.push(entry);
        id
    }

    pub fn build(&self) -> IdentityState {
        build_identity(&self.id(), &self.entries).unwrap()
    }
}

pub fn sign(
    key: &SecretKey,
    facts: &IdentityFacts,
    identity: Option<Id>,
    prev: Option<Id>,
    seq: u64,
    ts: u64,
) -> SignedEnvelope {
    let body = Body {
        nonce: [1; 16],
        content: Value::Map(vec![(Value::Uint(0), Value::Text("name".to_string()))]),
    };
    let has_body = facts.has_body();
    let envelope = Envelope {
        version: ENVELOPE_V1,
        log: identity,
        entry_type: facts.entry_type().to_string(),
        type_version: 1,
        author: identity,
        signer: key.public_key(),
        alg: SIG_ED25519,
        seq,
        prev,
        parents: prev.into_iter().collect(),
        ts,
        facts: facts.to_value(),
        body_hash: if has_body {
            Some(body.hash().unwrap())
        } else {
            None
        },
        body_len: if has_body {
            u32::try_from(body.encode().unwrap().len()).unwrap()
        } else {
            0
        },
    };
    sign_envelope(envelope, key).unwrap()
}

pub fn cert_facts(device: u8) -> IdentityFacts {
    IdentityFacts::DeviceCert(DeviceCert {
        device_pub: SecretKey::from_bytes(&[device; 32]).public_key(),
        kind: DeviceKind::App,
        label: format!("device {device}"),
        journals: JournalScope::All,
        actions: vec![Action::Post, Action::Comment],
        expires: u64::MAX,
    })
}

pub fn revoke(cert: Id) -> IdentityFacts {
    IdentityFacts::DeviceRevoke {
        cert,
        cut: vec![Id::hash_of(b"last good post")],
    }
}

pub fn rotate_to(n: u32) -> IdentityFacts {
    IdentityFacts::Rotate {
        new_root_pub: root(n).public_key(),
        next_root_hash: commitment(n + 1),
    }
}

pub fn rejected_error(state: &IdentityState, id: Id) -> Option<IdentityError> {
    state
        .rejected
        .iter()
        .find(|(rejected, _)| *rejected == id)
        .map(|(_, error)| *error)
}

/// A simple fixed shuffle, so every run tests the same orders.
pub fn shuffled(entries: &[SignedEnvelope], seed: u64) -> Vec<SignedEnvelope> {
    let mut out = entries.to_vec();
    let mut x = seed
        .wrapping_mul(6364136223846793005)
        .wrapping_add(1442695040888963407);
    for i in (1..out.len()).rev() {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        out.swap(i, (x % (i as u64 + 1)) as usize);
    }
    out
}

/// Every order (and duplicates) must give exactly the same state.
pub fn assert_same_in_any_order(log: &Log) -> IdentityState {
    let want = log.build();
    let mut reversed = log.entries.clone();
    reversed.reverse();
    assert_eq!(build_identity(&log.id(), &reversed).unwrap(), want);
    for seed in 0..50 {
        let entries = shuffled(&log.entries, seed);
        assert_eq!(
            build_identity(&log.id(), &entries).unwrap(),
            want,
            "seed {seed}"
        );
    }
    let mut doubled = log.entries.clone();
    doubled.extend(shuffled(&log.entries, 99));
    assert_eq!(build_identity(&log.id(), &doubled).unwrap(), want);
    want
}
