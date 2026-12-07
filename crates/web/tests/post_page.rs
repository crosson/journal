// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! One post's page: its words, its comments, and what must stay off it.

#[path = "../../core/tests/common/mod.rs"]
mod common;
#[path = "../../sync/tests/support/peers.rs"]
mod peers;
mod support;

use std::sync::{Arc, Mutex};

use common::journal::{
    ALICE, BOB, CAROL, Journal, admit_with, comment as a_comment, hide, new_invite, new_post,
    new_topic, prune,
};
use journal_core::journal::{PostRights, ReasonCode};
use journal_core::{Id, Seed};
use journal_daemon::hex::id_to_hex;
use journal_daemon::journals::OpenJournal;
use journal_daemon::read::name_of;
use journal_daemon::write::write_as;
use journal_daemon::{content, me, moderate, topics};
use journal_web::names::NameCache;
use journal_web::pages::Site;
use journal_web::shown::Shown;
use support::{ask, has_status, home, new_journal, shown, site, tick};
use tempfile::TempDir;

/// A site with one journal holding one post, ready for more.
struct Club {
    _dir: TempDir,
    home: journal_daemon::Home,
    open: OpenJournal,
    post: Id,
}

impl Club {
    fn new(title: &str, words: &str) -> Club {
        let dir = tempfile::tempdir().unwrap();
        let home = home(dir.path());
        let mut open = new_journal(&home, "Club", "");
        let rights = PostRights::Members;
        let topic = topics::create_topic(&mut open.writer(), "Talk", "", rights).unwrap();
        let post = content::post(&mut open.writer(), &topic, title, words, &[]).unwrap();
        Club {
            _dir: dir,
            home,
            open,
            post,
        }
    }

    fn comment(&mut self, words: &str, quotes: &[Id], mentions: &[Id]) -> Id {
        tick();
        let post = self.post;
        content::comment(&mut self.open.writer(), &post, words, quotes, mentions).unwrap()
    }

    fn hide(&mut self, id: &Id) {
        moderate::hide(&mut self.open.writer(), id, ReasonCode::Spam).unwrap();
    }

    fn serve(self) -> Served {
        let post = self.post;
        let journal = shown(&self.home, "Club", self.open);
        Served {
            address: format!("/f/j/{}/p/{}", id_to_hex(&journal.id), id_to_hex(&post)),
            site: site("/f", vec![journal]),
            _dir: self._dir,
        }
    }
}

struct Served {
    _dir: TempDir,
    site: Arc<Site>,
    address: String,
}

impl Served {
    async fn get(&self, query: &str) -> String {
        let answer = ask(&self.site, &format!("GET {}{query}", self.address)).await;
        assert!(has_status(&answer, 200), "{answer}");
        assert!(!answer.contains("<script"), "{answer}");
        answer
    }
}

#[tokio::test]
async fn a_post_shows_its_words_and_comments_in_order() {
    let mut club = Club::new("Hello <i>all</i>", "Some **bold** <script>bad()</script>");
    club.comment("first words", &[], &[]);
    club.comment("second <img src=x> words", &[], &[]);
    let page = club.serve().get("").await;
    assert!(page.contains("<title>Hello &lt;i&gt;all&lt;/i&gt;</title>"));
    assert!(page.contains("<h2 dir=\"auto\">Hello &lt;i&gt;all&lt;/i&gt;</h2>"));
    assert!(!page.contains("<i>"));
    assert!(page.contains("<strong>bold</strong> &lt;script&gt;"));
    assert!(page.contains("2 comments"));
    let first = page.find("first words").unwrap();
    let second = page.find("second &lt;img src=x&gt; words").unwrap();
    assert!(first < second);
}

#[tokio::test]
async fn the_list_links_to_the_post() {
    let served = Club::new("Hello", "words").serve();
    let (list, _) = served.address.split_once("/p/").unwrap();
    let answer = ask(&served.site, &format!("GET {list}")).await;
    assert!(
        answer.contains(&format!("href=\"{}\"", served.address)),
        "{answer}"
    );
}

#[tokio::test]
async fn links_show_their_real_domain() {
    let page = Club::new("Hi", "[bank.example](https://evil.example/x)")
        .serve()
        .get("")
        .await;
    assert!(page.contains(">bank.example</a> (evil.example)"), "{page}");
    assert!(page.contains("rel=\"noopener noreferrer nofollow\""));
}

