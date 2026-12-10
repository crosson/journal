//! Helpers for building journals in tests.

use journal_core::cbor::Value;
use journal_core::identity::{
    Action, DeviceCert, DeviceKind, IdentityFacts, JournalScope, build_identity,
};
use journal_core::journal::{
    Admission, Approval, Bodies, Identities, InviteProof, JournalFacts, JournalState, KnobChanges,
    Knobs, Parent, ParentKind, PostRights, Quorum, ReasonCode, Role, SnapshotPart, Sweep,
    Visibility, build_journal, links_back, quorum_digest,
};
use journal_core::registry::{ENVELOPE_V1, SIG_ED25519};
use journal_core::{
    Body, Envelope, Id, SecretKey, Seed, SignedEnvelope, invite_key, next_root_hash, root_key,
    sign_envelope,
};

use super::identity::{shuffled, sign as sign_identity};

pub const TS: u64 = 1_700_000_000_000;

/// A test person: a real identity (from their own seed) and many certified
/// device keys. By default each entry comes from a fresh device, so tests
/// control exactly what each entry has seen; chains are tested with
/// `Journal::add_with_key`.
#[derive(Clone, Copy)]
pub struct Person(pub u8);

/// How many devices each test person has certified.
pub const DEVICES: u8 = 48;

/// Every action an app key may have, except `sync`.
pub const ALL_ACTIONS: [Action; 7] = [
    Action::Post,
    Action::Comment,
    Action::Star,
    Action::Edit,
    Action::Delete,
    Action::Invite,
    Action::Moderate,
];

impl Person {
    /// The identity ID: the hash of their inception.
    pub fn id(&self) -> Id {
        self.inception().id
    }

    /// Device number `n`.
    pub fn device(&self, n: u8) -> SecretKey {
        let mut bytes = [self.0; 32];
        bytes[1] = n;
        SecretKey::from_bytes(&bytes)
    }

    /// Their first device, for tests that sign with one key on purpose.
    pub fn key(&self) -> SecretKey {
        self.device(0)
    }

    fn root(&self) -> SecretKey {
        root_key(&Seed::from_bytes([self.0; 32]), 0, 0)
    }

    fn inception(&self) -> SignedEnvelope {
        let next = root_key(&Seed::from_bytes([self.0; 32]), 0, 1).public_key();
        let facts = IdentityFacts::Inception {
            root_pub: self.root().public_key(),
            next_root_hash: next_root_hash(&next),
        };
        sign_identity(&self.root(), &facts, None, None, 0, TS)
    }

    /// An identity log with these device certs, in order.
    pub fn log_with(&self, certs: &[DeviceCert]) -> Vec<SignedEnvelope> {
        let mut log = vec![self.inception()];
        for cert in certs {
            let head = log.last().unwrap();
            let (prev, seq) = (head.id, head.envelope.seq + 1);
            let facts = IdentityFacts::DeviceCert(cert.clone());
            log.push(sign_identity(
                &self.root(),
                &facts,
                Some(self.id()),
                Some(prev),
                seq,
                TS,
            ));
        }
        log
    }

    /// The usual log: every device an app key allowed everything but `sync`.
    pub fn log(&self) -> Vec<SignedEnvelope> {
        self.log_plus(&[])
    }

    /// The usual log, then these extra certs.
    pub fn log_plus(&self, extra: &[DeviceCert]) -> Vec<SignedEnvelope> {
        let mut certs: Vec<DeviceCert> = (0..DEVICES)
            .map(|n| {
                let mut cert = self.cert(DeviceKind::App, &ALL_ACTIONS);
                cert.device_pub = self.device(n).public_key();
                cert
            })
            .collect();
        certs.extend_from_slice(extra);
        self.log_with(&certs)
    }

    /// The usual log, then these entries (say, a device revoke or a retire).
    pub fn log_then(&self, more: &[IdentityFacts]) -> Vec<SignedEnvelope> {
        let mut log = self.log();
        for facts in more {
            let head = log.last().unwrap();
            let (prev, seq) = (head.id, head.envelope.seq + 1);
            log.push(sign_identity(
                &self.root(),
                facts,
                Some(self.id()),
                Some(prev),
                seq,
                TS,
            ));
        }
        log
    }

