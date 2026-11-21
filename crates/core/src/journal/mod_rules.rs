//! Rules and state for pin, lock, and move (SPEC §6.2). Any mod may undo any
//! mod's action; admins deal with mods who squabble.

use crate::error::JournalError;
use crate::id::Id;
use crate::journal::content_rules::require_live_post;
use crate::journal::facts::JournalFacts;
use crate::journal::past::Past;
use crate::journal::settings::Settings;
use crate::journal::state::JournalState;
use crate::registry::MOD_PIN;

/// Pin, lock, and move all need a mod and a post that isn't deleted.
pub fn check_post_action(
    state: &JournalState,
    settings: &Settings,
    past: &Past,
    author: &Id,
    post: &Id,
) -> Result<(), JournalError> {
    require_mod(settings, author)?;
    require_live_post(state, past, post)
}

/// A move also needs a topic. Moving into an archived topic is fine: an
/// archived topic only refuses new posts.
pub fn check_move(
    state: &JournalState,
    settings: &Settings,
    past: &Past,
    author: &Id,
    post: &Id,
    to_topic: &Id,
) -> Result<(), JournalError> {
    check_post_action(state, settings, past, author, post)?;
    match settings.topic(to_topic) {
        Some(_) => Ok(()),
        None => Err(JournalError::UnknownTopic),
    }
}

pub fn require_mod(settings: &Settings, author: &Id) -> Result<(), JournalError> {
    match settings.can_moderate(author) {
        true => Ok(()),
        false => Err(JournalError::NotMod),
    }
}

impl JournalState {
    /// The topic a post is in now: where it was made, or where it was last moved.
    pub fn post_topic(&self, post: &Id, past: &Past) -> Option<Id> {
        let made_in = match self.content_in(post, past) {
            Some((JournalFacts::PostCreate { topic }, _)) => *topic,
            _ => return None,
        };
        let moves = self.post_changes(post, past, |facts| match facts {
            JournalFacts::ModMove { to_topic, .. } => Some(*to_topic),
            _ => None,
        });
        Some(self.latest(&moves).unwrap_or(made_in))
    }

    /// The pin position, or None if not pinned.
    pub fn pin_position(&self, post: &Id, past: &Past) -> Option<u16> {
        let mut pins = self.post_changes(post, past, |facts| match facts {
            JournalFacts::ModPin { position, .. } => Some(*position),
            _ => None,
        });
        pins.extend(self.snapshot_pin(post, past));
        self.latest(&pins).flatten()
    }

    /// A successor's snapshot pins count as made by its last part, so a
    /// later unpin wins (SPEC §7.3).
    fn snapshot_pin(&self, post: &Id, past: &Past) -> Option<(Id, Option<u16>)> {
        let snapshot = self.snapshot.as_ref()?;
        if !self.in_past(past, &snapshot.end) {
            return None;
        }
        let pin = snapshot.pinned.iter().find(|pin| pin.post == *post)?;
        Some((snapshot.end, Some(pin.position)))
    }

    pub fn is_locked(&self, post: &Id, past: &Past) -> bool {
        let locks = self.post_changes(post, past, |facts| match facts {
            JournalFacts::ModLock { locked, .. } => Some(*locked),
            _ => None,
        });
        self.latest(&locks).unwrap_or(false)
    }

    /// Pinned posts in a topic: by position, then lower hash first.
    pub fn pinned_in(&self, topic: &Id, past: &Past) -> Vec<Id> {
        let mut pinned_posts: std::collections::BTreeSet<Id> = self
            .of_type_in(MOD_PIN, past)
            .filter_map(|(_, e)| match e.facts {
                JournalFacts::ModPin { post, .. } => Some(post),
                _ => None,
            })
            .collect();
        if let Some(snapshot) = &self.snapshot {
            pinned_posts.extend(snapshot.pinned.iter().map(|pin| pin.post));
        }
        let mut pinned: Vec<(u16, Id)> = pinned_posts
            .iter()
            .filter(|id| self.post_topic(id, past) == Some(*topic))
            .filter_map(|id| self.pin_position(id, past).map(|at| (at, *id)))
            .collect();
        pinned.sort();
        pinned.into_iter().map(|(_, id)| id).collect()
    }

    /// Every change in `past` that `pick` finds for this post.
    fn post_changes<T>(
        &self,
        post: &Id,
        past: &Past,
        pick: impl Fn(&JournalFacts) -> Option<T>,
    ) -> Vec<(Id, T)> {
        self.pointing_in(*post, past)
            .filter(|(_, e)| {
                matches!(
                    e.facts,
                    JournalFacts::ModPin { .. }
                        | JournalFacts::ModLock { .. }
                        | JournalFacts::ModMove { .. }
                )
            })
            .filter_map(|(id, e)| pick(&e.facts).map(|value| (id, value)))
            .collect()
    }
}
