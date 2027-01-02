//! Backend-independent pure C ABI import declaration model (ADR-0055 I0/I1).
//!
//! Decoupled from `CFnAbiPlan::internal_function` (`FunctionId`): models an external
//! C symbol that Koven intends to call across `CCallDirection::ReverseImport` without
//! assuming export-wrapper ownership or `free` semantics, and without enabling any V1
//! user-facing `extern`, `RawPtr`, or `unsafe` syntax.

use std::collections::BTreeSet;

use super::{
    AbiFamily, CArgExtension, CCallDirection, CCallSitePlan, CPhysicalSlot, CResultPlan,
    CScalarType, CSlotKind, CTarget, validate_c_export_symbol_name,
};

/// Pure declaration of one external C function to import under the I1 scalar/Unit boundary.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CImportFnPlan {
    /// Target ABI ruleset.
    pub target: CTarget,
    /// Verbatim external C symbol name (never auto-mangled).
    pub symbol_name: String,
    /// Scalar argument types passed directly by value.
    pub scalar_params: Vec<CScalarType>,
    /// Optional scalar return type (`None` maps to C `void`).
    pub scalar_return: Option<CScalarType>,
}

impl CImportFnPlan {
    /// Constructs a new scalar/Unit C import function plan.
    #[must_use]
    pub(crate) fn new(
        target: CTarget,
        symbol_name: impl Into<String>,
        scalar_params: Vec<CScalarType>,
        scalar_return: Option<CScalarType>,
    ) -> Self {
        Self {
            target,
            symbol_name: symbol_name.into(),
            scalar_params,
            scalar_return,
        }
    }

    /// Lowers this pure import declaration into a symmetric `CCallSitePlan`.
    #[must_use]
    pub(crate) fn to_call_site_plan(&self) -> CCallSitePlan {
        let physical_arguments = self
            .scalar_params
            .iter()
            .enumerate()
            .map(|(index, &ty)| CPhysicalSlot {
                logical_index: index,
                physical_index: index,
                kind: CSlotKind::Scalar(ty),
                extension: CArgExtension::for_scalar(self.target, ty),
            })
            .collect();
        let result = match self.scalar_return {
            None => CResultPlan::Void,
            Some(ty) => CResultPlan::Direct {
                ty,
                extension: CArgExtension::for_scalar(self.target, ty),
            },
        };
        CCallSitePlan {
            family: AbiFamily::C,
            target: self.target,
            direction: CCallDirection::ReverseImport,
            symbol_name: self.symbol_name.clone(),
            physical_arguments,
            result,
        }
    }
}

/// Pure collection of external C function imports targeting a single ABI ruleset.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CImportPlan {
    /// Target ABI ruleset shared by every entry in `functions`.
    pub target: CTarget,
    /// Declared external C symbols in declaration order.
    pub functions: Vec<CImportFnPlan>,
}

impl CImportPlan {
    /// Validates the import plan and lowers every entry to `CCallSitePlan`.
    pub(crate) fn to_call_site_plans(&self) -> Result<Vec<CCallSitePlan>, CImportPlanError> {
        validate_c_import_plan(self)?;
        Ok(self
            .functions
            .iter()
            .map(CImportFnPlan::to_call_site_plan)
            .collect())
    }
}

/// Validation failure for a pure `CImportPlan`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum CImportPlanError {
    /// Import list is empty.
    EmptyImports,
    /// Entry target does not match the enclosing `CImportPlan::target`.
    TargetMismatch {
        symbol: String,
        expected: CTarget,
        actual: CTarget,
    },
    /// Duplicate external C symbol name.
    DuplicateSymbol(String),
    /// Invalid C symbol identifier or reserved prefix/name.
    InvalidSymbol { symbol: String, reason: String },
}

/// Validates a pure `CImportPlan` against symbol uniqueness, naming, and target consistency.
pub(crate) fn validate_c_import_plan(plan: &CImportPlan) -> Result<(), CImportPlanError> {
    if plan.functions.is_empty() {
        return Err(CImportPlanError::EmptyImports);
    }
    let mut seen = BTreeSet::new();
    for entry in &plan.functions {
        if entry.target != plan.target {
            return Err(CImportPlanError::TargetMismatch {
                symbol: entry.symbol_name.clone(),
                expected: plan.target,
                actual: entry.target,
            });
        }
        validate_c_export_symbol_name(&entry.symbol_name).map_err(|err| {
            CImportPlanError::InvalidSymbol {
                symbol: entry.symbol_name.clone(),
                reason: err.to_string(),
            }
        })?;
        if !seen.insert(entry.symbol_name.as_str()) {
            return Err(CImportPlanError::DuplicateSymbol(entry.symbol_name.clone()));
        }
    }
    Ok(())
}

/// Structured missing-symbol diagnostic parsed from platform linker stderr.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CImportLinkError {
    /// Target ABI ruleset used to strip Mach-O leading `_` prefixes when matching.
    pub target: CTarget,
    /// Declared import symbols reported as undefined by the linker (deduplicated, sorted).
    pub missing_symbols: Vec<String>,
}

impl CImportLinkError {
    /// Scans linker stderr for any declared symbol that failed to resolve.
    ///
    /// Handles both Mach-O ld64 (`_sym` / `"_sym"`) and ELF GNU ld / lld (`` `sym' `` / `sym`).
    #[must_use]
    pub(crate) fn from_linker_stderr(
        target: CTarget,
        declared_symbols: &[&str],
        stderr: &str,
    ) -> Option<Self> {
        let prefix = target.linker_symbol_prefix();
        let mut missing = BTreeSet::new();
        let mut in_ld64_undef_block = false;
        let mut undef_lines = Vec::new();
        for line in stderr.lines() {
            let lower = line.to_ascii_lowercase();
            if lower.contains("undefined symbols for architecture") {
                in_ld64_undef_block = true;
                undef_lines.push(line);
                continue;
            }
            if in_ld64_undef_block {
                if lower.starts_with("ld:") || line.trim().is_empty() {
                    in_ld64_undef_block = false;
                } else {
                    undef_lines.push(line);
                    continue;
                }
            }
            if lower.contains("undefined symbol")
                || lower.contains("undefined reference")
                || lower.contains("unresolved external")
            {
                undef_lines.push(line);
            }
        }
        for &symbol in declared_symbols {
            let mangled = format!("{prefix}{symbol}");
            let matched = undef_lines.iter().any(|line| {
                line.contains(&format!("\"{mangled}\""))
                    || line.contains(&format!("`{symbol}'"))
                    || line.contains(&format!("'{symbol}'"))
                    || line.contains(&format!(" {mangled}"))
                    || line.ends_with(&mangled)
            });
            if matched {
                missing.insert(symbol.to_owned());
            }
        }
        if missing.is_empty() {
            None
        } else {
            Some(Self {
                target,
                missing_symbols: missing.into_iter().collect(),
            })
        }
    }
}
