//! Rotating to your next root key (SPEC §4.1, §4.6): the next key from your
//! seed signs it, and the hash of its public half must match what the log
//! promised. Then the old root is dead: it can't sign anything that counts.

use journal_core::identity::IdentityFacts;
use journal_core::{Id, Seed, next_root_hash, root_key};
use journal_store::IdentityStore;

use crate::devices::read_log;
use crate::error::DaemonError;
use crate::home::Home;
use crate::me::{MyIdentity, identity_draft, root_number};
use crate::sign::sign_draft;

/// Rotate `me` to its next root key. Returns the rotation's entry ID.
pub fn rotate(home: &Home, seed: &Seed, me: &MyIdentity) -> Result<Id, DaemonError> {
    let (log, state) = read_log(home, me)?;
    let now = root_number(seed, me.branch, &state.root).ok_or(DaemonError::BadMeFile(me.branch))?;
    let new_root = root_key(seed, me.branch, now + 1);
    if next_root_hash(&new_root.public_key()) != state.next_root_hash {
        return Err(DaemonError::BadMeFile(me.branch));
    }
    let after = root_key(seed, me.branch, now + 2).public_key();
    let facts = IdentityFacts::Rotate {
        new_root_pub: new_root.public_key(),
        next_root_hash: next_root_hash(&after),
    };
    let head = log
        .iter()
        .find(|e| e.id == state.head)
        .ok_or(DaemonError::BadMeFile(me.branch))?;
    let draft = identity_draft(
        &facts,
        Some(me.id),
        Some(head.id),
        state.head_seq.saturating_add(1),
        head.envelope.ts,
    );
    let entry = sign_draft(draft, &new_root)?.entry;
    IdentityStore::open(&home.identities_dir())?.add(&entry)?;
    Ok(entry.id)
}
