// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use journal_core::Id;
use journal_core::journal::{CommentView, JournalView, PostRights, PostView, Status, TopicView};
use journal_store::{CommentOrder, Index, Page, PostOrder};

const DAY: u64 = 24 * 60 * 60 * 1000;
const NOW: u64 = 100 * DAY;
const ALL: Page = Page {
    skip: 0,
    count: 100,
};

fn id(n: u8) -> Id {
    Id::hash_of(&[n])
}

fn topic(n: u8, title: &str, order: u16) -> TopicView {
    TopicView {
        id: id(n),
        title: title.to_string(),
        description: String::new(),
        post_rights: PostRights::Members,
        archived: false,
        order,
    }
}

/// A shown post in topic 1, made at `time`, last active at `last`.
fn post(n: u8, time: u64, last: u64, stars: usize, comments: usize) -> PostView {
    PostView {
        id: id(n),
        topic: id(1),
        author: id(200),
        title: format!("post {n}"),
        words: String::new(),
        time,
        last_activity: last,
        comments,
        stars,
        pin: None,
        locked: false,
        status: Status::Shown,
    }
}

fn comment(n: u8, on: u8, time: u64) -> CommentView {
    CommentView {
        id: id(n),
        post: id(on),
        author: id(200),
        words: String::new(),
        quotes: Vec::new(),
        time,
        status: Status::Shown,
    }
}

fn index_with(posts: Vec<PostView>, comments: Vec<CommentView>) -> (tempfile::TempDir, Index) {
    let dir = tempfile::tempdir().unwrap();
    let mut index = Index::create(&dir.path().join("index.db")).unwrap();
    let view = JournalView {
        topics: vec![topic(1, "General", 0), topic(2, "Admin", 1)],
        posts,
        comments,
        members: Vec::new(),
        mod_log: Vec::new(),
        archived: None,
    };
    index.fill(&view).unwrap();
    (dir, index)
}

fn titles(index: &Index, order: PostOrder) -> Vec<String> {
    index
        .post_rows(Some(&id(1)), order, NOW, ALL)
        .unwrap()
        .into_iter()
        .map(|p| p.title)
        .collect()
}

#[test]
fn latest_activity_puts_the_busiest_post_first() {
    let (_dir, index) = index_with(
        vec![
            post(10, DAY, 5 * DAY, 0, 0),
            post(11, 2 * DAY, 2 * DAY, 0, 0),
            post(12, 3 * DAY, 9 * DAY, 0, 0),
        ],
        Vec::new(),
    );
    assert_eq!(
        titles(&index, PostOrder::LatestActivity),
        ["post 12", "post 10", "post 11"]
    );
}

#[test]
fn newest_goes_by_when_the_post_was_made() {
    let (_dir, index) = index_with(
        vec![
            post(10, DAY, 9 * DAY, 0, 0),
            post(11, 3 * DAY, 3 * DAY, 0, 0),
            post(12, 2 * DAY, 2 * DAY, 0, 0),
        ],
        Vec::new(),
    );
    assert_eq!(
        titles(&index, PostOrder::Newest),
        ["post 11", "post 12", "post 10"]
    );
}

#[test]
fn a_future_time_gets_no_boost() {
    // The post with the higher ID claims a far-future time. Capped at now,
    // it ties with the other post, and the lower ID wins the tie.
    let (low, high) = if id(10) < id(11) { (10, 11) } else { (11, 10) };
    let (_dir, index) = index_with(
        vec![
            post(high, NOW + 50 * DAY, NOW + 50 * DAY, 0, 0),
            post(low, NOW, NOW, 0, 0),
        ],
        Vec::new(),
    );
    let expected = [format!("post {low}"), format!("post {high}")];
    assert_eq!(titles(&index, PostOrder::Newest), expected);
    assert_eq!(titles(&index, PostOrder::LatestActivity), expected);
}

#[test]
fn most_stars_counts_only_posts_made_in_the_window() {
    let (_dir, index) = index_with(
        vec![
            post(10, NOW - 30 * DAY, NOW, 50, 0),
            post(11, NOW - 2 * DAY, NOW - 2 * DAY, 3, 0),
            post(12, NOW - DAY, NOW - DAY, 7, 0),
        ],
        Vec::new(),
    );
    let week = PostOrder::MostStars {
        since: NOW - 7 * DAY,
    };
    assert_eq!(titles(&index, week), ["post 12", "post 11"]);
    let all_time = PostOrder::MostStars { since: 0 };
    assert_eq!(titles(&index, all_time), ["post 10", "post 12", "post 11"]);
}

#[test]
fn most_comments_puts_the_longest_talk_first() {
    let (_dir, index) = index_with(
        vec![
            post(10, DAY, DAY, 0, 2),
            post(11, DAY, DAY, 0, 9),
            post(12, DAY, DAY, 0, 4),
        ],
        Vec::new(),
    );
    assert_eq!(
        titles(&index, PostOrder::MostComments),
        ["post 11", "post 12", "post 10"]
    );
}

