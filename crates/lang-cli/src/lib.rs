//! Shared project-tool contracts. The compiler remains responsible for local compilation.

// Reuse the compiler's strict manifest reader. The package tool needs only its path edges,
// not the rest of the compiler's discovery diagnostics or test-only accessors.
#[path = "project/error.rs"]
#[allow(dead_code)]
mod error;
#[path = "project/manifest.rs"]
#[allow(dead_code)]
mod manifest;

pub mod package;
