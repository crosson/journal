//! Founding a journal from the app's wizard (SPEC §6.8). It makes
//! ordinary entries: the genesis with your choices, then the template.

use journal_core::Seed;
use journal_core::journal::{Admission, Knobs, Visibility};

use crate::error::DaemonError;
use crate::home::Home;
use crate::journals::{self, OpenJournal};
use crate::topics::classic_template;

/// What the journal starts with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Template {
    /// An Admin topic with pinned, locked Rules, and a General topic.
    Classic,
    /// Nothing: add your own topics.
    Blank,
}

/// How many posts a new member makes with a mod's OK before they post
/// freely (SPEC §6.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Probation {
    Light,
    Standard,
    Strict,
}

impl Probation {
    pub fn posts(self) -> u16 {
        match self {
            Probation::Light => 1,
            Probation::Standard => 3,
            Probation::Strict => 10,
        }
    }
}

/// Everything the wizard asks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub name: String,
    pub description: String,
    pub template: Template,
    pub private: bool,
    pub admission: Admission,
    pub probation: Probation,
}

/// Found the journal, with a fresh identity for you as its admin.
pub fn found(home: &Home, seed: &Seed, plan: &Plan) -> Result<OpenJournal, DaemonError> {
    // Anyone may walk into an open journal, so it can't be private.
    if plan.private && plan.admission == Admission::Open {
        return Err(DaemonError::OpenAndPrivate);
    }
    let mut knobs = Knobs::defaults();
    knobs.admission = plan.admission;
    knobs.probation_posts = plan.probation.posts();
    if plan.private {
        knobs.visibility = Visibility::Private;
    }
    let name = plan.name.trim();
    let description = plan.description.trim();
    let mut open = journals::create_with(home, seed, name, description, knobs, None)?;
    if plan.template == Template::Classic {
        classic_template(&mut open.writer())?;
    }
    Ok(open)
}
