//! How a list of posts is asked for: `?sort=newest&start=50`. Anything odd
//! falls back to the usual list.

use journal_daemon::read::{Sort, StarWindow};

/// Each sort's name in a link, and on the page (SPEC §5.2).
pub const SORTS: [(Sort, &str, &str); 6] = [
    (Sort::LatestActivity, "latest", "Latest activity"),
    (Sort::NewestPost, "newest", "Newest posts"),
    (
        Sort::MostStars(StarWindow::Week),
        "stars-week",
        "Most stars this week",
    ),
    (
        Sort::MostStars(StarWindow::Month),
        "stars-month",
        "Most stars this month",
    ),
    (
        Sort::MostStars(StarWindow::AllTime),
        "stars-all",
        "Most stars of all time",
    ),
    (Sort::MostComments, "comments", "Most comments"),
];

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Listing {
    pub sort: Sort,
    /// How many posts to skip.
    pub start: u32,
}

impl Listing {
    pub fn read(query: Option<&str>) -> Listing {
        let mut listing = Listing::default();
        for pair in query.unwrap_or("").split('&') {
            match pair.split_once('=') {
                Some(("sort", name)) => listing.sort = sort_named(name),
                Some(("start", number)) => listing.start = number.parse().unwrap_or(0),
                _ => {}
            }
        }
        listing
    }

    /// As a query, like "?sort=newest&start=50". Plain text, not yet HTML.
    pub fn query(&self) -> String {
        let name = SORTS.iter().find(|s| s.0 == self.sort).map_or("", |s| s.1);
        format!("?sort={name}&start={}", self.start)
    }
}

fn sort_named(name: &str) -> Sort {
    SORTS
        .iter()
        .find(|s| s.1 == name)
        .map_or(Sort::default(), |s| s.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_sort_reads_back() {
        for (sort, _, _) in SORTS {
            let listing = Listing { sort, start: 50 };
            let query = listing.query();
            assert_eq!(Listing::read(query.strip_prefix('?')), listing);
        }
    }

    #[test]
    fn odd_queries_give_the_usual_list() {
        for odd in [
            "",
            "&&",
            "sort",
            "sort=worst",
            "start=-1",
            "start=99999999999999",
            "x=y",
        ] {
            assert_eq!(Listing::read(Some(odd)), Listing::default(), "{odd}");
        }
        assert_eq!(Listing::read(None), Listing::default());
    }
}
