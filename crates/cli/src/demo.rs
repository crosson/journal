//! `journal demo NAME`: a fake journal to try the app with. A month of
//! made-up posts, comments, and stars by a few made-up people, plus a
//! pinned post, a hidden one, a locked one, an edit, and a delete.
//! The made-up people's keys are thrown away. For testing only.

use journal_core::cbor::Value;
use journal_core::fields::id_value;
use journal_core::journal::{Admission, JournalFacts, Knobs, PostRights, ReasonCode};
use journal_core::registry::{comment_words_key, edit_words_key, post_words_key, topic_words_key};
use journal_core::{Id, SecretKey, Seed};
use journal_daemon::Home;
use journal_daemon::journals::{self, OpenJournal};
use journal_daemon::me::{sign_identity, sign_profile};
use journal_daemon::settings::{self, Settings};
use journal_daemon::sign::{now_ms, random_32};
use journal_daemon::write::{Writer, write_at};
use journal_store::IdentityStore;

use crate::demo_debate::{self, Reply};
use crate::demo_text::{BODIES, COMMENTS, NAMES, RULES, TITLES, TOPICS};
use crate::error::CliError;

const MINUTE: u64 = 60 * 1000;
const HOUR: u64 = 60 * MINUTE;
const DAY: u64 = 24 * HOUR;
const DAYS_BACK: u64 = 30;
/// Posts with activity in these last days start unread.
const UNREAD_DAYS: u64 = 3;
const PEOPLE: usize = NAMES.len();
/// "You" are person 0, the admin. The made-up people are 1 to PEOPLE.
const YOU: usize = 0;

/// What `make` made.
pub struct Made {
    pub journal: Id,
    pub people: usize,
    pub posts: usize,
    pub comments: usize,
    pub stars: usize,
}

struct Person {
    id: Id,
    device: SecretKey,
}

/// Picks the same "random" words every run; only keys and IDs differ.
struct Dice(u64);

impl Dice {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: usize) -> usize {
        let n = u64::try_from(n.max(1)).unwrap_or(u64::MAX);
        usize::try_from(self.next() % n).unwrap_or(0)
    }

    fn up_to(&mut self, most: u64) -> u64 {
        self.next() % most.max(1)
    }
}

enum Event {
    Post {
        n: usize,
        topic: usize,
        author: usize,
    },
    Comment {
        post: usize,
        author: usize,
        quote: bool,
    },
    Star {
        post: usize,
        by: usize,
    },
}

struct Timed {
    time: u64,
    event: Event,
}

/// A post as written: its ID and author.
struct Written {
    id: Id,
    author: usize,
    comments: Vec<(Id, usize)>,
}

pub fn make(home: &Home, seed: &Seed, name: &str) -> Result<Made, CliError> {
    let end = now_ms().saturating_sub(2 * HOUR);
    let start = end.saturating_sub(DAYS_BACK * DAY);
    let mut open = journals::create_with(
        home,
        seed,
        name,
        "A made-up forum about small drones.",
        open_knobs(),
        Some(start),
    )?;
    let people = make_people(home, &mut open)?;
    let mut clock = start;
    let mut at = |step: u64| {
        clock += step;
        clock
    };
    let topics = make_topics(&mut open, &people, &mut at)?;
    for who in 1..=PEOPLE {
        let admit = JournalFacts::MemberAdmit { invite: None };
        write(&mut open, &people, who, &admit, None, at(MINUTE))?;
    }
    let mut dice = Dice(0x5eed_1234_abcd_0042);
    let events = plan(&mut dice, start + DAY, end);
    let mut posts: Vec<Option<Written>> = Vec::new();
    let mut made = Made {
        journal: open.store.id(),
        people: PEOPLE,
        posts: 0,
        comments: 0,
        stars: 0,
    };
    for timed in events {
        play(
            &mut open, &people, &topics, &mut posts, &mut made, &mut dice, timed,
        )?;
    }
    if let Some(general) = topics.first() {
        let start = end.saturating_sub(2 * DAY);
        made.comments += debate(&mut open, &people, general, start)?;
        made.posts += 1;
    }
    finish(&mut open, &people, &posts, end)?;
    first_look(home, &made.journal, topics.first(), end)?;
    Ok(made)
}

