//! Leaving a journal (SPEC §6): a signed `member.leave`. Unlike deleting
//! it from this computer, everyone hears about it.

use std::collections::BTreeMap;

use journal_core::journal::{JournalFacts, LeaveCut};
use journal_core::{Id, PublicKey};
use journal_store::JournalStore;

/// A leave by `me`. Its cut is each of your devices' last entry here, so
/// everyone agrees which of your entries count. With `delete_content`,
/// your posts and comments go too.
pub fn leave_facts(store: &JournalStore, me: &Id, delete_content: bool) -> JournalFacts {
    let journal = store.id();
    let mut last: BTreeMap<PublicKey, u64> = BTreeMap::new();
    for entry in store.placed() {
        let own = entry.id == journal || entry.envelope.log == Some(journal);
        if !own || entry.envelope.author != Some(*me) {
            continue;
        }
        let seq = last.entry(entry.envelope.signer).or_insert(0);
        *seq = (*seq).max(entry.envelope.seq);
    }
    let cut = last
        .into_iter()
        .map(|(signer, seq)| LeaveCut { signer, seq })
        .collect();
    JournalFacts::MemberLeave {
        delete_content,
        cut,
    }
}

/// Are you the last admin? Then nobody can run the journal after you go.
pub fn last_admin(store: &JournalStore, me: &Id) -> bool {
    let settings = store.state().current();
    settings.is_admin(me) && settings.admins.len() == 1
}
