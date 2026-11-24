//! How IDs and statuses look when read results go to the app as JSON:
//! IDs as full hex, statuses by name, sigils as color and cells.

use journal_core::Id;
use journal_core::display::Sigil;
use journal_core::journal::Status;
use serde::Serializer;
use serde::ser::{SerializeSeq, SerializeStruct};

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

/// A sigil as `{ color, cells }`: the color's number in the spec's list
/// (0–15) and 5 rows of 5 cells, true = filled (SPEC §4.7).
pub fn sigil<S: Serializer>(sigil: &Sigil, out: S) -> Result<S::Ok, S::Error> {
    let mut fields = out.serialize_struct("Sigil", 2)?;
    fields.serialize_field("color", &sigil.color)?;
    fields.serialize_field("cells", &sigil.cells)?;
    fields.end()
}

pub fn optional_sigil<S: Serializer>(sigil: &Option<Sigil>, out: S) -> Result<S::Ok, S::Error> {
    match sigil {
        Some(found) => self::sigil(found, out),
        None => out.serialize_none(),
    }
}