    /// Their usual log, then one `id.profile` per name, newest last.
    /// Returns the log and each profile's body.
    pub fn log_with_profiles(&self, names: &[&str]) -> (Vec<SignedEnvelope>, Vec<Vec<u8>>) {
        let mut log = self.log();
        let mut bodies = Vec::new();
        for (n, name) in names.iter().enumerate() {
            let body = Body {
                nonce: [u8::try_from(n).unwrap(); 16],
                content: Value::Map(vec![(Value::Uint(0), Value::Text(name.to_string()))]),
            }
            .encode()
            .unwrap();
            let head = log.last().unwrap();
            let envelope = Envelope {
                version: ENVELOPE_V1,
                log: Some(self.id()),
                entry_type: IdentityFacts::Profile.entry_type().to_string(),
                type_version: 1,
                author: Some(self.id()),
                signer: self.root().public_key(),
                alg: SIG_ED25519,
                seq: head.envelope.seq + 1,
                prev: Some(head.id),
                parents: vec![head.id],
                ts: TS,
                facts: IdentityFacts::Profile.to_value(),
                body_hash: Some(Id::hash_of(&body)),
                body_len: u32::try_from(body.len()).unwrap(),
            };
            log.push(sign_envelope(envelope, &self.root()).unwrap());
            bodies.push(body);
        }
        (log, bodies)
    }

    /// The ID of the cert for device `n` in their usual log.
    pub fn cert_id(&self, n: u8) -> Id {
        self.log()[usize::from(n) + 1].id
    }

    /// A cert for their device key.
    pub fn cert(&self, kind: DeviceKind, actions: &[Action]) -> DeviceCert {
        DeviceCert {
            device_pub: self.key().public_key(),
            kind,
            label: "device".to_string(),
            journals: JournalScope::All,
            actions: actions.to_vec(),
            expires: u64::MAX,
        }
    }
}

/// Everyone's usual identity state.
pub fn everyone() -> Identities {
    [ALICE, BOB, CAROL, DAVE, MALLORY, ERIN]
        .iter()
        .map(|p| (p.id(), build_identity(&p.id(), &p.log()).unwrap()))
        .collect()
}

pub const ALICE: Person = Person(1);
pub const BOB: Person = Person(2);
pub const CAROL: Person = Person(3);
pub const DAVE: Person = Person(4);
pub const MALLORY: Person = Person(5);

