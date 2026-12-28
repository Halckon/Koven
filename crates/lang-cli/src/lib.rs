//! Shared project discovery and package tooling for koven and kovenc.

pub mod package;
pub mod project;
pub mod project_preflight;

pub(crate) use project::manifest;
