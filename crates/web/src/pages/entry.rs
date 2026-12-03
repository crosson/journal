//! The write page for one post or comment: `?entry=<id>` is the app's "…"
//! menu, and `?star=<post>` or `?unstar=<post>` star it or not (SPEC §4.4). The script decides what
//! shows, since only it knows who the browser posts as.

use journal_core::Id;
use journal_core::journal::Status;
use journal_daemon::DaemonError;
use journal_daemon::hex::id_to_hex;
use journal_daemon::read;
use journal_daemon::web_mentions::to_editable;
use journal_store::JournalStore;

use super::Site;
use crate::html::escape;
use crate::shown::Shown;

/// The start of a comment, so you can see which one this is.
const START_CHARS: usize = 300;

/// One post or comment, as the page needs it.
pub struct Entry {
    pub id: Id,
    pub post: Id,
    pub post_title: String,
    pub author: Id,
    /// None for a comment.
    pub title: Option<String>,
    /// The words, with mentions as `@~name`. None unless shown, so only
    /// shown words can be edited, as in the app.
    pub words: Option<String>,
    pub deleted: bool,
}

impl Entry {
    fn is_post(&self) -> bool {
        self.id == self.post
    }
}

/// The post or comment with this ID.
pub fn find_entry(store: &JournalStore, id: &Id) -> Result<Entry, DaemonError> {
    match read::post(store, id) {
        Ok(post) => {
            let mentions: Vec<Id> = post.mentions.iter().map(|m| m.id).collect();
            return Ok(Entry {
                id: *id,
                post: *id,
                post_title: post.item.title.clone(),
                author: post.item.author,
                title: Some(post.item.title),
                words: post.words.map(|w| to_editable(&w, &mentions)),
                deleted: is_deleted(post.item.note.as_ref()),
            });
        }
        Err(DaemonError::NoSuchPost) => {}
        Err(error) => return Err(error),
    }
    let found = store.viewer().comment(id).ok_or(DaemonError::NoSuchEntry)?;
    let comment = read::comment(store, id)?.ok_or(DaemonError::NoSuchEntry)?;
    let post = read::post(store, &found.post)?;
    let mentions: Vec<Id> = comment.mentions.iter().map(|m| m.id).collect();
    Ok(Entry {
        id: *id,
        post: found.post,
        post_title: post.item.title,
        author: comment.author,
        title: None,
        words: comment.words.map(|w| to_editable(&w, &mentions)),
        deleted: is_deleted(comment.note.as_ref()),
    })
}

fn is_deleted(note: Option<&read::Note>) -> bool {
    note.is_some_and(|n| n.status == Status::Deleted)
}

/// The page's HTML. Everything is hidden until the script shows it.
/// `star`: Some(true) to star the post, Some(false) to unstar it.
pub fn entry_html(site: &Site, journal: &Shown, entry: &Entry, star: Option<bool>) -> String {
    let base = &site.path;
    let journal_hex = id_to_hex(&journal.id);
    let id = id_to_hex(&entry.id);
    let post_page = format!("{base}/j/{journal_hex}/p/{}", id_to_hex(&entry.post));
    let back = match entry.is_post() {
        true => post_page.clone(),
        false => format!("{post_page}?at={id}#c-{id}"),
    };
    let heading = match entry.is_post() {
        true => "",
        false => "Comment on ",
    };
    let start = match (entry.is_post(), &entry.words) {
        (false, Some(words)) => format!(
            "<blockquote class=\"quiet\" dir=\"auto\">{}</blockquote>\n",
            escape(&start_of(words))
        ),
        _ => String::new(),
    };
    format!(
        "<h1 dir=\"auto\">{heading}<a href=\"{post_page}\">{title}</a></h1>\n\
         {start}\
         <noscript><p>This needs JavaScript. Reading works without it.</p></noscript>\n\
         <p id=\"entry-problem\" class=\"problem\" hidden></p>\n\
         <p id=\"entry-unpaired\" hidden><span id=\"entry-unpaired-why\"></span> \
         <a href=\"{base}/j/{journal_hex}/pair\">Pair this browser</a></p>\n\
         <div id=\"entry\" data-journal=\"{journal_hex}\" data-base=\"{base}\" data-back=\"{back}\" \
         data-entry=\"{id}\" data-kind=\"{kind}\" data-author=\"{author}\" data-star=\"{star}\" \
         data-editable=\"{editable}\" data-deleted=\"{deleted}\" hidden>\n\
         <p id=\"entry-who\" class=\"quiet\"></p>\n\
         <p id=\"entry-menu\" class=\"actions\"></p>\n\
         {edit}\
         <p id=\"entry-state\" aria-live=\"polite\"></p>\n\
         </div>\n\
         <script type=\"module\" src=\"{base}/web.js\"></script>",
        title = escape(&entry.post_title),
        kind = if entry.is_post() { "post" } else { "comment" },
        author = id_to_hex(&entry.author),
        star = match star {
            Some(true) => "on",
            Some(false) => "off",
            None => "",
        },
        editable = u8::from(entry.words.is_some()),
        deleted = u8::from(entry.deleted),
        edit = edit_form(entry),
    )
}

/// The edit box, filled in. Only a post has a title.
fn edit_form(entry: &Entry) -> String {
    let Some(words) = &entry.words else {
        return String::new();
    };
    let title = match &entry.title {
        Some(title) => format!(
            "<p><label>Title<br><input id=\"edit-title\" maxlength=\"200\" required value=\"{}\"></label></p>\n",
            escape(title)
        ),
        None => String::new(),
    };
    format!(
        "<form id=\"edit\" hidden>\n{title}\
         <p><label>Words<br><textarea id=\"edit-text\" rows=\"10\" required>\n{}</textarea></label></p>\n\
         <p><button id=\"edit-save\">Save</button> <button type=\"button\" id=\"edit-cancel\">Cancel</button></p>\n\
         </form>\n",
        escape(words)
    )
}

fn start_of(words: &str) -> String {
    let mut start: String = words.chars().take(START_CHARS).collect();
    if start.len() < words.len() {
        start.push('…');
    }
    start
}