/// A long, marked-up thread with links, quotes, and mentions, over the
/// last two days. Returns how many comments it has.
fn debate(
    open: &mut OpenJournal,
    people: &[Person],
    topic: &Id,
    start: u64,
) -> Result<usize, CliError> {
    let mentions = ids_of(open, people, demo_debate::MENTIONS);
    let mut words = post_words(demo_debate::TITLE, demo_debate::BODY);
    if let Value::Map(pairs) = &mut words {
        pairs.push(id_list(post_words_key::MENTIONS, &mentions));
    }
    let facts = JournalFacts::PostCreate { topic: *topic };
    let post = write(
        open,
        people,
        demo_debate::AUTHOR,
        &facts,
        Some(words),
        start,
    )?;
    let mut time = start;
    let mut last: Option<Id> = None;
    for (n, reply) in demo_debate::REPLIES.iter().enumerate() {
        time += 2 * HOUR + u64::try_from(n % 3).unwrap_or(0) * HOUR;
        let id = debate_reply(open, people, post, reply, last, time)?;
        last = Some(id);
    }
    Ok(demo_debate::REPLIES.len())
}

fn debate_reply(
    open: &mut OpenJournal,
    people: &[Person],
    post: Id,
    reply: &Reply,
    last: Option<Id>,
    time: u64,
) -> Result<Id, CliError> {
    let quotes: Vec<Id> = last.filter(|_| reply.quote_last).into_iter().collect();
    let mut words = comment_words(reply.text, &quotes);
    let mentions = ids_of(open, people, reply.mentions);
    if let Value::Map(pairs) = &mut words
        && !mentions.is_empty()
    {
        pairs.push(id_list(comment_words_key::MENTIONS, &mentions));
    }
    let facts = JournalFacts::CommentCreate { post };
    write(open, people, reply.author, &facts, Some(words), time)
}

/// Identity IDs for people by number: 0 is you.
fn ids_of(open: &OpenJournal, people: &[Person], who: &[usize]) -> Vec<Id> {
    who.iter()
        .filter_map(|n| match n.checked_sub(1) {
            None => Some(open.me.id),
            Some(i) => people.get(i).map(|p| p.id),
        })
        .collect()
}

fn id_list(key: u64, ids: &[Id]) -> (Value, Value) {
    let ids = ids.iter().map(id_value).collect();
    (Value::Uint(key), Value::Array(ids))
}

/// Your settings for a first look: the last few days unread, so dots
/// show, and the first topic's drawer open.
fn first_look(home: &Home, journal: &Id, topic: Option<&Id>, end: u64) -> Result<(), CliError> {
    let mut mine = Settings::fresh(end.saturating_sub(UNREAD_DAYS * DAY));
    if let Some(topic) = topic {
        mine.set_drawer(topic, true);
    }
    settings::save(&journals::folder_for(home, journal), &mine)?;
    Ok(())
}

/// Anyone may join and post at once, so the made-up people need no invite.
fn open_knobs() -> Knobs {
    let mut knobs = Knobs::defaults();
    knobs.admission = Admission::Open;
    knobs.probation_posts = 0;
    knobs.probation_approval = false;
    knobs
}

/// Made-up people with throwaway keys. Their logs go in the shared
/// identity folder, so the journal can check their entries.
fn make_people(home: &Home, open: &mut OpenJournal) -> Result<Vec<Person>, CliError> {
    let store = IdentityStore::open(&home.identities_dir())?;
    let mut people = Vec::new();
    for (name, bio) in NAMES {
        let root = SecretKey::from_bytes(&random_32()?);
        let next = SecretKey::from_bytes(&random_32()?).public_key();
        let device = SecretKey::from_bytes(&random_32()?);
        let log = sign_identity(&root, &next, &device)?;
        for entry in &log {
            store.add(entry)?;
        }
        if let (Some(name), Some(head)) = (name, log.last()) {
            let (profile, body) = sign_profile(&root, &log[0].id, head, Some(name), Some(bio))?;
            store.add(&profile)?;
            store.add_profile(&log[0].id, &body)?;
        }
        people.push(Person {
            id: log[0].id,
            device,
        });
    }
    open.identities = store.load_all()?;
    Ok(people)
}

