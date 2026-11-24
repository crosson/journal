//! How long each part of a slow job took, to find what to speed up.

use std::fmt;
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct Laps {
    list: Vec<(&'static str, Duration)>,
    mark: Instant,
}

impl Laps {
    pub fn start() -> Laps {
        Laps {
            list: Vec::new(),
            mark: Instant::now(),
        }
    }

    /// Note the time since the last lap, under this name.
    pub fn lap(&mut self, name: &'static str) {
        let now = Instant::now();
        self.list
            .push((name, now.saturating_duration_since(self.mark)));
        self.mark = now;
    }

    pub fn all(&self) -> &[(&'static str, Duration)] {
        &self.list
    }

    pub fn total(&self) -> Duration {
        self.list.iter().map(|(_, took)| *took).sum()
    }
}

/// Like "read 12ms, check 300ms; total 312ms".
impl fmt::Display for Laps {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (n, (name, took)) in self.list.iter().enumerate() {
            if n > 0 {
                f.write_str(", ")?;
            }
            write!(f, "{name} {}ms", took.as_millis())?;
        }
        write!(f, "; total {}ms", self.total().as_millis())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_each_lap_in_order() {
        let mut laps = Laps::start();
        laps.lap("read");
        laps.lap("check");
        let names: Vec<&str> = laps.all().iter().map(|(name, _)| *name).collect();
        assert_eq!(names, ["read", "check"]);
        assert_eq!(laps.total(), laps.all()[0].1 + laps.all()[1].1);
    }

    #[test]
    fn shows_as_one_line() {
        let laps = Laps {
            list: vec![
                ("read", Duration::from_millis(12)),
                ("check", Duration::from_millis(300)),
            ],
            mark: Instant::now(),
        };
        assert_eq!(laps.to_string(), "read 12ms, check 300ms; total 312ms");
    }
}
