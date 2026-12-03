//! Caps on visitors (SPEC §3): how many at once, for how long, and how
//! much they may send. One connection carries one request.

use std::collections::BTreeMap;
use std::io;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::extract::connect_info::Connected;
use axum::serve::{IncomingStream, Listener};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

use crate::capped::Capped;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// Connections at once, from everyone.
    pub total: usize,
    /// Connections at once from one address. 0 means no cap.
    pub each: usize,
    /// Don't count this computer: a proxy here speaks for many visitors.
    pub spare_this_computer: bool,
    /// How long a visitor may take to ask, until we start to answer.
    pub to_ask: Duration,
    /// How long they may take to read the answer.
    pub to_read: Duration,
    /// Bytes one connection may send us.
    pub request_bytes: usize,
}

impl Default for Limits {
    fn default() -> Limits {
        Limits {
            total: 256,
            // A school or a phone network can share one address.
            each: 64,
            spare_this_computer: true,
            to_ask: Duration::from_secs(10),
            to_read: Duration::from_secs(60),
            request_bytes: 32 * 1024,
        }
    }
}

/// Takes connections, within the limits.
pub struct LimitedListener {
    inner: TcpListener,
    limits: Limits,
    room: Arc<Semaphore>,
    addresses: Addresses,
}

impl LimitedListener {
    pub fn new(inner: TcpListener, limits: Limits) -> LimitedListener {
        LimitedListener {
            inner,
            limits,
            room: Arc::new(Semaphore::new(limits.total)),
            addresses: Addresses::default(),
        }
    }

    /// Room for one more, once there is some. The listener keeps the
    /// semaphore open, so None never really comes.
    async fn room(&self) -> Option<OwnedSemaphorePermit> {
        self.room.clone().acquire_owned().await.ok()
    }

    /// A place for this address, if it needs one.
    fn place(&self, address: IpAddr) -> Result<Option<Place>, TooMany> {
        let spared = self.limits.spare_this_computer && address.to_canonical().is_loopback();
        if self.limits.each == 0 || spared {
            return Ok(None);
        }
        self.addresses.take(address, self.limits.each).map(Some)
    }
}

/// Where a visitor's connection comes from, for the hourly caps.
#[derive(Debug, Clone, Copy)]
pub struct Visitor(pub SocketAddr);

impl Connected<IncomingStream<'_, LimitedListener>> for Visitor {
    fn connect_info(stream: IncomingStream<'_, LimitedListener>) -> Visitor {
        Visitor(*stream.remote_addr())
    }
}

/// This address has all the connections it may.
#[derive(Debug)]
struct TooMany;

/// What a connection gives back when it ends.
pub struct Held {
    _room: Option<OwnedSemaphorePermit>,
    _place: Option<Place>,
}

impl Listener for LimitedListener {
    type Io = Capped<TcpStream, Held>;
    type Addr = SocketAddr;

    async fn accept(&mut self) -> (Self::Io, Self::Addr) {
        loop {
            let room = self.room().await;
            let (stream, address) = Listener::accept(&mut self.inner).await;
            let Ok(place) = self.place(address.ip()) else {
                continue;
            };
            let held = Held {
                _room: room,
                _place: place,
            };
            let Limits {
                to_ask,
                to_read,
                request_bytes,
                ..
            } = self.limits;
            let capped = Capped::new(stream, held, to_ask, to_read, request_bytes);
            return (capped, address);
        }
    }

    fn local_addr(&self) -> io::Result<SocketAddr> {
        self.inner.local_addr()
    }
}

/// How many connections each address has now.
#[derive(Clone, Default)]
struct Addresses(Arc<Mutex<BTreeMap<[u8; 8], usize>>>);

impl Addresses {
    fn take(&self, address: IpAddr, most: usize) -> Result<Place, TooMany> {
        let key = key_for(address);
        let mut counts = self.0.lock().map_err(|_| TooMany)?;
        let count = counts.entry(key).or_insert(0);
        if *count >= most {
            return Err(TooMany);
        }
        *count += 1;
        Ok(Place {
            key,
            addresses: self.clone(),
        })
    }
}

/// One home or office usually gets a whole IPv6 /64, so that counts as one.
pub(crate) fn key_for(address: IpAddr) -> [u8; 8] {
    let mut key = [0; 8];
    match address.to_canonical() {
        // No real IPv6 address starts with these bytes.
        IpAddr::V4(v4) => {
            key[0] = 1;
            key[4..].copy_from_slice(&v4.octets());
        }
        IpAddr::V6(v6) => key.copy_from_slice(&v6.octets()[..8]),
    }
    key
}

/// One counted connection. It gives its place back when dropped.
struct Place {
    key: [u8; 8],
    addresses: Addresses,
}

impl Drop for Place {
    fn drop(&mut self) {
        let Ok(mut counts) = self.addresses.0.lock() else {
            return;
        };
        if let Some(count) = counts.get_mut(&self.key) {
            *count -= 1;
            if *count == 0 {
                counts.remove(&self.key);
            }
        }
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
    fn each_address_gets_so_many_places() {
        let addresses = Addresses::default();
        let first = addresses.take(ip("1.2.3.4"), 2).unwrap();
        let _second = addresses.take(ip("1.2.3.4"), 2).unwrap();
        assert!(addresses.take(ip("1.2.3.4"), 2).is_err());
        assert!(addresses.take(ip("::ffff:1.2.3.4"), 2).is_err(), "the same");
        assert!(addresses.take(ip("1.2.3.5"), 2).is_ok());
        drop(first);
        assert!(addresses.take(ip("1.2.3.4"), 2).is_ok());
    }

    #[test]
    fn an_ipv6_home_counts_once() {
        let addresses = Addresses::default();
        let _held = addresses.take(ip("2001:db8:1:2::1"), 1).unwrap();
        assert!(addresses.take(ip("2001:db8:1:2:ffff::9"), 1).is_err());
        assert!(addresses.take(ip("2001:db8:1:3::1"), 1).is_ok());
    }

    #[test]
    fn nothing_is_kept_about_visitors_who_left() {
        let addresses = Addresses::default();
        for n in 0..100 {
            drop(addresses.take(ip(&format!("9.9.9.{n}")), 1));
        }
        assert!(addresses.0.lock().unwrap().is_empty());
    }
}