/// Admin (with a pinned, locked rules post), then the topics in TOPICS.
fn make_topics(
    open: &mut OpenJournal,
    people: &[Person],
    at: &mut impl FnMut(u64) -> u64,
) -> Result<Vec<Id>, CliError> {
    let admin = topic(
        open,
        people,
        "Admin",
        "News and rules from the admins.",
        0,
        at,
    )?;
    let words = post_words("Rules", RULES);
    let rules = write(
        open,
        people,
        YOU,
        &JournalFacts::PostCreate { topic: admin },
        Some(words),
        at(MINUTE),
    )?;
    let pin = JournalFacts::ModPin {
        post: rules,
        position: Some(1),
        reason: Some(ReasonCode::Rules),
    };
    write(open, people, YOU, &pin, None, at(MINUTE))?;
    let lock = JournalFacts::ModLock {
        post: rules,
        locked: true,
        reason: Some(ReasonCode::Rules),
    };
    write(open, people, YOU, &lock, None, at(MINUTE))?;
    let mut topics = Vec::new();
    for (order, (title, about, _)) in TOPICS.iter().enumerate() {
        let order = u64::try_from(order + 1).unwrap_or(0);
        topics.push(topic(open, people, title, about, order, at)?);
    }
    Ok(topics)
}

fn topic(
    open: &mut OpenJournal,
    people: &[Person],
    title: &str,
    about: &str,
    order: u64,
    at: &mut impl FnMut(u64) -> u64,
) -> Result<Id, CliError> {
    let rights = if order == 0 {
        PostRights::Mods
    } else {
        PostRights::Members
    };
    let words = Value::Map(vec![
        text(topic_words_key::TITLE, title),
        text(topic_words_key::DESCRIPTION, about),
        (Value::Uint(topic_words_key::ORDER), Value::Uint(order)),
    ]);
    let facts = JournalFacts::TopicCreate {
        post_rights: rights,
    };
    write(open, people, YOU, &facts, Some(words), at(MINUTE))
}

/// Every post, comment, and star, in time order.
fn plan(dice: &mut Dice, start: u64, end: u64) -> Vec<Timed> {
    let mut events = Vec::new();
    let mut n = 0;
    for (topic, (_, _, count)) in TOPICS.iter().enumerate() {
        for _ in 0..*count {
            let time = start + dice.up_to(end.saturating_sub(start + DAY));
            let author = dice.below(PEOPLE + 1);
            events.push(Timed {
                time,
                event: Event::Post { n, topic, author },
            });
            plan_replies(dice, &mut events, n, author, time, end);
            n += 1;
        }
    }
    events.sort_by_key(|timed| timed.time);
    events
}

fn plan_replies(
    dice: &mut Dice,
    events: &mut Vec<Timed>,
    post: usize,
    author: usize,
    time: u64,
    end: u64,
) {
    let mut later = time;
    for count in 0..dice.below(8) {
        later += 10 * MINUTE + dice.up_to(DAY / 2);
        if later >= end {
            break;
        }
        events.push(Timed {
            time: later,
            event: Event::Comment {
                post,
                author: dice.below(PEOPLE + 1),
                quote: count > 0 && dice.below(4) == 0,
            },
        });
    }
    for by in 0..=PEOPLE {
        let when = time + HOUR + dice.up_to(2 * DAY);
        if by != author && when < end && dice.below(3) == 0 {
            events.push(Timed {
                time: when,
                event: Event::Star { post, by },
            });
        }
    }
}

