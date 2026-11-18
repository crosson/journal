//! Identity log entries (SPEC §4, §13.2).

mod cert;
mod facts;

pub use cert::{Action, DeviceCert, DeviceKind, JournalScope};
pub use facts::{IdentityFacts, read_identity_facts};
