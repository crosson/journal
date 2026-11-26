//! Usage hints: when the words don't fit a command, say how that one goes.

use crate::error::CliError;

/// Commands not inside a journal: (word, how it goes, what to explain).
pub const TOP: &[(&str, &str, Option<Hint>)] = &[
    ("init", "init", None),
    ("whoami", "whoami", None),
    ("identity", "identity new", None),
    ("journals", "journals", None),
    ("renew", "renew", None),
    ("create", "create NAME [--blank] [--private]", None),
    (
        "join",
        "join LINK [--via ADDRESS] [--lan], or join LINK DIR",
        Some(Hint::Link),
    ),
    ("import", "import DIR", Some(Hint::Dir)),
    ("serve", "serve [--lan] [--port N]", None),
];

/// Commands inside a journal. JOURNAL goes first when typed.
pub const IN_JOURNAL: &[(&str, &str, Option<Hint>)] = &[
    ("fork", "fork NAME [--private]", None),
    ("successor", "successor NAME [--carry-months N]", None),
    ("topics", "topics", None),
    ("name", "name NAME [--bio TEXT]", None),
    (
        "topic",
        "topic create TITLE [--mods-only] [--description TEXT]",
        None,
    ),
    ("list", "list [TOPIC]", Some(Hint::Topic)),
    ("show", "show POST [--reveal]", Some(Hint::Post)),
    ("search", "search TEXT", None),
    ("post", "post TOPIC TITLE [--text TEXT]", Some(Hint::Topic)),
    ("comment", "comment POST [--text TEXT]", Some(Hint::Post)),
    (
        "edit",
        "edit ID [--title TITLE] [--text TEXT]",
        Some(Hint::Id),
    ),
    ("delete", "delete ID", Some(Hint::Id)),
    ("star", "star POST", Some(Hint::Post)),
    ("unstar", "unstar POST", Some(Hint::Post)),
    ("invite", "invite [--uses N]", None),
    ("archive", "archive [--successor ID]", None),
    ("link", "link", None),
    ("export", "export DIR", Some(Hint::Dir)),
    ("sync", "sync [PEER...] [--lan]", None),
    ("approve", "approve ID", Some(Hint::Id)),
    (
        "hide",
        "hide ID --reason REASON [--note TEXT]",
        Some(Hint::Reason),
    ),
    ("unhide", "unhide ID", Some(Hint::Id)),
    (
        "prune",
        "prune ID --reason REASON [--note TEXT]",
        Some(Hint::Reason),
    ),
    (
        "pin",
        "pin POST --reason REASON [--position N]",
        Some(Hint::Reason),
    ),
    ("unpin", "unpin POST", Some(Hint::Post)),
    ("lock", "lock POST --reason REASON", Some(Hint::Reason)),
    ("unlock", "unlock POST", Some(Hint::Post)),
    ("grant-mod", "grant-mod MEMBER", Some(Hint::Member)),
    ("members", "members", None),
    ("modlog", "modlog", None),
    ("put-away", "put-away", None),
    ("bring-back", "bring-back", None),
    ("leave", "leave --sure [--delete-my-words] [--lan]", None),
    ("delete-local", "delete-local --sure", None),
];

/// The one placeholder worth explaining for a command.
#[derive(Debug, Clone, Copy)]
pub enum Hint {
    Post,
    Id,
    Topic,
    Member,
    Reason,
    Link,
    Dir,
}

impl Hint {
    fn explain(self, journal: &str) -> String {
        match self {
            Hint::Post => {
                format!("POST is the start of a post's ID, as shown by: journal {journal} list")
            }
            Hint::Id => format!(
                "ID is the start of a post's or comment's ID, as shown by: journal {journal} show POST"
            ),
            Hint::Topic => {
                format!("TOPIC is a topic's title or the start of its ID: journal {journal} topics")
            }
            Hint::Member => {
                format!("MEMBER is a ~name or the start of an ID: journal {journal} members")
            }
            Hint::Reason => "REASON is spam, off_topic, rules, or other".to_string(),
            Hint::Link => "LINK is what `journal JOURNAL invite` printed".to_string(),
            Hint::Dir => "DIR is a folder, like /tmp/usb".to_string(),
        }
    }
}

/// The error for words that fit no command, with a hint when we can tell
/// which command was meant.
pub fn explain(names: &[&str]) -> CliError {
    let said = names.join(" ");
    match guess(names) {
        Some(hint) => CliError::Usage(format!("I don't understand '{said}'\n{hint}")),
        None => CliError::Usage(format!("I don't understand '{said}' (try: journal help)")),
    }
}

fn guess(names: &[&str]) -> Option<String> {
    let first = *names.first()?;
    if let Some((_, how, hint)) = TOP.iter().find(|(word, _, _)| *word == first) {
        return Some(lines(&format!("journal {how}"), *hint, "JOURNAL"));
    }
    if let Some((_, how, hint)) = IN_JOURNAL.iter().find(|(word, _, _)| *word == first) {
        let usage = format!("journal JOURNAL {how}");
        let text = lines(&usage, *hint, "JOURNAL");
        return Some(format!("{text}\n  Put the journal's name first."));
    }
    let second = *names.get(1)?;
    let (_, how, hint) = IN_JOURNAL.iter().find(|(word, _, _)| *word == second)?;
    Some(lines(&format!("journal {first} {how}"), *hint, first))
}

fn lines(usage: &str, hint: Option<Hint>, journal: &str) -> String {
    match hint {
        Some(hint) => format!("  usage: {usage}\n  {}", hint.explain(journal)),
        None => format!("  usage: {usage}"),
    }
}
