//! Compilation-unit 级的规范类型身份与签名收集。

mod bodies;
mod error;
mod hashability;
mod iteration;
mod model;
mod shapes;
mod signatures;
mod storage_requirements;
mod type_display;

pub use bodies::*;
pub use error::CompilationUnitTypeError;
pub use iteration::*;
pub use model::*;
pub use signatures::collect_compilation_unit_signatures;

/// Shared finite specialization budget; Phase 4 retains entry selection and rejection arbitration.
pub const MAX_UNIT_GENERIC_INSTANCES: usize = 1024;