pub fn knobs() -> Knobs {
    Knobs {
        protocol: 2,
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

/// Builds a journal like honest clients would, keeping each signer's chain.
#[derive(Clone)]
pub struct Journal {
    pub entries: Vec<SignedEnvelope>,
    pub bodies: Bodies,
    pub identities: Identities,
    /// The next fresh device for each person.
    next_device: std::collections::BTreeMap<u8, u8>,
}

impl Journal {
    /// Alice founds it; Alice and Bob are admins.
    pub fn new() -> Journal {
        Journal::with_knobs(knobs())
    }

    /// Like `new`, but members graduate at once, for tests about other rules.
    pub fn without_probation() -> Journal {
        let mut k = knobs();
        k.probation_posts = 0;
        Journal::with_knobs(k)
    }

    pub fn with_knobs(knobs: Knobs) -> Journal {
        Journal::with_admins(&[ALICE.id(), BOB.id()], knobs)
    }

    /// Alice founds it with these admins (she must be one of them).
    pub fn with_admins(admins: &[Id], knobs: Knobs) -> Journal {
        let facts = JournalFacts::Genesis {
            admins: admins.to_vec(),
            knobs,
            parent: None,
        };
        let mut journal = Journal {
            entries: Vec::new(),
            bodies: Bodies::new(),
            identities: everyone(),
            next_device: std::collections::BTreeMap::new(),
        };
        let content = words_for(&facts, "RC Hobbyist Forum");
        journal.push(ALICE, &facts, &[], content);
        journal
    }

    pub fn id(&self) -> Id {
        self.entries[0].id
    }

    /// A fork of this journal at `split`, founded by `who`. It holds the
    /// parent's history up to the split, as a peer would.
    pub fn fork(&self, who: Person, admins: &[Id], knobs: Knobs, split: &[Id]) -> Journal {
        let parent = Parent {
            journal: self.id(),
            split: split.to_vec(),
            kind: ParentKind::Fork,
        };
        self.fork_with(who, admins, knobs, parent)
    }

    /// Like `fork`, with exactly this `parent` field.
    pub fn fork_with(&self, who: Person, admins: &[Id], knobs: Knobs, parent: Parent) -> Journal {
        let history = self.history_up_to(&parent.split);
        let facts = JournalFacts::Genesis {
            admins: admins.to_vec(),
            knobs,
            parent: Some(parent),
        };
        let mut fork = Journal {
            entries: Vec::new(),
            bodies: self.bodies.clone(),
            identities: self.identities.clone(),
            next_device: self.next_device.clone(),
        };
        let content = words_for(&facts, "RC Hobbyist Forum, forked");
        fork.push(who, &facts, &[], content);
        fork.entries.extend(history);
        fork
    }

    /// A successor of this journal (SPEC §7.2), founded by `who` with these
    /// admins: its genesis, then these snapshot parts, numbered here. It
    /// holds only the entries the parts carry, as a newcomer would.
    pub fn successor(
        &self,
        who: Person,
        admins: &[Id],
        split: &[Id],
        mut parts: Vec<SnapshotPart>,
    ) -> Journal {
        let of = parts.len() as u16;
        for (n, part) in parts.iter_mut().enumerate() {
            part.part = n as u16 + 1;
            part.of = of;
        }
        self.successor_with(who, admins, split, parts)
    }

    /// Like `successor`, with the parts exactly as given.
    pub fn successor_with(
        &self,
        who: Person,
        admins: &[Id],
        split: &[Id],
        parts: Vec<SnapshotPart>,
    ) -> Journal {
        let facts = JournalFacts::Genesis {
            admins: admins.to_vec(),
            knobs: knobs(),
            parent: Some(Parent {
                journal: self.id(),
                split: split.to_vec(),
                kind: ParentKind::Successor,
            }),
        };
        let mut next = Journal {
            entries: Vec::new(),
            bodies: self.bodies.clone(),
            identities: self.identities.clone(),
            next_device: self.next_device.clone(),
        };
        let key = next.fresh_device(who);
        let content = words_for(&facts, "RC Hobbyist Forum, Vol. 2");
        let genesis = next.push_signed(who, &key, &facts, &[], content);
        let mut before = genesis;
        let mut carried = Vec::new();
        for (n, part) in parts.into_iter().enumerate() {
            carried.extend(part.carried.iter().copied());
            let facts = JournalFacts::Snapshot(part);
            let seq = n as u64 + 1;
            before = next.add_custom(who, &key, &facts, &[before], seq, Some(before));
        }
        for id in carried {
            if let Some(entry) = self.entries.iter().find(|e| e.id == id) {
                next.entries.push(entry.clone());
            }
        }
        next
    }

    /// The last snapshot part: new entries in a successor build on it.
    pub fn snapshot_end(&self) -> Id {
        let id = self.id();
        self.entries
            .iter()
            .filter(|e| e.envelope.log == Some(id) && e.envelope.entry_type == "journal.snapshot")
            .max_by_key(|e| e.envelope.seq)
            .unwrap()
            .id
    }

    /// These entries and everything they had seen, through older forks too.
    pub fn history_up_to(&self, split: &[Id]) -> Vec<SignedEnvelope> {
        let mut todo = split.to_vec();
        let mut found = std::collections::BTreeSet::new();
        while let Some(id) = todo.pop() {
            if !found.insert(id) {
                continue;
            }
            let Some(entry) = self.entries.iter().find(|e| e.id == id) else {
                continue;
            };
            todo.extend(links_back(entry));
        }
        self.entries
            .iter()
            .filter(|e| found.contains(&e.id))
            .cloned()
            .collect()
    }

    /// Is this entry the journal's own, not inherited?
    fn is_own(&self, entry: &SignedEnvelope) -> bool {
        let id = self.id();
        entry.id == id || entry.envelope.log == Some(id)
    }

    /// Add an entry with these parents. Returns its ID.
    pub fn add(&mut self, who: Person, facts: &JournalFacts, parents: &[Id]) -> Id {
        self.add_with_words(who, facts, parents, "words")
    }

    /// Like `add`, with this text as the body's words (if the type has a body).
    pub fn add_with_words(
        &mut self,
        who: Person,
        facts: &JournalFacts,
        parents: &[Id],
        words: &str,
    ) -> Id {
        let content = words_for(facts, words);
        self.push(who, facts, parents, content)
    }

    /// Like `add`, with exactly this body content (for bad bodies).
    pub fn add_with_content(
        &mut self,
        who: Person,
        facts: &JournalFacts,
        parents: &[Id],
        content: Value,
    ) -> Id {
        self.push(who, facts, parents, content)
    }

    /// Forget an entry's body, as if it never arrived.
    pub fn drop_body(&mut self, id: Id) {
        let hash = self.body_hash(id);
        self.bodies.remove(&hash);
    }

    pub fn body_hash(&self, id: Id) -> Id {
        let entry = self.entries.iter().find(|e| e.id == id).unwrap();
        entry.envelope.body_hash.unwrap()
    }

    fn push(&mut self, who: Person, facts: &JournalFacts, parents: &[Id], content: Value) -> Id {
        let key = self.fresh_device(who);
        self.push_signed(who, &key, facts, parents, content)
    }

    fn fresh_device(&mut self, who: Person) -> SecretKey {
        let n = self.next_device.entry(who.0).or_insert(0);
        // Device 0 is kept for tests that chain on `key()` on purpose.
        *n += 1;
        assert!(*n < DEVICES, "test person ran out of devices");
        who.device(*n)
    }

    /// Add an entry by `who`, signed by this key, chaining on that key's
    /// earlier entries like a real device.
    pub fn add_with_key(
        &mut self,
        who: Person,
        key: &SecretKey,
        facts: &JournalFacts,
        parents: &[Id],
    ) -> Id {
        let content = words_for(facts, "words");
        self.push_signed(who, key, facts, parents, content)
    }

    fn push_signed(
        &mut self,
        who: Person,
        key: &SecretKey,
        facts: &JournalFacts,
        parents: &[Id],
        content: Value,
    ) -> Id {
        let (entry, body) = self.make(who, key, facts, parents, content, None);
        self.keep(entry, body)
    }

    /// Like `add_with_key`, but with `seq` and `prev` set by hand, for tests
    /// of broken or forked chains. `prev` is not added to the parents.
    pub fn add_custom(
        &mut self,
        who: Person,
        key: &SecretKey,
        facts: &JournalFacts,
        parents: &[Id],
        seq: u64,
        prev: Option<Id>,
    ) -> Id {
        let content = words_for(facts, "words");
        self.add_custom_with_content(who, key, facts, parents, (seq, prev), content)
    }

    /// Like `add_custom`, with exactly this body content (for bad bodies).
    pub fn add_custom_with_content(
        &mut self,
        who: Person,
        key: &SecretKey,
        facts: &JournalFacts,
        parents: &[Id],
        chain: (u64, Option<Id>),
        content: Value,
    ) -> Id {
        let (entry, body) = self.make(who, key, facts, parents, content, Some(chain));
        self.keep(entry, body)
    }

    /// Genesis names no log (its hash is the journal ID); everything else
    /// names this journal.
    fn log_for(&self, facts: &JournalFacts) -> Option<Id> {
        match facts {
            JournalFacts::Genesis { .. } => None,
            _ => Some(self.id()),
        }
    }

    fn keep(&mut self, entry: SignedEnvelope, body: Option<Body>) -> Id {
        let id = entry.id;
        self.entries.push(entry);
        if let Some(body) = body {
            let bytes = body.encode().unwrap();
            self.bodies.insert(Id::hash_of(&bytes), bytes);
        }
        id
    }

    /// Add an entry on top of the genesis only.
    pub fn add_on_genesis(&mut self, who: Person, facts: &JournalFacts) -> Id {
        let genesis = self.id();
        self.add(who, facts, &[genesis])
    }

    pub fn build(&self) -> JournalState {
        build_journal(&self.id(), &self.entries, &self.bodies, &self.identities).unwrap()
    }

    /// Each body gets its own nonce, like real clients' random ones, so two
    /// entries with the same words never share a body hash.
    fn next_nonce(&self) -> [u8; 16] {
        let count = self.entries.len() as u64;
        let digest = Id::hash_of(&count.to_be_bytes()).to_bytes();
        let mut nonce = [0u8; 16];
        nonce.copy_from_slice(&digest[1..17]);
        nonce
    }

    fn make(
        &self,
        who: Person,
        key: &SecretKey,
        facts: &JournalFacts,
        parents: &[Id],
        content: Value,
        chain: Option<(u64, Option<Id>)>,
    ) -> (SignedEnvelope, Option<Body>) {
        let mine: Vec<&SignedEnvelope> = self
            .entries
            .iter()
            .filter(|e| e.envelope.signer == key.public_key() && self.is_own(e))
            .collect();
        let mut parents = parents.to_vec();
        let (seq, prev) = match chain {
            Some(by_hand) => by_hand,
            None => {
                let prev = mine.last().map(|e| e.id);
                // A real client has always seen its own last entry.
                if let Some(prev) = prev
                    && !parents.contains(&prev)
                {
                    parents.push(prev);
                }
                (mine.len() as u64, prev)
            }
        };
        // Any words given (like a mod's note) make a body, even if optional.
        let has_note = matches!(&content, Value::Map(pairs) if !pairs.is_empty());
        let has_body = needs_body(facts) || has_note;
        let body = Body {
            nonce: self.next_nonce(),
            content,
        };
        let envelope = Envelope {
            version: ENVELOPE_V1,
            log: self.log_for(facts),
            entry_type: facts.entry_type().to_string(),
            type_version: 1,
            author: Some(who.id()),
            signer: key.public_key(),
            alg: SIG_ED25519,
            seq,
            prev,
            parents,
            ts: TS,
            facts: facts.to_value(),
            body_hash: has_body.then(|| body.hash().unwrap()),
            body_len: if has_body {
                u32::try_from(body.encode().unwrap().len()).unwrap()
            } else {
                0
            },
        };
        let signed = sign_envelope(envelope, key).unwrap();
        (signed, has_body.then_some(body))
    }
}

fn text(s: &str) -> Value {
    Value::Text(s.to_string())
}

/// Good words for each type, with `main` as the main text.
pub fn words_for(facts: &JournalFacts, main: &str) -> Value {
    let pairs = match facts {
        JournalFacts::Genesis { .. } => vec![(0, text(main)), (1, text(""))],
        JournalFacts::Knobs(_) => vec![(0, text(main))],
        JournalFacts::TopicCreate { .. } => {
            vec![(0, text("General")), (1, text(main)), (2, Value::Uint(1))]
        }
        JournalFacts::TopicUpdate { .. } => vec![(0, text("Renamed"))],
        JournalFacts::PostCreate { .. } => vec![(0, text("A post")), (1, text(main))],
        JournalFacts::CommentCreate { .. } => vec![(0, text(main))],
        JournalFacts::ContentEdit { .. } => vec![(1, text(main))],
        _ => Vec::new(),
    };
    Value::Map(
        pairs
            .into_iter()
            .map(|(k, v)| (Value::Uint(k), v))
            .collect(),
    )
}

fn needs_body(facts: &JournalFacts) -> bool {
    match facts {
        JournalFacts::Genesis { .. }
        | JournalFacts::TopicCreate { .. }
        | JournalFacts::PostCreate { .. }
        | JournalFacts::CommentCreate { .. }
        | JournalFacts::ContentEdit { .. } => true,
        JournalFacts::Knobs(changes) => changes.is_empty(),
        JournalFacts::TopicUpdate {
            post_rights,
            archived,
            ..
        } => post_rights.is_none() && archived.is_none(),
        JournalFacts::InviteCreate { .. }
        | JournalFacts::MemberAdmit { .. }
        | JournalFacts::ModApprove { .. }
        | JournalFacts::InviteRevoke { .. }
        | JournalFacts::MemberRevoke { .. }
        | JournalFacts::MemberLeave { .. }
        | JournalFacts::StarSet { .. }
        | JournalFacts::ContentDelete { .. }
        | JournalFacts::ModPin { .. }
        | JournalFacts::ModLock { .. }
        | JournalFacts::ModMove { .. }
        | JournalFacts::ModHide { .. }
        | JournalFacts::ModPrune { .. }
        | JournalFacts::Archive { .. }
        | JournalFacts::Snapshot(_)
        | JournalFacts::RoleGrant { .. }
        | JournalFacts::RoleRevoke { .. }
        | JournalFacts::QuorumPropose { .. }
        | JournalFacts::QuorumApprove { .. }
        | JournalFacts::QuorumCancel { .. } => false,
    }
}

/// The secret behind invite number `n`.
pub fn invite_secret(n: u8) -> [u8; 32] {
    [100 + n; 32]
}

pub fn new_invite(n: u8, uses: u16) -> JournalFacts {
    JournalFacts::InviteCreate {
        invite_pub: invite_key(&invite_secret(n)).public_key(),
        uses,
    }
}

/// An admit for `who`, signed with invite number `n`'s key.
pub fn admit_with(journal: Id, invite: Id, n: u8, who: Person) -> JournalFacts {
    let sig = invite_key(&invite_secret(n)).sign_invite(&journal, &who.id());
    JournalFacts::MemberAdmit {
        invite: Some(InviteProof { invite, sig }),
    }
}

pub fn join_request() -> JournalFacts {
    JournalFacts::MemberAdmit { invite: None }
}

pub fn approve(target: Id) -> JournalFacts {
    JournalFacts::ModApprove { target }
}

pub fn knobs_with_admission(admission: Admission) -> Knobs {
    let mut k = knobs();
    k.admission = admission;
    k
}

pub fn set_quota(n: u16) -> JournalFacts {
    JournalFacts::Knobs(KnobChanges {
        invite_quota: Some(n),
        ..KnobChanges::default()
    })
}

pub fn set_probation(n: u16) -> JournalFacts {
    JournalFacts::Knobs(KnobChanges {
        probation_posts: Some(n),
        ..KnobChanges::default()
    })
}

pub fn new_topic(rights: PostRights) -> JournalFacts {
    JournalFacts::TopicCreate {
        post_rights: rights,
    }
}

pub fn update_topic(topic: Id, rights: Option<PostRights>, archived: Option<bool>) -> JournalFacts {
    JournalFacts::TopicUpdate {
        topic,
        post_rights: rights,
        archived,
    }
}

/// Every order (and duplicates) must give exactly the same state.
pub fn assert_same_in_any_order(journal: &Journal) -> JournalState {
    let want = journal.build();
    let mut reversed = journal.entries.clone();
    reversed.reverse();
    assert_eq!(
        build_journal(
            &journal.id(),
            &reversed,
            &journal.bodies,
            &journal.identities
        )
        .unwrap(),
        want
    );
    for seed in 0..50 {
        let order = shuffled(&journal.entries, seed);
        let state =
            build_journal(&journal.id(), &order, &journal.bodies, &journal.identities).unwrap();
        assert_eq!(state, want, "seed {seed}");
    }
    // The incremental checker must agree, whatever order entries come in.
    for seed in [7, 8] {
        let order = shuffled(&journal.entries, seed);
        let fast = super::same::checker_fed(journal, &order);
        super::same::assert_same_meaning(&fast, &want, &format!("checker, seed {seed}"));
    }
    let mut doubled = journal.entries.clone();
    doubled.extend(shuffled(&journal.entries, 99));
    assert_eq!(
        build_journal(
            &journal.id(),
            &doubled,
            &journal.bodies,
            &journal.identities
        )
        .unwrap(),
        want
    );
    want
}

pub fn rejected_error(state: &JournalState, id: Id) -> Option<journal_core::JournalError> {
    state
        .rejected
        .iter()
        .find(|(rejected, _)| *rejected == id)
        .map(|(_, error)| *error)
}

pub const ERIN: Person = Person(6);

pub fn revoke_member(target: Person, branch: bool) -> JournalFacts {
    JournalFacts::MemberRevoke {
        target: target.id(),
        reason: ReasonCode::Spam,
        sweep: Sweep::None,
        branch,
    }
}

pub fn leave() -> JournalFacts {
    JournalFacts::MemberLeave {
        delete_content: false,
        cut: Vec::new(),
    }
}

pub fn revoke_invite(invite: Id, reason: Option<ReasonCode>) -> JournalFacts {
    JournalFacts::InviteRevoke { invite, reason }
}

pub fn new_post(topic: Id) -> JournalFacts {
    JournalFacts::PostCreate { topic }
}

pub fn comment(post: Id) -> JournalFacts {
    JournalFacts::CommentCreate { post }
}

pub fn edit(target: Id) -> JournalFacts {
    JournalFacts::ContentEdit { target }
}

pub fn star(post: Id, on: bool) -> JournalFacts {
    JournalFacts::StarSet { post, on }
}

pub fn delete(target: Id) -> JournalFacts {
    JournalFacts::ContentDelete { target }
}

pub fn leave_and_delete() -> JournalFacts {
    JournalFacts::MemberLeave {
        delete_content: true,
        cut: Vec::new(),
    }
}

pub fn pin(post: Id, position: Option<u16>) -> JournalFacts {
    JournalFacts::ModPin {
        post,
        position,
        reason: position.map(|_| ReasonCode::Rules),
    }
}

pub fn lock(post: Id, locked: bool) -> JournalFacts {
    JournalFacts::ModLock {
        post,
        locked,
        reason: locked.then_some(ReasonCode::Rules),
    }
}

pub fn move_post(post: Id, to_topic: Id) -> JournalFacts {
    JournalFacts::ModMove {
        post,
        to_topic,
        reason: ReasonCode::OffTopic,
    }
}

pub fn hide(target: Id, hidden: bool) -> JournalFacts {
    JournalFacts::ModHide {
        target,
        hidden,
        reason: hidden.then_some(ReasonCode::OffTopic),
    }
}

pub fn prune(target: Id) -> JournalFacts {
    JournalFacts::ModPrune {
        target,
        reason: ReasonCode::Spam,
    }
}

pub fn revoke_with_sweep(target: Person, sweep: Sweep, branch: bool) -> JournalFacts {
    JournalFacts::MemberRevoke {
        target: target.id(),
        reason: ReasonCode::Spam,
        sweep,
        branch,
    }
}

pub fn grant_mod(target: Person) -> JournalFacts {
    JournalFacts::RoleGrant {
        target: target.id(),
        role: Role::Mod,
        quorum: None,
    }
}

pub fn remove_mod(target: Person) -> JournalFacts {
    JournalFacts::RoleRevoke {
        target: target.id(),
        role: Role::Mod,
        reason: Some(ReasonCode::Other),
        quorum: None,
    }
}

/// `who` steps down from `role`.
pub fn step_down(who: Person, role: Role) -> JournalFacts {
    JournalFacts::RoleRevoke {
        target: who.id(),
        role,
        reason: None,
        quorum: None,
    }
}

/// Fill in approvals for a quorum action: each approver signs with their app key.
pub fn approved(journal: Id, facts: JournalFacts, approvers: &[Person]) -> JournalFacts {
    let digest = quorum_digest(facts.entry_type(), &facts.to_value()).unwrap();
    let approvals: Vec<Approval> = approvers
        .iter()
        .map(|p| Approval {
            admin: p.id(),
            signer: p.key().public_key(),
            sig: p.key().sign_approval(&journal, facts.entry_type(), &digest),
        })
        .collect();
    with_approvals(facts, approvals)
}

/// Swap in these approvals, keeping everything else.
pub fn with_approvals(facts: JournalFacts, approvals: Vec<Approval>) -> JournalFacts {
    match facts {
        JournalFacts::RoleGrant {
            target,
            role,
            quorum,
        } => JournalFacts::RoleGrant {
            target,
            role,
            quorum: quorum.map(|q| Quorum {
                nonce: q.nonce,
                approvals,
            }),
        },
        JournalFacts::RoleRevoke {
            target,
            role,
            reason,
            quorum,
        } => JournalFacts::RoleRevoke {
            target,
            role,
            reason,
            quorum: quorum.map(|q| Quorum {
                nonce: q.nonce,
                approvals,
            }),
        },
        JournalFacts::Archive {
            successor,
            snapshot,
            final_heads,
            quorum,
        } => JournalFacts::Archive {
            successor,
            snapshot,
            final_heads,
            quorum: Quorum {
                nonce: quorum.nonce,
                approvals,
            },
        },
        other => other,
    }
}

/// "Archive at these heads", with nonce `n` and no approvals yet.
pub fn archive(final_heads: &[Id], n: u8) -> JournalFacts {
    JournalFacts::Archive {
        successor: None,
        snapshot: None,
        final_heads: final_heads.to_vec(),
        quorum: Quorum {
            nonce: [n; 16],
            approvals: Vec::new(),
        },
    }
}

/// "Make `target` an admin", with nonce `n` and no approvals yet.
pub fn add_admin(target: Person, n: u8) -> JournalFacts {
    JournalFacts::RoleGrant {
        target: target.id(),
        role: Role::Admin,
        quorum: Some(Quorum {
            nonce: [n; 16],
            approvals: Vec::new(),
        }),
    }
}

/// "Remove `target` as admin", with nonce `n` and no approvals yet.
pub fn remove_admin(target: Person, n: u8) -> JournalFacts {
    JournalFacts::RoleRevoke {
        target: target.id(),
        role: Role::Admin,
        reason: Some(ReasonCode::Other),
        quorum: Some(Quorum {
            nonce: [n; 16],
            approvals: Vec::new(),
        }),
    }
}