#[tokio::test]
async fn people_show_with_sigil_claimed_name_and_tilde_name() {
    let mut club = Club::new("Hi", "words");
    let author = club.open.me.id;
    club.comment("hey @[1] and @[2]", &[], &[author]);
    let seed = Seed::from_bytes([7; 32]);
    let name = Some("Sam <b>");
    me::set_profile(&club.home, &seed, &club.open.me, name, None).unwrap();
    let page = club.serve().get("").await;
    let person = format!("<bdi>Sam &lt;b&gt;</bdi> {}</span>", name_of(&author));
    assert!(page.contains(&person), "{page}");
    assert!(page.contains("<svg class=\"sigil\""));
    assert!(page.contains("hey @<span class=\"person\">"), "{page}");
    assert!(page.contains("and @[2]"), "no such mention: left as text");
}

#[tokio::test]
async fn quotes_are_short_plain_and_never_show_hidden_words() {
    let mut club = Club::new("Hi", "post words");
    let long = club.comment(&format!("**start** <b> {}END", "x".repeat(400)), &[], &[]);
    let rude = club.comment("rude words", &[], &[]);
    club.hide(&rude);
    let post = club.post;
    club.comment("mine", &[long, rude, post], &[]);
    let page = club.serve().get("").await;
    let quotes = &page[page.find("<blockquote").unwrap()..];
    assert!(quotes.contains("**start** &lt;b&gt; xxx"), "{quotes}");
    assert!(quotes.contains("x…") && !quotes.contains("END"));
    assert!(quotes.contains("Hidden by"));
    assert!(quotes.contains("post words"));
    assert!(!page.contains("rude words"));
}

#[tokio::test]
async fn a_hidden_comment_is_one_click_away() {
    let mut club = Club::new("Hi", "words");
    let rude = club.comment("rude words", &[], &[]);
    let other = club.comment("also rude", &[], &[]);
    club.hide(&rude);
    club.hide(&other);
    let served = club.serve();
    let page = served.get("").await;
    assert!(!page.contains("rude words") && page.contains("Hidden by"));
    assert!(page.contains(" · spam"));
    assert!(!page.contains("x-robots-tag"));
    let show = format!(
        "?start=0&amp;show={}\" rel=\"nofollow\">Show anyway",
        id_to_hex(&rude)
    );
    assert!(page.contains(&show), "{page}");

    let shown = served.get(&format!("?show={}", id_to_hex(&rude))).await;
    assert!(shown.contains("rude words") && !shown.contains("also rude"));
    assert!(shown.contains("x-robots-tag: noindex"));
}

#[tokio::test]
async fn a_hidden_post_hides_its_thread_until_asked() {
    let mut club = Club::new("Rude title", "rude words");
    club.comment("a reply", &[], &[]);
    let post = club.post;
    club.hide(&post);
    let served = club.serve();
    let page = served.get("").await;
    assert!(!page.contains("Rude title") && !page.contains("rude words"));
    assert!(!page.contains("a reply"));
    assert!(
        page.contains("thread=1\" rel=\"nofollow\">Show 1 comment<"),
        "{page}"
    );

    let thread = served.get("?thread=1").await;
    assert!(thread.contains("a reply") && !thread.contains("rude words"));
    let shown = served.get(&format!("?show={}", id_to_hex(&post))).await;
    assert!(shown.contains("Rude title") && shown.contains("rude words"));
    assert!(!shown.contains("a reply"));
}

#[tokio::test]
async fn deleted_and_pruned_words_cannot_be_shown() {
    let mut club = Club::new("Old title", "old words");
    let pruned = club.comment("pruned words", &[], &[]);
    write_as(&mut club.open.writer(), &prune(pruned), None).unwrap();
    let post = club.post;
    content::delete(&mut club.open.writer(), &post).unwrap();
    let served = club.serve();
    for query in [
        "".to_string(),
        "?thread=1".to_string(),
        format!("?thread=1&show={}", id_to_hex(&post)),
        format!("?thread=1&show={}", id_to_hex(&pruned)),
    ] {
        let page = served.get(&query).await;
        assert!(page.contains("[deleted by author]"), "{query}: {page}");
        assert!(!page.contains("Old title") && !page.contains("old words"));
        assert!(!page.contains("pruned words"), "{query}");
        assert!(!page.contains("Show anyway"), "{query}");
    }
    assert!(served.get("?thread=1").await.contains("Removed by"));
}