#[test]
fn pinned_posts_are_listed_apart_by_position() {
    let mut first = post(10, DAY, DAY, 0, 0);
    first.pin = Some(2);
    let mut second = post(11, DAY, DAY, 0, 0);
    second.pin = Some(1);
    let (_dir, index) = index_with(vec![first, second, post(12, DAY, DAY, 0, 0)], Vec::new());
    let pinned: Vec<String> = index
        .pinned_rows(Some(&id(1)))
        .unwrap()
        .into_iter()
        .map(|p| p.title)
        .collect();
    assert_eq!(pinned, ["post 11", "post 10"]);
    assert_eq!(titles(&index, PostOrder::LatestActivity), ["post 12"]);
}

#[test]
fn deleted_posts_drop_out_and_removed_ones_stay_as_markers() {
    let mut deleted = post(10, DAY, DAY, 0, 0);
    deleted.status = Status::Deleted;
    let mut pruned = post(11, DAY, DAY, 0, 0);
    pruned.status = Status::Pruned;
    let (_dir, index) = index_with(vec![deleted, pruned], Vec::new());
    let rows = index
        .post_rows(Some(&id(1)), PostOrder::LatestActivity, NOW, ALL)
        .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].status, Status::Pruned);
}

#[test]
fn pages_cover_the_list_without_gaps() {
    let posts: Vec<PostView> = (10..20)
        .map(|n| post(n, DAY, u64::from(n) * DAY, 0, 0))
        .collect();
    let (_dir, index) = index_with(posts, Vec::new());
    let mut seen = Vec::new();
    for skip in [0, 4, 8] {
        let page = Page { skip, count: 4 };
        let rows = index
            .post_rows(Some(&id(1)), PostOrder::LatestActivity, NOW, page)
            .unwrap();
        seen.extend(rows.into_iter().map(|p| p.title));
    }
    let expected: Vec<String> = (10..20).rev().map(|n| format!("post {n}")).collect();
    assert_eq!(seen, expected);
}

#[test]
fn no_topic_lists_every_topic() {
    let mut other = post(11, DAY, DAY, 0, 0);
    other.topic = id(2);
    let (_dir, index) = index_with(vec![post(10, DAY, DAY, 0, 0), other], Vec::new());
    let rows = index
        .post_rows(None, PostOrder::LatestActivity, NOW, ALL)
        .unwrap();
    assert_eq!(rows.len(), 2);
}

#[test]
fn comments_come_oldest_first_in_pages() {
    let comments = vec![
        comment(30, 10, 3 * DAY),
        comment(31, 10, DAY),
        comment(32, 10, 2 * DAY),
        comment(33, 11, DAY),
    ];
    let (_dir, index) = index_with(vec![post(10, DAY, DAY, 0, 3)], comments);
    let first = index
        .comment_rows(&id(10), NOW, Page { skip: 0, count: 2 })
        .unwrap();
    let rest = index
        .comment_rows(&id(10), NOW, Page { skip: 2, count: 2 })
        .unwrap();
    let ids: Vec<Id> = first.iter().chain(&rest).map(|c| c.id).collect();
    assert_eq!(ids, [id(31), id(32), id(30)]);

    let first = index
        .comment_rows_order(
            &id(10),
            NOW,
            Page { skip: 0, count: 2 },
            CommentOrder::NewestFirst,
        )
        .unwrap();
    let rest = index
        .comment_rows_order(
            &id(10),
            NOW,
            Page { skip: 2, count: 2 },
            CommentOrder::NewestFirst,
        )
        .unwrap();
    let ids: Vec<Id> = first.iter().chain(&rest).map(|c| c.id).collect();
    assert_eq!(ids, [id(30), id(32), id(31)]);
}

#[test]
fn topics_and_single_posts_read_back() {
    let (_dir, index) = index_with(vec![post(10, DAY, DAY, 4, 0)], Vec::new());
    let topics: Vec<String> = index
        .topic_rows()
        .unwrap()
        .into_iter()
        .map(|t| t.title)
        .collect();
    assert_eq!(topics, ["General", "Admin"], "by order, not by title");
    let row = index.post_row(&id(10)).unwrap().unwrap();
    assert_eq!((row.stars, row.status), (4, Status::Shown));
    assert!(index.post_row(&id(99)).unwrap().is_none());
}

#[test]
fn activity_counts_shown_posts_and_comments_by_age() {
    let mut held = post(14, NOW, NOW, 0, 0);
    held.status = Status::Held;
    let mut hidden = comment(23, 10, NOW);
    hidden.status = Status::Hidden;
    let (_dir, index) = index_with(
        vec![
            post(10, NOW - 40 * DAY, NOW, 0, 0),
            post(11, NOW - 10 * DAY, NOW, 0, 0),
            post(12, NOW - 2 * DAY, NOW, 0, 0),
            // A claimed future time counts as now.
            post(13, NOW + 50 * DAY, NOW, 0, 0),
            held,
        ],
        vec![
            comment(20, 10, NOW - 3 * DAY),
            comment(21, 10, NOW - DAY),
            hidden,
        ],
    );
    let found = index.activity(NOW).unwrap();
    assert_eq!(
        (found.posts, found.comments),
        (4, 2),
        "held and hidden don't count"
    );
    assert_eq!((found.posts_this_week, found.posts_this_month), (2, 3));
    assert_eq!(found.last_activity, Some(NOW));
}

#[test]
fn an_empty_journal_has_no_activity() {
    let (_dir, index) = index_with(Vec::new(), Vec::new());
    let found = index.activity(NOW).unwrap();
    assert_eq!(found, journal_store::Activity::default());
}
