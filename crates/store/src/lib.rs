#![forbid(unsafe_code)]

pub mod error;
pub mod journal_file;

pub use error::StoreError;
pub use journal_file::{JournalFile, Opened};
