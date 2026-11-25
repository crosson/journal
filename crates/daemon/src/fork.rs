//! Forking a journal (SPEC §7.1, §7.4): a new journal that keeps the
//! members and history, with fresh admins. You keep the identity you use
//! in the parent, so your old posts are still yours to edit or delete.

use journal_core::Id;
use journal_core::journal::{
    Admission, Identities, JournalFacts, Parent, ParentKind, Role, Visibility,
};
use journal_store::JournalStore;

use crate::error::DaemonError;
use crate::home::Home;
use crate::journals::{OpenJournal, folder_for, my_ids, save_local_files, sign_genesis};
use crate::me::MyIdentity;
use crate::write::{choose_parents, write_entry};

/// What the fork wizard asks (SPEC §7.4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForkPlan {
    pub name: String,
    /// Make it private. A fork of a private journal is always private.
    pub private: bool,
    /// Members of the parent to make admins with you.
    pub co_admins: Vec<Id>,
    /// Make the parent's mods mods again in the fork.
    pub keep_mods: bool,
}

/// Fork `parent` at its latest entries. Knobs are copied. Returns the new
/// journal, open.
pub fn fork(
    home: &Home,
    parent: &JournalStore,
    me: MyIdentity,
    identities: Identities,
    plan: &ForkPlan,
) -> Result<OpenJournal, DaemonError> {
    let state = parent.state();
    let mut knobs = state.current().knobs;
    if plan.private {
        knobs.visibility = Visibility::Private;
        // Anyone may walk into an open journal, so a private one can't be.
        if knobs.admission == Admission::Open {
            knobs.admission = Admission::Invite;
        }
    }
    let members = parent.viewer().members();
    let mut admins = vec![me.id];
    for id in &plan.co_admins {
        if !members.iter().any(|m| m.identity == *id) {
            return Err(DaemonError::NotAMember);
        }
        if !admins.contains(id) {
            admins.push(*id);
        }
    }
    let split = choose_parents(state, parent.placed(), None);
    let facts = JournalFacts::Genesis {
        admins: admins.clone(),
        knobs,
        parent: Some(Parent {
            journal: parent.id(),
            split,
            kind: ParentKind::Fork,
        }),
    };
    let name = plan.name.trim();
    let (genesis, body) = sign_genesis(&me, &facts, name, None)?;
    let folder = folder_for(home, &genesis.id);
    let owners = my_ids(home)?;
    let store = JournalStore::create_fork(&folder, &genesis, &body, parent, &identities, &owners)?;
    save_local_files(&folder, &me, name)?;
    let mut open = OpenJournal {
        store,
        me,
        identities,
    };
    if plan.keep_mods {
        let mods = members
            .iter()
            .filter(|m| m.role == Some(Role::Mod) && !admins.contains(&m.identity));
        for member in mods {
            let grant = JournalFacts::RoleGrant {
                target: member.identity,
                role: Role::Mod,
                quorum: None,
            };
            write_entry(&mut open, &grant, None)?;
        }
    }
    Ok(open)
}
