#![forbid(unsafe_code)]
//! The daemon: your identities, your journals, and the sync node. The app
//! and the CLI both use it, so they share one set of rules.

pub mod alerts;
pub mod archive;
pub mod content;
pub mod delete_local;
pub mod devices;
pub mod error;
pub mod export;
pub mod follow;
pub mod fork;
pub mod fork_join;
pub mod found;
pub mod hex;
pub mod home;
pub mod info;
pub mod journals;
pub mod json;
pub mod knobs;
pub mod known_peers;
pub mod leave;
pub mod links;
pub mod markdown;
pub mod me;
pub mod moderate;
pub mod mutes;
pub mod net_join;
mod node;
pub mod node_key;
pub mod notices;
pub mod offline;
pub mod pair_code;
pub mod pairing;
pub mod peer;
pub mod people_search;
pub mod petnames;
pub mod proposals;
pub mod put_away;
pub mod quorum;
pub mod read;
pub mod roles;
pub mod seed_store;
pub mod server;
pub mod settings;
pub mod sign;
pub mod successor;
pub mod sync_status;
pub mod topics;
pub mod turn_off;
pub mod votes;
pub mod waiting;
pub mod web_write;
pub mod write;

pub use error::DaemonError;
pub use home::Home;
pub use node::{Network, Node, NodeError, PeerAddr, node_id};
