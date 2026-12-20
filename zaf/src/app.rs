//! Use cases, one per verb: a Query or Command in, a flat Result out.
//!
//! Each verb lands here as it is built, one module per verb, and sees only the
//! traits of [`crate::ports`], never an adapter; [`crate::composition`] hands
//! the live ones in and [`crate::fakes`] the test ones.

pub mod actions;
pub mod ask;
pub mod asklog;
pub mod begin;
pub mod board;
pub mod bookkeeper;
pub mod brief;
pub mod broker;
pub mod build;
pub mod chair;
pub mod changes;
pub mod check;
pub mod clean;
pub mod container;
pub mod deliver;
pub mod doctor;
pub mod environment;
pub mod epic;
pub mod forge;
pub mod guard;
pub mod hub;
pub mod init;
pub mod isolate;
pub mod launch;
pub mod local_ci;
pub mod login;
pub mod mcp;
pub mod plan;
pub mod preflight;
pub mod profile;
pub mod projects;
pub mod release;
pub mod releases;
pub mod report;
pub mod schedule;
pub mod settings;
pub mod setup;
pub mod slice;
pub mod spawn;
pub mod status;
pub mod steps;
pub mod test;
pub mod update;
pub mod versions;
pub mod workspaces;
