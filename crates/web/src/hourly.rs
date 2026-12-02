//! Caps on writing, each hour (SPEC §3): for each address, and in all. A
//! count per address is kept until the hour ends, then all are forgotten.

use std::collections::BTreeMap;
use std::net::IpAddr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::limits::key_for;

const HOUR: Duration = Duration::from_secs(3600);

/// Addresses counted at most. A flood of new ones can't fill memory.
pub const MOST_ADDRESSES: usize = 10_000;

/// Why a request was turned away.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Busy {
    /// This address used up its hour.
    FromYou,
    /// The whole site did, or it counts too many addresses.
    Everyone,
}

pub struct HourlyCap {
    /// For each address. 0 means addresses aren't counted.
    pub each: u32,
    pub total: u32,
    /// Don't count this computer: a proxy here speaks for many visitors.
    pub spare_this_computer: bool,
    counts: Mutex<Counts>,
}

struct Counts {
    since: Instant,
    total: u32,
    each: BTreeMap<[u8; 8], u32>,
}

impl HourlyCap {
    pub fn new(each: u32, total: u32) -> HourlyCap {
        HourlyCap {
            each,
            total,
            spare_this_computer: true,
            counts: Mutex::new(Counts {
                since: Instant::now(),
                total: 0,
                each: BTreeMap::new(),
            }),
        }
    }

    /// Count one more from this address, if there is room.
    pub fn take(&self, address: IpAddr, now: Instant) -> Result<(), Busy> {
        let mut counts = self.counts.lock().map_err(|_| Busy::Everyone)?;
        if now.saturating_duration_since(counts.since) >= HOUR {
            counts.since = now;
            counts.total = 0;
            counts.each.clear();
        }
        if counts.total >= self.total {
            return Err(Busy::Everyone);
        }
        let spared = self.spare_this_computer && address.to_canonical().is_loopback();
        if self.each > 0 && !spared {
            let key = key_for(address);
            let full = counts.each.len() >= MOST_ADDRESSES;
            let count = match counts.each.get_mut(&key) {
                Some(count) => count,
                None if full => return Err(Busy::Everyone),
                None => counts.each.entry(key).or_insert(0),
            };
            if *count >= self.each {
                return Err(Busy::FromYou);
            }
            *count += 1;
        }
        counts.total += 1;
        Ok(())
    }

    /// How many addresses are counted now. Tests look at it.
    pub fn addresses(&self) -> usize {
        self.counts.lock().map_or(0, |c| c.each.len())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn ip(text: &str) -> IpAddr {
        text.parse().unwrap()
    }

    #[test]
    fn each_address_gets_so_many_an_hour() {
        let cap = HourlyCap::new(2, 100);
        let now = Instant::now();
        assert_eq!(cap.take(ip("1.2.3.4"), now), Ok(()));
        assert_eq!(cap.take(ip("1.2.3.4"), now), Ok(()));
        assert_eq!(cap.take(ip("::ffff:1.2.3.4"), now), Err(Busy::FromYou));
        assert_eq!(cap.take(ip("1.2.3.5"), now), Ok(()));
        let later = now + HOUR;
        assert_eq!(cap.take(ip("1.2.3.4"), later), Ok(()));
        assert_eq!(cap.addresses(), 1, "the old hour is forgotten");
    }

    #[test]
    fn an_ipv6_home_counts_once() {
        let cap = HourlyCap::new(1, 100);
        let now = Instant::now();
        assert_eq!(cap.take(ip("2001:db8:1:2::1"), now), Ok(()));
        assert_eq!(cap.take(ip("2001:db8:1:2::9"), now), Err(Busy::FromYou));
        assert_eq!(cap.take(ip("2001:db8:1:3::1"), now), Ok(()));
    }

    #[test]
    fn the_whole_site_has_a_cap_too() {
        let cap = HourlyCap::new(5, 3);
        let now = Instant::now();
        for n in 0..3 {
            assert_eq!(cap.take(ip(&format!("9.9.9.{n}")), now), Ok(()));
        }
        assert_eq!(cap.take(ip("9.9.9.9"), now), Err(Busy::Everyone));
        // This computer is spared its own count, but not the site's.
        assert_eq!(cap.take(ip("127.0.0.1"), now), Err(Busy::Everyone));
    }

    #[test]
    fn this_computer_is_spared_unless_told_not_to() {
        let mut cap = HourlyCap::new(1, 100);
        let now = Instant::now();
        assert_eq!(cap.take(ip("127.0.0.1"), now), Ok(()));
        assert_eq!(cap.take(ip("::1"), now), Ok(()));
        cap.spare_this_computer = false;
        assert_eq!(cap.take(ip("127.0.0.1"), now), Ok(()));
        assert_eq!(cap.take(ip("127.0.0.1"), now), Err(Busy::FromYou));
    }

    #[test]
    fn it_counts_only_so_many_addresses() {
        let cap = HourlyCap::new(1, u32::MAX);
        let now = Instant::now();
        for n in 0..MOST_ADDRESSES {
            let address = IpAddr::from([10, (n >> 16) as u8, (n >> 8) as u8, n as u8]);
            assert_eq!(cap.take(address, now), Ok(()));
        }
        assert_eq!(cap.take(ip("8.8.8.8"), now), Err(Busy::Everyone));
        assert_eq!(cap.addresses(), MOST_ADDRESSES);
    }
}
