#![forbid(unsafe_code)]
//! The web gateway: a peer that also shows journals as web pages (SPEC §3).

pub mod ads;
pub mod asks;
pub mod capped;
pub mod hourly;
pub mod html;
pub mod keyless;
pub mod limits;
pub mod listing;
pub mod look;
pub mod names;
pub mod pages;
pub mod query;
pub mod settings;
pub mod shown;
pub mod time;
