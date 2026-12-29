//! Dashboards in notes: numbers and charts from other services and from the notes themselves.
//!
//! A dashboard is a block whose words are a few lines of a small language (`lang.rs`). `board.rs` knows a whole one,
//! `feed.rs` gets its data, from this device straight to whoever has it, and `run.rs` turns both into pieces, which
//! `pieces/` draws. A plugin draws with the same pieces.

pub mod board;
pub mod feed;
pub mod gallery;
pub mod hand;
pub mod keys;
pub mod lang;
pub mod mcp;
pub mod run;
pub mod sign;
pub mod tiles;
pub mod view;
pub mod web;
pub mod window;

pub use board::title;

use crate::doc::{Data, Kind};

/// What a dashboard is called in Markdown, behind the three signs of a fence.
pub const FENCE: &str = "dashboard";

/// The block for what is in a fence: a dashboard or a plugin when it says so, and code otherwise.
pub fn fenced(of: &str, words: String) -> Data {
    if let Some(d) = crate::plug::fenced(of, &words) { return d }
    Data::new(if of.trim().eq_ignore_ascii_case(FENCE) { Kind::Dash } else { Kind::Code }, words)
}
