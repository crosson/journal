//! Times for showing. They are what the author's clock said, so one in the
//! future shows as "just now" (SPEC §11).

const MINUTE: u64 = 60 * 1000;
const HOUR: u64 = 60 * MINUTE;
const DAY: u64 = 24 * HOUR;

/// Like "3h ago", or the date if it is a month old.
pub fn ago(time: u64, now: u64) -> String {
    let gap = now.saturating_sub(time);
    if gap < MINUTE {
        "just now".to_string()
    } else if gap < HOUR {
        format!("{}m ago", gap / MINUTE)
    } else if gap < DAY {
        format!("{}h ago", gap / HOUR)
    } else if gap < 30 * DAY {
        format!("{}d ago", gap / DAY)
    } else {
        date(time)
    }
}

/// Like "2026-11-30", in UTC.
fn date(time: u64) -> String {
    let mut days = time / DAY;
    // The calendar repeats every 400 years (146,097 days).
    let mut year = 1970 + 400 * (days / 146_097);
    days %= 146_097;
    while days >= days_in_year(year) {
        days -= days_in_year(year);
        year += 1;
    }
    let mut month = 1;
    while days >= days_in_month(year, month) {
        days -= days_in_month(year, month);
        month += 1;
    }
    format!("{year}-{month:02}-{:02}", days + 1)
}

fn is_leap(year: u64) -> bool {
    year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400))
}

fn days_in_year(year: u64) -> u64 {
    if is_leap(year) { 366 } else { 365 }
}

fn days_in_month(year: u64, month: u64) -> u64 {
    match month {
        2 if is_leap(year) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_how_long_ago() {
        let now = 1_000 * DAY;
        assert_eq!(ago(now, now), "just now");
        assert_eq!(ago(now + DAY, now), "just now", "a clock ahead of ours");
        assert_eq!(ago(now - 59_999, now), "just now");
        assert_eq!(ago(now - MINUTE, now), "1m ago");
        assert_eq!(ago(now - 23 * HOUR, now), "23h ago");
        assert_eq!(ago(now - 29 * DAY, now), "29d ago");
        assert_eq!(ago(0, now), "1970-01-01");
    }

    #[test]
    fn dates_match_the_calendar() {
        for (seconds, expected) in [
            (951_782_400, "2000-02-29"),
            (951_868_800, "2000-03-01"),
            (1_709_164_800, "2024-02-29"),
            (1_735_603_200, "2024-12-31"),
            (1_735_689_600, "2025-01-01"),
            (4_107_456_000, "2100-02-28"),
            (4_107_542_400, "2100-03-01"),
        ] {
            assert_eq!(date(seconds * 1000), expected);
        }
    }

    #[test]
    fn the_largest_time_is_quick() {
        assert!(date(u64::MAX).len() > 8);
    }
}
