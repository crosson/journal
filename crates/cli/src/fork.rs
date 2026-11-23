//! Forking a journal (SPEC §7.1): a new journal that keeps the members and
//! history, with you as its admin.

use journal_core::journal::{Admission, JournalFacts, Parent, ParentKind, Visibility};
use journal_store::JournalStore;

use crate::error::CliError;
use journal_daemon::Home;
use journal_daemon::journals::{
    self, OpenJournal, folder_for, my_ids, save_local_files, sign_genesis,
};
use journal_daemon::write::choose_parents;

/// Fork `which` at its latest entries, named `name`. You keep the identity
/// you use there, so your old posts are still yours to edit or delete.
/// Knobs are copied; `private` makes the fork private.
pub fn fork(home: &Home, which: &str, name: &str, private: bool) -> Result<OpenJournal, CliError> {
    let OpenJournal {
        store: parent,
        me,
        identities,
    } = journals::open(home, which)?;
    let state = parent.state();
    let mut knobs = state.current().knobs;
    if private {
        knobs.visibility = Visibility::Private;
        knobs.admission = Admission::Invite;
    }
    let split = choose_parents(state, parent.placed(), None);
    let facts = JournalFacts::Genesis {
        admins: vec![me.id],
        knobs,
        parent: Some(Parent {
            journal: parent.id(),
            split,
            kind: ParentKind::Fork,
        }),
    };
    let (genesis, body) = sign_genesis(&me, &facts, name)?;
    let folder = folder_for(home, &genesis.id);
    let owners = my_ids(home)?;
    let store = JournalStore::create_fork(&folder, &genesis, &body, &parent, &identities, &owners)?;
    save_local_files(&folder, &me, name)?;
    Ok(OpenJournal {
        store,
        me,
        identities,
    })
}
