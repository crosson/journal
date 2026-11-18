//! Helpers for building journals in tests.

use journal_core::cbor::Value;
use journal_core::journal::{
    Admission, Bodies, InviteProof, JournalFacts, JournalState, KnobChanges, Knobs, PostRights,
    ReasonCode, Role, Sweep, Visibility, build_journal,
};
use journal_core::registry::{ENVELOPE_V1, SIG_ED25519};
use journal_core::{Body, Envelope, Id, SecretKey, SignedEnvelope, invite_key, sign_envelope};

use super::identity::shuffled;

pub const TS: u64 = 1_700_000_000_000;

/// A test person: an identity ID and one device key.
#[derive(Clone, Copy)]
pub struct Person(pub u8);

impl Person {
    pub fn id(&self) -> Id {
        Id::hash_of(&[b'p', self.0])
    }

    pub fn key(&self) -> SecretKey {
        SecretKey::from_bytes(&[self.0; 32])
    }
}

pub const ALICE: Person = Person(1);
pub const BOB: Person = Person(2);
pub const CAROL: Person = Person(3);
pub const DAVE: Person = Person(4);
pub const MALLORY: Person = Person(5);

pub fn knobs() -> Knobs {
    Knobs {
        protocol: 1,
        visibility: Visibility::Public,
        admission: Admission::Invite,
        invite_quota: 5,
        probation_posts: 3,
        probation_approval: true,
        post_max_bytes: 32 * 1024,
        archive_warn_bytes: 256 * 1024 * 1024,
    }
}

/// Builds a journal like honest clients would, keeping each signer's chain.
pub struct Journal {
    pub entries: Vec<SignedEnvelope>,
    pub bodies: Bodies,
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
        let facts = JournalFacts::Genesis {
            admins: vec![ALICE.id(), BOB.id()],
            knobs,
            parent: None,
        };
        let mut journal = Journal {
            entries: Vec::new(),
            bodies: Bodies::new(),
        };
        let content = words_for(&facts, "RC Hobbyist Forum");
        journal.push(ALICE, &facts, None, &[], content);
        journal
    }

    pub fn id(&self) -> Id {
        self.entries[0].id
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
        self.push(who, facts, Some(self.id()), parents, content)
    }

    /// Like `add`, with exactly this body content (for bad bodies).
    pub fn add_with_content(
        &mut self,
        who: Person,
        facts: &JournalFacts,
        parents: &[Id],
        content: Value,
    ) -> Id {
        self.push(who, facts, Some(self.id()), parents, content)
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

    fn push(
        &mut self,
        who: Person,
        facts: &JournalFacts,
        log: Option<Id>,
        parents: &[Id],
        content: Value,
    ) -> Id {
        let (entry, body) = self.make(who, facts, log, parents, content);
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
        build_journal(&self.id(), &self.entries, &self.bodies).unwrap()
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
        facts: &JournalFacts,
        log: Option<Id>,
        parents: &[Id],
        content: Value,
    ) -> (SignedEnvelope, Option<Body>) {
        let key = who.key();
        let mine: Vec<&SignedEnvelope> = self
            .entries
            .iter()
            .filter(|e| e.envelope.signer == key.public_key())
            .collect();
        let prev = mine.last().map(|e| e.id);
        // Any words given (like a mod's note) make a body, even if optional.
        let has_note = matches!(&content, Value::Map(pairs) if !pairs.is_empty());
        let has_body = needs_body(facts) || has_note;
        let body = Body {
            nonce: self.next_nonce(),
            content,
        };
        let envelope = Envelope {
            version: ENVELOPE_V1,
            log,
            entry_type: facts.entry_type().to_string(),
            type_version: 1,
            author: Some(who.id()),
            signer: key.public_key(),
            alg: SIG_ED25519,
            seq: mine.len() as u64,
            prev,
            parents: parents.to_vec(),
            ts: TS,
            facts: facts.to_value(),
            body_hash: has_body.then(|| body.hash().unwrap()),
            body_len: if has_body {
                u32::try_from(body.encode().unwrap().len()).unwrap()
            } else {
                0
            },
        };
        let signed = sign_envelope(envelope, &key).unwrap();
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
        | JournalFacts::RoleGrant { .. }
        | JournalFacts::RoleRevoke { .. } => false,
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
        build_journal(&journal.id(), &reversed, &journal.bodies).unwrap(),
        want
    );
    for seed in 0..50 {
        let order = shuffled(&journal.entries, seed);
        let state = build_journal(&journal.id(), &order, &journal.bodies).unwrap();
        assert_eq!(state, want, "seed {seed}");
    }
    let mut doubled = journal.entries.clone();
    doubled.extend(shuffled(&journal.entries, 99));
    assert_eq!(
        build_journal(&journal.id(), &doubled, &journal.bodies).unwrap(),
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
