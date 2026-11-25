//! Posts and comments as shown.

use crate::fields::get_id_list;
use crate::id::Id;
use crate::journal::bodies::{Removal, removal};
use crate::journal::facts::JournalFacts;
use crate::registry::{comment_words_key, edit_words_key, post_words_key};

use super::{CommentView, PostView, Status, Viewer};

impl Viewer<'_> {
    /// One comment, or None if `id` isn't an accepted comment.
    pub fn comment(&self, id: &Id) -> Option<CommentView> {
        let accepted = self.state.accepted.get(id)?;
        let JournalFacts::CommentCreate { post } = &accepted.facts else {
            return None;
        };
        let status = self.status(id);
        let (words, quotes) = match status {
            Status::Deleted | Status::Pruned => (String::new(), Vec::new()),
            _ => (
                self.latest_words(id, comment_words_key::BODY),
                self.quotes(id),
            ),
        };
        Some(CommentView {
            id: *id,
            post: *post,
            author: accepted.author,
            words,
            quotes,
            time: self.time(id),
            status,
        })
    }

    /// The people a post, comment, or edit mentions (SPEC §12.1). Words,
    /// so empty once they are removed.
    pub fn mentions(&self, id: &Id) -> Vec<Id> {
        // Posts, comments, and edits all keep mentions under the same key.
        self.words(id)
            .and_then(|words| get_id_list(&words, post_words_key::MENTIONS).ok())
            .unwrap_or_default()
    }

    /// The mentions that go with the words shown: the latest edit's, or
    /// the original's if never edited. `@[n]` points into this list.
    pub fn shown_mentions(&self, id: &Id) -> Vec<Id> {
        match self.latest(&self.edits(id)) {
            Some(edit) => self.mentions(&edit),
            None => self.mentions(id),
        }
    }

    /// Did this person star the post, as of now?
    pub fn starred(&self, post: &Id, person: &Id) -> bool {
        self.state.has_starred(post, person, &self.all)
    }

    /// One post, or None if `id` isn't an accepted post.
    pub fn post(&self, id: &Id) -> Option<PostView> {
        let accepted = self.state.accepted.get(id)?;
        let JournalFacts::PostCreate { topic } = &accepted.facts else {
            return None;
        };
        let shown_times: Vec<u64> = self
            .pointing(id, |f| matches!(f, JournalFacts::CommentCreate { .. }))
            .iter()
            .filter(|comment| self.status(comment) == Status::Shown)
            .map(|comment| self.time(comment))
            .collect();
        let time = self.time(id);
        let status = self.status(id);
        let gone = matches!(status, Status::Deleted | Status::Pruned);
        Some(PostView {
            id: *id,
            topic: self.state.post_topic(id, &self.all).unwrap_or(*topic),
            author: accepted.author,
            title: if gone {
                String::new()
            } else {
                self.latest_title(id)
            },
            words: if gone {
                String::new()
            } else {
                self.latest_words(id, post_words_key::BODY)
            },
            time,
            last_activity: shown_times.iter().copied().fold(time, u64::max),
            comments: shown_times.len(),
            stars: self.state.star_count(id, &self.all),
            pin: self.state.pin_position(id, &self.all),
            locked: self.state.is_locked(id, &self.all),
            status,
        })
    }

    /// Deleted beats pruned beats hidden beats held (SPEC §9.5).
    pub fn status(&self, id: &Id) -> Status {
        match removal(self.state, id, &self.all) {
            Some(Removal::Deleted) => Status::Deleted,
            Some(Removal::Pruned) => Status::Pruned,
            None if self.state.is_hidden(id, &self.all) => Status::Hidden,
            None if self.state.is_held(id, &self.all) => Status::Held,
            None => Status::Shown,
        }
    }

    /// Accepted edits of a post or comment.
    fn edits(&self, id: &Id) -> Vec<Id> {
        self.pointing(id, |f| matches!(f, JournalFacts::ContentEdit { .. }))
    }

    /// The latest edit's words, or the original's if never edited.
    fn latest_words(&self, id: &Id, original_key: u64) -> String {
        let text = match self.latest(&self.edits(id)) {
            Some(edit) => self.text(&edit, edit_words_key::BODY),
            None => self.text(id, original_key),
        };
        text.unwrap_or_default()
    }

    /// The quotes in a comment's first words. Edits can't change them.
    fn quotes(&self, comment: &Id) -> Vec<Id> {
        self.words(comment)
            .and_then(|words| get_id_list(&words, comment_words_key::QUOTES).ok())
            .unwrap_or_default()
    }

    /// The latest edit that changed the title, or the original title.
    fn latest_title(&self, post: &Id) -> String {
        let titled: Vec<Id> = self
            .edits(post)
            .into_iter()
            .filter(|edit| self.text(edit, edit_words_key::TITLE).is_some())
            .collect();
        let text = match self.latest(&titled) {
            Some(edit) => self.text(&edit, edit_words_key::TITLE),
            None => self.text(post, post_words_key::TITLE),
        };
        text.unwrap_or_default()
    }
}