/// Carol is on probation: her words wait for a mod.
#[tokio::test]
async fn held_words_never_show_on_the_web() {
    let mut journal = Journal::new();
    let topic = journal.add_on_genesis(ALICE, &new_topic(PostRights::Members));
    let invite = journal.add(ALICE, &new_invite(1, 1), &[topic]);
    let admit = admit_with(journal.id(), invite, 1, CAROL);
    let carol = journal.add(CAROL, &admit, &[invite]);
    let held = journal.add_with_words(CAROL, &new_post(topic), &[carol], "spam words");
    let post = journal.add_with_words(ALICE, &new_post(topic), &[held], "fine words");
    let reply = journal.add_with_words(CAROL, &a_comment(post), &[post], "spam reply");
    let hidden = journal.add_with_words(BOB, &a_comment(post), &[reply], "rude reply");
    journal.add(ALICE, &hide(hidden, true), &[hidden]);

    let dir = tempfile::tempdir().unwrap();
    let local = peers::peer(
        &journal,
        &journal.entries[1..],
        &peers::EVERYONE,
        dir.path(),
    );
    let id = journal.id();
    let site = site(
        "",
        vec![Shown {
            id,
            name: "Club".to_string(),
            description: String::new(),
            local: Arc::new(Mutex::new(local)),
            names: NameCache::default(),
            sync_soon: None,
            announcer: None,
        }],
    );
    let base = format!("/j/{}", id_to_hex(&id));
    let list = ask(&site, &format!("GET {base}")).await;
    assert!(list.contains("Waiting for a mod"), "{list}");
    for (at, show) in [(held, held), (post, reply)] {
        for query in ["", "?thread=1", &format!("?show={}", id_to_hex(&show))] {
            let address = format!("{base}/p/{}{query}", id_to_hex(&at));
            let page = ask(&site, &format!("GET {address}")).await;
            assert!(page.contains("Waiting for a mod"), "{page}");
            assert!(!page.contains("spam words") && !page.contains("spam reply"));
        }
    }
    // The same way does show a hidden one, so the test asks rightly.
    let address = format!("{base}/p/{}?show={}", id_to_hex(&post), id_to_hex(&hidden));
    let page = ask(&site, &format!("GET {address}")).await;
    assert!(page.contains("rude reply") && page.contains("fine words"));
}

#[tokio::test]
async fn long_threads_come_in_pages() {
    let mut club = Club::new("Hi", "words");
    for n in 0..51 {
        club.comment(&format!("Comment {n:02}."), &[], &[]);
    }
    let served = club.serve();
    let first = served.get("").await;
    assert!(first.contains("Comment 00.") && !first.contains("Comment 50."));
    assert!(first.contains("?start=50\" rel=\"nofollow\">More comments"));
    let second = served.get("?start=50").await;
    assert!(second.contains("Comment 50.") && !second.contains("Comment 49."));
    assert!(second.contains("First page") && !second.contains("More comments"));
    let missing = id_to_hex(&Id::hash_of(b"missing"));
    let showing = served.get(&format!("?show={missing}")).await;
    assert!(
        showing.contains("?start=50\" rel"),
        "the next page starts with nothing shown"
    );
    served.get(&format!("?start={}", u32::MAX)).await;
    served.get("?start=x&show=zz&thread=9&%00=%22").await;
}

#[tokio::test]
async fn what_is_not_a_post_is_not_found() {
    let mut club = Club::new("Hi", "words");
    let comment = club.comment("a comment", &[], &[]);
    let served = club.serve();
    let (list, _) = served.address.split_once("/p/").unwrap();
    let missing = id_to_hex(&Id::hash_of(b"missing"));
    for end in ["zz", &missing, &id_to_hex(&comment)] {
        let answer = ask(&served.site, &format!("GET {list}/p/{end}")).await;
        assert!(has_status(&answer, 404), "{end}");
    }
}

#[tokio::test]
async fn a_new_name_shows_at_once() {
    let club = Club::new("Hi", "words");
    let home = club.home.clone();
    let mine = me::list(&home).unwrap().remove(0);
    let served = club.serve();
    assert!(!served.get("").await.contains("<bdi>"));
    for name in ["Sam", "Samuel"] {
        let seed = Seed::from_bytes([7; 32]);
        me::set_profile(&home, &seed, &mine, Some(name), None).unwrap();
        let local = &served.site.journals()[0].local;
        local.lock().unwrap().store.profile_changed();
        let page = served.get("").await;
        assert!(page.contains(&format!("<bdi>{name}</bdi>")), "{page}");
    }
}
