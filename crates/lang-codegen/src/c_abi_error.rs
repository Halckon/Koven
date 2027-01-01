//! Hard-rejection diagnostic type for C ABI classification and whitelist validation.

use std::fmt;

/// Hard-rejection diagnostics for C ABI classification and whitelist validation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CAbiError {
    /// Target triple is outside the supported v0.1 matrix.
    UnsupportedTarget(String),
    /// Export whitelist must contain at least one symbol.
    EmptyExportWhitelist,
    /// Export name is not a valid non-keyword C11 identifier.
    InvalidCIdentifier(String),
    /// Duplicate public C symbol in the export whitelist.
    DuplicateExportSymbol(String),
    /// Export name conflicts with process entry `main`.
    ReservedEntrySymbol(String),
    /// Export name conflicts with Koven runtime or known libc/external symbols.
    RuntimeOrExternalSymbolConflict(String),
    /// Requested Koven function was not found in the SSA module.
    UnknownExportFunction(String),
    /// Target function has no entry basic block.
    MissingEntryBlock(String),
    /// Parameter type or entity kind is outside the v0.1 C ABI contract.
    UnsupportedParameter {
        /// Public C symbol name.
        export_name: String,
        /// Zero-based parameter index.
        index: usize,
        /// Human-readable reason.
        reason: &'static str,
    },
    /// Return type or return convention is outside the v0.1 C ABI contract.
    UnsupportedReturn {
        /// Public C symbol name.
        export_name: String,
        /// Human-readable reason.
        reason: &'static str,
    },
}

impl fmt::Display for CAbiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedTarget(triple) => write!(f, "unsupported C ABI target: {triple}"),
            Self::EmptyExportWhitelist => write!(f, "C library export whitelist must not be empty"),
            Self::InvalidCIdentifier(name) => write!(f, "invalid C export identifier: {name}"),
            Self::DuplicateExportSymbol(name) => write!(f, "duplicate C export symbol: {name}"),
            Self::ReservedEntrySymbol(name) => {
                write!(f, "C export symbol conflicts with process entry: {name}")
            }
            Self::RuntimeOrExternalSymbolConflict(name) => write!(
                f,
                "C export symbol conflicts with Koven runtime or reserved external symbol: {name}"
            ),
            Self::UnknownExportFunction(name) => {
                write!(f, "exported Koven function not found in SSA module: {name}")
            }
            Self::MissingEntryBlock(name) => {
                write!(f, "exported function has no entry block: {name}")
            }
            Self::UnsupportedParameter {
                export_name,
                index,
                reason,
            } => write!(
                f,
                "C export `{export_name}` parameter #{index} is outside C ABI contract: {reason}"
            ),
            Self::UnsupportedReturn {
                export_name,
                reason,
            } => write!(
                f,
                "C export `{export_name}` return type is outside C ABI contract: {reason}"
            ),
        }
    }
}

impl std::error::Error for CAbiError {}
