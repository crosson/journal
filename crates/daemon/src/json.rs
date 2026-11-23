//! How IDs and statuses look when read results go to the app as JSON:
//! IDs as full hex, statuses by name.

use journal_core::Id;
use journal_core::journal::Status;
use serde::Serializer;
use serde::ser::SerializeSeq;

use crate::hex::id_to_hex;

pub fn id<S: Serializer>(id: &Id, out: S) -> Result<S::Ok, S::Error> {
    out.serialize_str(&id_to_hex(id))
}

pub fn optional_id<S: Serializer>(id: &Option<Id>, out: S) -> Result<S::Ok, S::Error> {
    match id {
        Some(id) => out.serialize_str(&id_to_hex(id)),
        None => out.serialize_none(),
    }
}

pub fn ids<S: Serializer>(ids: &[Id], out: S) -> Result<S::Ok, S::Error> {
    let mut list = out.serialize_seq(Some(ids.len()))?;
    for id in ids {
        list.serialize_element(&id_to_hex(id))?;
    }
    list.end()
}

pub fn status<S: Serializer>(status: &Status, out: S) -> Result<S::Ok, S::Error> {
    out.serialize_str(status.name())
}