fn play(
    open: &mut OpenJournal,
    people: &[Person],
    topics: &[Id],
    posts: &mut Vec<Option<Written>>,
    made: &mut Made,
    dice: &mut Dice,
    timed: Timed,
) -> Result<(), CliError> {
    match timed.event {
        Event::Post { n, topic, author } => {
            let title = TITLES[dice.below(TITLES.len())];
            let words = post_words(title, BODIES[dice.below(BODIES.len())]);
            let facts = JournalFacts::PostCreate {
                topic: topics[topic],
            };
            let id = write(open, people, author, &facts, Some(words), timed.time)?;
            if posts.len() <= n {
                posts.resize_with(n + 1, || None);
            }
            posts[n] = Some(Written {
                id,
                author,
                comments: Vec::new(),
            });
            made.posts += 1;
        }
        Event::Comment {
            post,
            author,
            quote,
        } => {
            let Some(Some(written)) = posts.get_mut(post) else {
                return Ok(());
            };
            let quotes: Vec<Id> = match written.comments.last() {
                Some((last, _)) if quote => vec![*last],
                _ => Vec::new(),
            };
            let words = comment_words(COMMENTS[dice.below(COMMENTS.len())], &quotes);
            let facts = JournalFacts::CommentCreate { post: written.id };
            let id = write(open, people, author, &facts, Some(words), timed.time)?;
            written.comments.push((id, author));
            made.comments += 1;
        }
        Event::Star { post, by } => {
            let Some(Some(written)) = posts.get(post) else {
                return Ok(());
            };
            let facts = JournalFacts::StarSet {
                post: written.id,
                on: true,
            };
            write(open, people, by, &facts, None, timed.time)?;
            made.stars += 1;
        }
    }
    Ok(())
}

/// A few things that make a forum look lived in: a pin, a hide, a lock,
/// an edit, and a deleted comment.
fn finish(
    open: &mut OpenJournal,
    people: &[Person],
    posts: &[Option<Written>],
    end: u64,
) -> Result<(), CliError> {
    let written: Vec<&Written> = posts.iter().flatten().collect();
    let mut time = end;
    let mut at = || {
        time += MINUTE;
        time
    };
    if let Some(post) = written.first() {
        let pin = JournalFacts::ModPin {
            post: post.id,
            position: Some(1),
            reason: Some(ReasonCode::Rules),
        };
        write(open, people, YOU, &pin, None, at())?;
    }
    if let Some(post) = written.get(3) {
        let hide = JournalFacts::ModHide {
            target: post.id,
            hidden: true,
            reason: Some(ReasonCode::Spam),
        };
        write(open, people, YOU, &hide, None, at())?;
    }
    if let Some(post) = written.get(7) {
        let lock = JournalFacts::ModLock {
            post: post.id,
            locked: true,
            reason: Some(ReasonCode::OffTopic),
        };
        write(open, people, YOU, &lock, None, at())?;
    }
    if let Some(post) = written.get(1) {
        let words = Value::Map(vec![text(
            edit_words_key::BODY,
            "Edited: I found the answer myself. Thanks anyway!",
        )]);
        let edit = JournalFacts::ContentEdit { target: post.id };
        write(open, people, post.author, &edit, Some(words), at())?;
    }
    let first_comment = written.iter().find_map(|p| p.comments.first());
    if let Some((comment, author)) = first_comment {
        let delete = JournalFacts::ContentDelete { target: *comment };
        write(open, people, *author, &delete, None, at())?;
    }
    Ok(())
}

/// Sign as person `who` at `time` and add it.
fn write(
    open: &mut OpenJournal,
    people: &[Person],
    who: usize,
    facts: &JournalFacts,
    words: Option<Value>,
    time: u64,
) -> Result<Id, CliError> {
    let id = match who.checked_sub(1).and_then(|i| people.get(i)) {
        None => write_at(&mut open.writer(), facts, words, Some(time))?,
        Some(person) => {
            let mut writer = Writer {
                store: &mut open.store,
                identities: &open.identities,
                author: person.id,
                device: &person.device,
            };
            write_at(&mut writer, facts, words, Some(time))?
        }
    };
    Ok(id)
}

fn post_words(title: &str, body: &str) -> Value {
    Value::Map(vec![
        text(post_words_key::TITLE, title),
        text(post_words_key::BODY, body),
    ])
}

fn comment_words(body: &str, quotes: &[Id]) -> Value {
    let mut pairs = vec![text(comment_words_key::BODY, body)];
    if !quotes.is_empty() {
        let ids = quotes.iter().map(id_value).collect();
        pairs.push((Value::Uint(comment_words_key::QUOTES), Value::Array(ids)));
    }
    Value::Map(pairs)
}

fn text(key: u64, words: &str) -> (Value, Value) {
    (Value::Uint(key), Value::Text(words.to_string()))
}
