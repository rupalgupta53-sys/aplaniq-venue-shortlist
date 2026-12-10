//! venue-shortlist: normalises messy venue data and builds an explainable shortlist.
//!
//! Modules: `models`, `normalize`, `filter`, `ranking`, `output` (report text) and `cli` (arguments and flow).

pub mod cli;
pub mod filter;
pub mod format;
pub mod models;
pub mod normalize;
pub mod output;
pub mod ranking;
