//! The envelope IDs one side holds, shared between sessions. The store
//! keeps the list sorted and ready, so starting a session copies and sorts
//! nothing (PLAN.md 10G). Before, each session built and sorted the whole
//! list, while holding the journal's lock.

use std::sync::Arc;

use journal_core::Id;
use negentropy::{Bound, Error, Item, NegentropyStorageBase};

/// Envelope IDs with their claimed times, sorted by time and then hash,
/// with no repeats: the order Negentropy wants.
#[derive(Debug, Clone)]
pub struct SharedItems(Arc<[(u64, Id)]>);

/// The sort order. The hash part of an ID, not the whole ID, as
/// Negentropy compares only those bytes.
fn order_key(item: &(u64, Id)) -> (u64, [u8; 32]) {
    (item.0, *item.1.digest())
}

impl SharedItems {
    /// Use this list. It is checked, and sorted again if it is out of
    /// order, so a wrong order can never reach the peer.
    pub fn new(list: Arc<[(u64, Id)]>) -> SharedItems {
        let in_order = list
            .windows(2)
            .all(|pair| order_key(&pair[0]) < order_key(&pair[1]));
        if in_order {
            return SharedItems(list);
        }
        let mut copy = list.to_vec();
        copy.sort_unstable_by_key(order_key);
        copy.dedup_by_key(|item| order_key(item));
        SharedItems(copy.into())
    }

    fn item(&self, i: usize) -> Option<Item> {
        self.0.get(i).map(to_item)
    }
}

fn to_item(entry: &(u64, Id)) -> Item {
    Item {
        timestamp: entry.0,
        id: negentropy::Id::from_byte_array(*entry.1.digest()),
    }
}

impl NegentropyStorageBase for SharedItems {
    fn size(&self) -> Result<usize, Error> {
        Ok(self.0.len())
    }

    fn get_item(&self, i: usize) -> Result<Option<Item>, Error> {
        Ok(self.item(i))
    }

    fn iterate(
        &self,
        begin: usize,
        end: usize,
        callback: &mut dyn FnMut(Item, usize) -> Result<bool, Error>,
    ) -> Result<(), Error> {
        if begin > end || end > self.0.len() {
            return Err(Error::BadRange);
        }
        for i in begin..end {
            let Some(item) = self.item(i) else {
                break;
            };
            if !callback(item, i)? {
                break;
            }
        }
        Ok(())
    }

    fn find_lower_bound(&self, first: usize, last: usize, value: &Bound) -> usize {
        let last = last.min(self.0.len());
        let first = first.min(last);
        first + self.0[first..last].partition_point(|entry| to_item(entry) < value.item)
    }
}
