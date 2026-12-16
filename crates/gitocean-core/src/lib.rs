//! GitOcean core.
//!
//! Everything here is UI-agnostic: it shells out to the system `git`, parses its
//! machine-readable output, lays out the commit graph and exposes one JSON RPC
//! dispatcher ([`rpc::Core`]) that both the Tauri shell and the dev bridge use.
//!
//! There is no telemetry. The only outbound connections are the ones `git` makes
//! to the user's remotes and, for pull requests, the GitHub / GitLab API of those
//! same remotes (see [`forge`]).

pub mod clone;
pub mod conflict;
pub mod discover;
pub mod error;
pub mod forge;
pub mod git;
pub mod graph;
pub mod model;
pub mod patch;
pub mod repo;
pub mod rpc;
pub mod secrets;
pub mod settings;
pub mod term;
pub mod undo;

/// Single source of truth for the product name (rename here and in tauri.conf.json).
pub const APP_NAME: &str = "GitOcean";
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

pub use error::{Error, Result};
