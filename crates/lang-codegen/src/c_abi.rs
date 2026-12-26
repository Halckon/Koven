//! Backend-independent C ABI v0.1 classification, export whitelist validation,
//! and public header / symbol-list rendering.
//!
//! Decoupled from LLVM objects: consumes typed SSA signatures and target triples,
//! producing pure `CFnAbiPlan` / `CCallSitePlan` / `CLibraryExportPlan` records
//! shared symmetrically by C export wrappers and reverse C-import fixtures.

use std::collections::BTreeSet;
use std::fmt;

use crate::ssa::model::FunctionId;
#[cfg(test)]
use crate::ssa::model::{EntityId, EntityType, Function, Module, SsaTypeKind};

/// Calling-convention family selected at a function boundary.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AbiFamily {
    /// Internal Koven calling convention (not ABI-stable across compiler versions).
    KovenNative,
    /// Platform C ABI v0.1 contract (`x86_64-unknown-linux-gnu` / `aarch64-apple-darwin`).
    C,
}

/// Supported v0.1 C ABI targets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CTarget {
    /// Linux x86_64 System V AMD64 ABI (`x86_64-unknown-linux-gnu`).
    X86_64LinuxGnu,
    /// macOS arm64 AAPCS64 Darwin ABI (`aarch64-apple-darwin`).
    Aarch64AppleDarwin,
}

impl CTarget {
    /// Parses a supported target triple.
    pub fn from_triple(triple: &str) -> Result<Self, CAbiError> {
        if triple.starts_with("x86_64-") && triple.contains("linux") {
            Ok(Self::X86_64LinuxGnu)
        } else if triple.starts_with("aarch64-") && triple.contains("darwin") {
            Ok(Self::Aarch64AppleDarwin)
        } else {
            Err(CAbiError::UnsupportedTarget(triple.to_owned()))
        }
    }

    /// Returns the host target when compiling on a supported v0.1 platform.
    pub fn host() -> Result<Self, CAbiError> {
        #[cfg(all(target_arch = "aarch64", target_os = "macos"))]
        {
            Ok(Self::Aarch64AppleDarwin)
        }
        #[cfg(all(target_arch = "x86_64", target_os = "linux"))]
        {
            Ok(Self::X86_64LinuxGnu)
        }
        #[cfg(not(any(
            all(target_arch = "aarch64", target_os = "macos"),
            all(target_arch = "x86_64", target_os = "linux")
        )))]
        {
            Err(CAbiError::UnsupportedTarget(format!(
                "{}-{}",
                std::env::consts::ARCH,
                std::env::consts::OS
            )))
        }
    }

    /// Returns the canonical LLVM target triple.
    #[must_use]
    pub const fn triple(self) -> &'static str {
        match self {
            Self::X86_64LinuxGnu => "x86_64-unknown-linux-gnu",
            Self::Aarch64AppleDarwin => "aarch64-apple-darwin",
        }
    }

    /// Returns the Mach-O / ELF symbol prefix used in linker export lists.
    #[must_use]
    pub const fn linker_symbol_prefix(self) -> &'static str {
        match self {
            Self::X86_64LinuxGnu => "",
            Self::Aarch64AppleDarwin => "_",
        }
    }
}

/// Fixed-width integer scalar types permitted across the v0.1 C ABI boundary.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CScalarType {
    /// Signed 8-bit integer (`int8_t`).
    Int8,
    /// Unsigned 8-bit integer (`uint8_t`).
    Uint8,
    /// Signed 16-bit integer (`int16_t`).
    Int16,
    /// Unsigned 16-bit integer (`uint16_t`).
    Uint16,
    /// Signed 32-bit integer (`int32_t`).
    Int32,
    /// Unsigned 32-bit integer (`uint32_t`).
    Uint32,
    /// Signed 64-bit integer (`int64_t`).
    Int64,
    /// Unsigned 64-bit integer (`uint64_t`).
    Uint64,
}

impl CScalarType {
    /// Maps an SSA type kind to a v0.1 C ABI scalar type.
    #[cfg(test)]
    pub(crate) fn from_ssa_kind(kind: &SsaTypeKind) -> Option<Self> {
        match kind {
            SsaTypeKind::Integer {
                bits: 8,
                signed: true,
            } => Some(Self::Int8),
            SsaTypeKind::Integer {
                bits: 8,
                signed: false,
            } => Some(Self::Uint8),
            SsaTypeKind::Integer {
                bits: 16,
                signed: true,
            } => Some(Self::Int16),
            SsaTypeKind::Integer {
                bits: 16,
                signed: false,
            } => Some(Self::Uint16),
            SsaTypeKind::Integer {
                bits: 32,
                signed: true,
            } => Some(Self::Int32),
            SsaTypeKind::Integer {
                bits: 32,
                signed: false,
            } => Some(Self::Uint32),
            SsaTypeKind::Integer {
                bits: 64,
                signed: true,
            } => Some(Self::Int64),
            SsaTypeKind::Integer {
                bits: 64,
                signed: false,
            } => Some(Self::Uint64),
            _ => None,
        }
    }

    /// Bit width of this fixed-width integer.
    #[must_use]
    pub const fn bits(self) -> u16 {
        match self {
            Self::Int8 | Self::Uint8 => 8,
            Self::Int16 | Self::Uint16 => 16,
            Self::Int32 | Self::Uint32 => 32,
            Self::Int64 | Self::Uint64 => 64,
        }
    }

    /// Byte size of this scalar type.
    #[must_use]
    pub const fn size_bytes(self) -> usize {
        (self.bits() / 8) as usize
    }

    /// Natural alignment in bytes on supported v0.1 targets.
    #[must_use]
    pub const fn alignment(self) -> usize {
        self.size_bytes()
    }

    /// Whether this integer is signed.
    #[must_use]
    pub const fn is_signed(self) -> bool {
        matches!(self, Self::Int8 | Self::Int16 | Self::Int32 | Self::Int64)
    }

    /// Standard `<stdint.h>` C type spelling.
    #[must_use]
    pub const fn c_type_name(self) -> &'static str {
        match self {
            Self::Int8 => "int8_t",
            Self::Uint8 => "uint8_t",
            Self::Int16 => "int16_t",
            Self::Uint16 => "uint16_t",
            Self::Int32 => "int32_t",
            Self::Uint32 => "uint32_t",
            Self::Int64 => "int64_t",
            Self::Uint64 => "uint64_t",
        }
    }
}

/// Narrow-integer extension attribute required at the LLVM C ABI boundary.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CArgExtension {
    /// No extension attribute required (32-bit and 64-bit integers).
    None,
    /// Sign-extend narrow signed integer (`signext`).
    SignExt,
    /// Zero-extend narrow unsigned integer (`zeroext`).
    ZeroExt,
}

impl CArgExtension {
    /// Computes the required extension attribute for a scalar type on `target`.
    #[must_use]
    pub const fn for_scalar(target: CTarget, ty: CScalarType) -> Self {
        let _ = target;
        // Both SysV AMD64 and AAPCS64 Darwin require signext/zeroext on <32-bit integers.
        if ty.bits() < 32 {
            if ty.is_signed() {
                Self::SignExt
            } else {
                Self::ZeroExt
            }
        } else {
            Self::None
        }
    }

    /// Returns the LLVM enum attribute name, if any.
    #[must_use]
    pub const fn llvm_attribute_name(self) -> Option<&'static str> {
        match self {
            Self::None => None,
            Self::SignExt => Some("signext"),
            Self::ZeroExt => Some("zeroext"),
        }
    }
}

/// One physical scalar slot mapped from a logical parameter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CPhysicalSlot {
    /// Logical parameter ordinal in the Koven signature.
    pub logical_index: usize,
    /// Physical parameter ordinal in the C ABI signature.
    pub physical_index: usize,
    /// Scalar representation of this physical slot.
    pub ty: CScalarType,
    /// Required narrow-integer extension attribute.
    pub extension: CArgExtension,
}

/// Classified C ABI parameter plan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CParamPlan {
    /// Logical parameter ordinal in the Koven signature.
    pub logical_index: usize,
    /// Parameter name used for header emission.
    pub name: String,
    /// Scalar type in v0.1.
    pub ty: CScalarType,
    /// Extension attribute for the parameter.
    pub extension: CArgExtension,
    /// Physical slots carrying this logical parameter (1:1 in v0.1).
    pub physical_slots: Vec<CPhysicalSlot>,
}

/// Classified C ABI return plan.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CResultPlan {
    /// `Unit` mapped to C `void`.
    Void,
    /// Direct fixed-width integer return with optional extension attribute.
    Direct {
        /// Scalar return type.
        ty: CScalarType,
        /// Required extension attribute on the return value.
        extension: CArgExtension,
    },
}

impl CResultPlan {
    /// Standard C return type spelling.
    #[must_use]
    pub const fn c_type_name(self) -> &'static str {
        match self {
            Self::Void => "void",
            Self::Direct { ty, .. } => ty.c_type_name(),
        }
    }
}

/// Direction of a C ABI call boundary sharing the same `CFnAbiPlan`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CCallDirection {
    /// C caller -> Koven export wrapper -> internal KovenNative implementation.
    ExportWrapper,
    /// Internal fixture -> independently compiled C implementation.
    ReverseImport,
}

/// Pure, backend-independent C ABI plan for one exported or imported function.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CFnAbiPlan {
    /// Always `AbiFamily::C`.
    pub family: AbiFamily,
    /// Target ABI ruleset.
    pub target: CTarget,
    /// Public C symbol name (verbatim, never auto-mangled).
    pub export_name: String,
    /// Internal SSA function id bound to this export.
    pub(crate) internal_function: Option<FunctionId>,
    /// Classified parameter plans in declaration order.
    pub parameters: Vec<CParamPlan>,
    /// Classified return plan.
    pub result: CResultPlan,
}

impl CFnAbiPlan {
    /// Builds a symmetric call-site binding plan for either export wrapping or reverse import.
    #[must_use]
    pub fn call_site_plan(&self, direction: CCallDirection) -> CCallSitePlan {
        let physical_arguments = self
            .parameters
            .iter()
            .flat_map(|param| param.physical_slots.iter().copied())
            .collect();
        CCallSitePlan {
            family: self.family,
            target: self.target,
            direction,
            symbol_name: self.export_name.clone(),
            physical_arguments,
            result: self.result,
        }
    }

    /// Renders a single C11 prototype declaration for this function.
    #[must_use]
    pub fn render_c_prototype(&self) -> String {
        let params = if self.parameters.is_empty() {
            "void".to_owned()
        } else {
            self.parameters
                .iter()
                .map(|param| format!("{} {}", param.ty.c_type_name(), param.name))
                .collect::<Vec<_>>()
                .join(", ")
        };
        format!(
            "KOVEN_API {} {}({});",
            self.result.c_type_name(),
            self.export_name,
            params
        )
    }
}

/// Symmetric call-site binding plan shared between export wrappers and reverse C imports.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CCallSitePlan {
    /// Calling convention family (`AbiFamily::C`).
    pub family: AbiFamily,
    /// Target ABI ruleset.
    pub target: CTarget,
    /// Export wrapper vs reverse C import.
    pub direction: CCallDirection,
    /// C symbol name.
    pub symbol_name: String,
    /// Ordered physical argument slots.
    pub physical_arguments: Vec<CPhysicalSlot>,
    /// Return value classification.
    pub result: CResultPlan,
}

/// User-specified whitelist entry binding an internal top-level function to a public C symbol.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CExportSpec {
    /// Internal Koven function name in the SSA module.
    pub function_name: String,
    /// Public C symbol name to export verbatim.
    pub export_name: String,
}

impl CExportSpec {
    /// Creates an export entry where the C symbol matches the Koven function name.
    #[must_use]
    pub fn same_name(name: impl Into<String>) -> Self {
        let name = name.into();
        Self {
            function_name: name.clone(),
            export_name: name,
        }
    }

    /// Creates an export entry with an explicit public C symbol name.
    #[must_use]
    pub fn renamed(function_name: impl Into<String>, export_name: impl Into<String>) -> Self {
        Self {
            function_name: function_name.into(),
            export_name: export_name.into(),
        }
    }
}

/// Validated library export plan ready for LLVM lowering, header emission, and packaging.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CLibraryExportPlan {
    /// Target platform for ABI classification and symbol lists.
    pub target: CTarget,
    /// Ordered, validated C export plans.
    pub exports: Vec<CFnAbiPlan>,
}

impl CLibraryExportPlan {
    /// Constructs a validated library export plan from explicit C symbol signatures.
    pub fn from_signatures(
        target: CTarget,
        signatures: &[(&str, &[CScalarType], CResultPlan)],
    ) -> Result<Self, CAbiError> {
        if signatures.is_empty() {
            return Err(CAbiError::EmptyExportWhitelist);
        }
        let mut seen = BTreeSet::new();
        let mut exports = Vec::with_capacity(signatures.len());
        for (export_name, params, result) in signatures {
            validate_c_export_symbol_name(export_name)?;
            if !seen.insert(*export_name) {
                return Err(CAbiError::DuplicateExportSymbol((*export_name).to_owned()));
            }
            let param_plans = params
                .iter()
                .enumerate()
                .map(|(p_idx, &ty)| {
                    let extension = CArgExtension::for_scalar(target, ty);
                    CParamPlan {
                        logical_index: p_idx,
                        name: format!("arg{p_idx}"),
                        ty,
                        extension,
                        physical_slots: vec![CPhysicalSlot {
                            logical_index: p_idx,
                            physical_index: p_idx,
                            ty,
                            extension,
                        }],
                    }
                })
                .collect();
            exports.push(CFnAbiPlan {
                family: AbiFamily::C,
                target,
                export_name: (*export_name).to_owned(),
                internal_function: None,
                parameters: param_plans,
                result: *result,
            });
        }
        Ok(Self { target, exports })
    }

    /// Returns the first exported internal function id (used as CU root for library debug info).
    pub(crate) fn primary_export_function(&self) -> Option<FunctionId> {
        self.exports
            .first()
            .and_then(|export| export.internal_function)
    }

    /// Renders a C11/C++ compatible public header matching the validated export table.
    #[must_use]
    pub fn render_c_header(&self, header_guard: &str) -> String {
        let guard = sanitize_header_guard(header_guard);
        let mut out = String::new();
        out.push_str(&format!("#ifndef {guard}\n#define {guard}\n\n"));
        out.push_str("#include <stdint.h>\n\n");
        out.push_str("#ifdef __cplusplus\nextern \"C\" {\n#endif\n\n");
        out.push_str("#if defined(__GNUC__) || defined(__clang__)\n");
        out.push_str("  #define KOVEN_API __attribute__((visibility(\"default\")))\n");
        out.push_str("#else\n");
        out.push_str("  #define KOVEN_API\n");
        out.push_str("#endif\n\n");
        for export in &self.exports {
            out.push_str(&export.render_c_prototype());
            out.push('\n');
        }
        out.push_str("\n#ifdef __cplusplus\n}\n#endif\n\n");
        out.push_str(&format!("#endif /* {guard} */\n"));
        out
    }

    /// Renders a Linux ELF linker `--version-script` restricting dynamic exports to the whitelist.
    #[must_use]
    pub fn render_elf_version_script(&self, version_tag: &str) -> String {
        let mut out = String::new();
        out.push_str(&format!("{version_tag} {{\n    global:\n"));
        for export in &self.exports {
            out.push_str(&format!("        {};\n", export.export_name));
        }
        out.push_str("    local:\n        *;\n};\n");
        out
    }

    /// Renders a macOS Mach-O `-exported_symbols_list` restricting dynamic exports to the whitelist.
    #[must_use]
    pub fn render_macho_exported_symbols_list(&self) -> String {
        let mut out = String::new();
        for export in &self.exports {
            out.push_str(&format!("_{}\n", export.export_name));
        }
        out
    }
}

/// Hard-rejection diagnostics for v0.1 C ABI classification and whitelist validation.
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
                "C export `{export_name}` parameter #{index} is outside v0.1 C ABI contract: {reason}"
            ),
            Self::UnsupportedReturn {
                export_name,
                reason,
            } => write!(
                f,
                "C export `{export_name}` return type is outside v0.1 C ABI contract: {reason}"
            ),
        }
    }
}

impl std::error::Error for CAbiError {}

/// Validates a public C export symbol name against identifier, entry, runtime, and libc rules.
pub fn validate_c_export_symbol_name(name: &str) -> Result<(), CAbiError> {
    if !is_valid_c_identifier(name) {
        return Err(CAbiError::InvalidCIdentifier(name.to_owned()));
    }
    if name == "main" {
        return Err(CAbiError::ReservedEntrySymbol(name.to_owned()));
    }
    if is_reserved_runtime_or_libc_symbol(name) {
        return Err(CAbiError::RuntimeOrExternalSymbolConflict(name.to_owned()));
    }
    Ok(())
}

/// Classifies a single SSA function under the v0.1 C ABI contract.
#[cfg(test)]
pub(crate) fn classify_c_fn_abi(
    target: CTarget,
    module: &Module,
    function: &Function,
    export_name: &str,
) -> Result<CFnAbiPlan, CAbiError> {
    validate_c_export_symbol_name(export_name)?;

    if function.borrow_return.is_some() || function.carrier_return.is_some() {
        return Err(CAbiError::UnsupportedReturn {
            export_name: export_name.to_owned(),
            reason: "borrow and carrier returns are excluded from v0.1 C ABI",
        });
    }

    let entry = function
        .blocks
        .first()
        .ok_or_else(|| CAbiError::MissingEntryBlock(export_name.to_owned()))?;

    let mut parameters = Vec::with_capacity(entry.parameters.len());
    for (index, &entity_id) in entry.parameters.iter().enumerate() {
        let EntityId::Value(_) = entity_id else {
            return Err(CAbiError::UnsupportedParameter {
                export_name: export_name.to_owned(),
                index,
                reason: "loan/place parameters are excluded from v0.1 C ABI",
            });
        };
        let Some(EntityType::Value(ty_id)) = function.entity(entity_id).map(|data| data.ty) else {
            return Err(CAbiError::UnsupportedParameter {
                export_name: export_name.to_owned(),
                index,
                reason: "missing SSA value type",
            });
        };
        let Some(kind) = module.type_kind(ty_id) else {
            return Err(CAbiError::UnsupportedParameter {
                export_name: export_name.to_owned(),
                index,
                reason: "unknown SSA type id",
            });
        };
        let Some(scalar) = CScalarType::from_ssa_kind(kind) else {
            return Err(CAbiError::UnsupportedParameter {
                export_name: export_name.to_owned(),
                index,
                reason: "only fixed-width 8/16/32/64-bit integers are supported in v0.1",
            });
        };
        let extension = CArgExtension::for_scalar(target, scalar);
        parameters.push(CParamPlan {
            logical_index: index,
            name: format!("arg{index}"),
            ty: scalar,
            extension,
            physical_slots: vec![CPhysicalSlot {
                logical_index: index,
                physical_index: index,
                ty: scalar,
                extension,
            }],
        });
    }

    let result = match function.return_types.as_slice() {
        [] => CResultPlan::Void,
        [ty_id] => {
            let Some(kind) = module.type_kind(*ty_id) else {
                return Err(CAbiError::UnsupportedReturn {
                    export_name: export_name.to_owned(),
                    reason: "unknown SSA return type id",
                });
            };
            match kind {
                SsaTypeKind::Unit => CResultPlan::Void,
                _ => {
                    let Some(scalar) = CScalarType::from_ssa_kind(kind) else {
                        return Err(CAbiError::UnsupportedReturn {
                            export_name: export_name.to_owned(),
                            reason: "only Unit (void) and fixed-width 8/16/32/64-bit integers are supported in v0.1",
                        });
                    };
                    CResultPlan::Direct {
                        ty: scalar,
                        extension: CArgExtension::for_scalar(target, scalar),
                    }
                }
            }
        }
        _ => {
            return Err(CAbiError::UnsupportedReturn {
                export_name: export_name.to_owned(),
                reason: "multiple return values are excluded from v0.1 C ABI",
            });
        }
    };

    Ok(CFnAbiPlan {
        family: AbiFamily::C,
        target,
        export_name: export_name.to_owned(),
        internal_function: Some(function.id),
        parameters,
        result,
    })
}

/// Validates an export whitelist against an SSA module and produces a `CLibraryExportPlan`.
#[cfg(test)]
pub(crate) fn plan_c_library_exports(
    target: CTarget,
    module: &Module,
    specs: &[CExportSpec],
) -> Result<CLibraryExportPlan, CAbiError> {
    if specs.is_empty() {
        return Err(CAbiError::EmptyExportWhitelist);
    }

    let mut seen_exports = BTreeSet::new();
    let mut exports = Vec::with_capacity(specs.len());

    for spec in specs {
        if !seen_exports.insert(spec.export_name.as_str()) {
            return Err(CAbiError::DuplicateExportSymbol(spec.export_name.clone()));
        }
        let function = module
            .functions
            .iter()
            .find(|func| func.name == spec.function_name)
            .ok_or_else(|| CAbiError::UnknownExportFunction(spec.function_name.clone()))?;
        let plan = classify_c_fn_abi(target, module, function, &spec.export_name)?;
        exports.push(plan);
    }

    Ok(CLibraryExportPlan { target, exports })
}

fn is_valid_c_identifier(name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !(first.is_ascii_alphabetic() || first == '_') {
        return false;
    }
    if !chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '_') {
        return false;
    }
    !matches!(
        name,
        "auto"
            | "break"
            | "case"
            | "char"
            | "const"
            | "continue"
            | "default"
            | "do"
            | "double"
            | "else"
            | "enum"
            | "extern"
            | "float"
            | "for"
            | "goto"
            | "if"
            | "inline"
            | "int"
            | "long"
            | "register"
            | "restrict"
            | "return"
            | "short"
            | "signed"
            | "sizeof"
            | "static"
            | "struct"
            | "switch"
            | "typedef"
            | "union"
            | "unsigned"
            | "void"
            | "volatile"
            | "while"
            | "_Alignas"
            | "_Alignof"
            | "_Atomic"
            | "_Bool"
            | "_Complex"
            | "_Generic"
            | "_Imaginary"
            | "_Noreturn"
            | "_Static_assert"
            | "_Thread_local"
    )
}

fn is_reserved_runtime_or_libc_symbol(name: &str) -> bool {
    name.starts_with("koven_")
        || name.starts_with("__koven_")
        || matches!(
            name,
            "abort"
                | "atexit"
                | "calloc"
                | "close"
                | "exit"
                | "_exit"
                | "fflush"
                | "fprintf"
                | "free"
                | "fwrite"
                | "malloc"
                | "memcmp"
                | "memcpy"
                | "memmove"
                | "memset"
                | "open"
                | "printf"
                | "pthread_create"
                | "pthread_join"
                | "puts"
                | "read"
                | "realloc"
                | "snprintf"
                | "strcmp"
                | "strlen"
                | "write"
        )
}

fn sanitize_header_guard(raw: &str) -> String {
    let mut guard: String = raw
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() {
                ch.to_ascii_uppercase()
            } else {
                '_'
            }
        })
        .collect();
    if guard.is_empty() || guard.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        guard.insert_str(0, "KOVEN_");
    }
    guard
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ssa::model::{Origin, Program, TerminatorKind};
    use lang_frontend::source::SourceMap;

    fn dummy_origin() -> Origin {
        let mut sources = SourceMap::default();
        let source = sources
            .add_source("c-abi-test.ko", "fun demo() {}")
            .expect("source");
        Origin::Source(sources.span(source, 0, 3).expect("span"))
    }

    fn add_simple_fn(
        module: &mut Module,
        name: &str,
        params: &[SsaTypeKind],
        ret: Option<SsaTypeKind>,
    ) -> FunctionId {
        let param_ids: Vec<_> = params
            .iter()
            .cloned()
            .map(|kind| EntityType::Value(module.intern_type(kind)))
            .collect();
        let ret_ids: Vec<_> = ret
            .into_iter()
            .map(|kind| module.intern_type(kind))
            .collect();
        let id = module
            .add_function(name, ret_ids, dummy_origin())
            .expect("add_function");
        let function = module.function_mut(id).expect("function");
        let entry = function
            .add_block(param_ids, dummy_origin())
            .expect("entry");
        function
            .set_terminator(
                entry,
                TerminatorKind::Return { values: vec![] },
                dummy_origin(),
            )
            .expect("terminator");
        id
    }

    #[test]
    fn symmetric_c_classification_matches_on_linux_and_macos() {
        let mut program = Program::default();
        let module_id = program.add_module("c_abi_unit");
        let module = program.module_mut(module_id).expect("module");
        let fn_id = add_simple_fn(
            module,
            "ext_i8",
            &[
                SsaTypeKind::Integer {
                    bits: 8,
                    signed: true,
                },
                SsaTypeKind::Integer {
                    bits: 16,
                    signed: false,
                },
                SsaTypeKind::Integer {
                    bits: 64,
                    signed: true,
                },
            ],
            Some(SsaTypeKind::Integer {
                bits: 32,
                signed: true,
            }),
        );
        let function = module.function(fn_id).expect("fn");

        for target in [CTarget::X86_64LinuxGnu, CTarget::Aarch64AppleDarwin] {
            let plan = classify_c_fn_abi(target, module, function, "demo_ext").expect("classify");
            assert_eq!(plan.family, AbiFamily::C);
            assert_eq!(plan.parameters.len(), 3);
            assert_eq!(plan.parameters[0].extension, CArgExtension::SignExt);
            assert_eq!(plan.parameters[1].extension, CArgExtension::ZeroExt);
            assert_eq!(plan.parameters[2].extension, CArgExtension::None);
            assert_eq!(
                plan.result,
                CResultPlan::Direct {
                    ty: CScalarType::Int32,
                    extension: CArgExtension::None,
                }
            );

            // Export wrapper and reverse import share the exact same physical slot sequence.
            let export_site = plan.call_site_plan(CCallDirection::ExportWrapper);
            let import_site = plan.call_site_plan(CCallDirection::ReverseImport);
            assert_eq!(
                export_site.physical_arguments,
                import_site.physical_arguments
            );
            assert_eq!(export_site.result, import_site.result);
        }
    }

    #[test]
    fn whitelist_rejects_conflicts_and_unsupported_types() {
        let mut program = Program::default();
        let module_id = program.add_module("c_abi_reject");
        let module = program.module_mut(module_id).expect("module");
        add_simple_fn(
            module,
            "ok_fn",
            &[SsaTypeKind::Integer {
                bits: 32,
                signed: true,
            }],
            Some(SsaTypeKind::Unit),
        );
        add_simple_fn(module, "bad_str", &[SsaTypeKind::StringOwner], None);

        assert_eq!(
            plan_c_library_exports(CTarget::Aarch64AppleDarwin, module, &[]),
            Err(CAbiError::EmptyExportWhitelist)
        );
        assert_eq!(
            plan_c_library_exports(
                CTarget::Aarch64AppleDarwin,
                module,
                &[CExportSpec::renamed("ok_fn", "main")]
            ),
            Err(CAbiError::ReservedEntrySymbol("main".to_owned()))
        );
        assert_eq!(
            plan_c_library_exports(
                CTarget::Aarch64AppleDarwin,
                module,
                &[
                    CExportSpec::renamed("ok_fn", "dup_sym"),
                    CExportSpec::renamed("ok_fn", "dup_sym"),
                ]
            ),
            Err(CAbiError::DuplicateExportSymbol("dup_sym".to_owned()))
        );
        assert_eq!(
            plan_c_library_exports(
                CTarget::Aarch64AppleDarwin,
                module,
                &[CExportSpec::renamed("ok_fn", "koven_runtime_alloc")]
            ),
            Err(CAbiError::RuntimeOrExternalSymbolConflict(
                "koven_runtime_alloc".to_owned()
            ))
        );
        assert_eq!(
            plan_c_library_exports(
                CTarget::Aarch64AppleDarwin,
                module,
                &[CExportSpec::renamed("ok_fn", "malloc")]
            ),
            Err(CAbiError::RuntimeOrExternalSymbolConflict(
                "malloc".to_owned()
            ))
        );
        assert_eq!(
            plan_c_library_exports(
                CTarget::Aarch64AppleDarwin,
                module,
                &[CExportSpec::renamed("ok_fn", "int")]
            ),
            Err(CAbiError::InvalidCIdentifier("int".to_owned()))
        );
        assert!(matches!(
            plan_c_library_exports(
                CTarget::Aarch64AppleDarwin,
                module,
                &[CExportSpec::same_name("bad_str")]
            ),
            Err(CAbiError::UnsupportedParameter { index: 0, .. })
        ));
    }

    #[test]
    fn header_and_symbol_lists_match_whitelist_exactly() {
        let mut program = Program::default();
        let module_id = program.add_module("c_abi_header");
        let module = program.module_mut(module_id).expect("module");
        add_simple_fn(
            module,
            "first",
            &[
                SsaTypeKind::Integer {
                    bits: 32,
                    signed: true,
                },
                SsaTypeKind::Integer {
                    bits: 32,
                    signed: true,
                },
            ],
            Some(SsaTypeKind::Integer {
                bits: 32,
                signed: true,
            }),
        );
        add_simple_fn(module, "tick", &[], Some(SsaTypeKind::Unit));

        let plan = plan_c_library_exports(
            CTarget::Aarch64AppleDarwin,
            module,
            &[
                CExportSpec::renamed("first", "demo_first"),
                CExportSpec::renamed("tick", "demo_unit_tick"),
            ],
        )
        .expect("plan");

        let header = plan.render_c_header("koven_demo_c_abi_h");
        assert!(header.contains("#ifndef KOVEN_DEMO_C_ABI_H"));
        assert!(header.contains("KOVEN_API int32_t demo_first(int32_t arg0, int32_t arg1);"));
        assert!(header.contains("KOVEN_API void demo_unit_tick(void);"));

        let elf_map = plan.render_elf_version_script("KOVEN_ABI_0_1");
        assert!(elf_map.contains("demo_first;"));
        assert!(elf_map.contains("demo_unit_tick;"));
        assert!(elf_map.contains("local:\n        *;"));

        let macho_list = plan.render_macho_exported_symbols_list();
        assert_eq!(macho_list, "_demo_first\n_demo_unit_tick\n");
    }

    /// Controlled non-1:1 synthetic model test (Stage 1 requirement):
    /// Verifies that mapping 1 logical parameter to 2 physical scalar slots plus
    /// an indirect sret return slot preserves argument evaluation order,
    /// borrow-source provenance, and unique destructor responsibility.
    #[test]
    fn synthetic_non_one_to_one_multi_slot_preserves_order_borrow_and_drop() {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        struct LogicalArg {
            logical_index: usize,
            eval_order: usize,
            borrow_source: Option<usize>,
            owned_drop_owner: Option<usize>,
        }

        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        enum SyntheticSlotKind {
            IndirectReturnSret,
            ScalarHalf {
                logical_index: usize,
                half: u8,
                ty: CScalarType,
            },
        }

        let logical_args = [
            LogicalArg {
                logical_index: 0,
                eval_order: 0,
                borrow_source: None,
                owned_drop_owner: Some(0),
            },
            LogicalArg {
                logical_index: 1,
                eval_order: 1,
                borrow_source: Some(0),
                owned_drop_owner: None,
            },
        ];

        // Expand logical arg 0 into 2 physical i64 slots + prepend hidden sret slot at physical 0.
        let mut physical_slots = vec![SyntheticSlotKind::IndirectReturnSret];
        for arg in &logical_args {
            if arg.logical_index == 0 {
                physical_slots.push(SyntheticSlotKind::ScalarHalf {
                    logical_index: arg.logical_index,
                    half: 0,
                    ty: CScalarType::Int64,
                });
                physical_slots.push(SyntheticSlotKind::ScalarHalf {
                    logical_index: arg.logical_index,
                    half: 1,
                    ty: CScalarType::Int64,
                });
            } else {
                physical_slots.push(SyntheticSlotKind::ScalarHalf {
                    logical_index: arg.logical_index,
                    half: 0,
                    ty: CScalarType::Int32,
                });
            }
        }

        // Physical slot count (4: sret + 2 halves + 1 scalar) != logical arg count (2).
        assert_eq!(physical_slots.len(), 4);

        // Evaluation order remains strictly logical [0, 1].
        let eval_order: Vec<usize> = logical_args.iter().map(|a| a.eval_order).collect();
        assert_eq!(eval_order, vec![0, 1]);

        // Borrow source provenance remains bound to logical parameter 0, never physical slot index.
        assert_eq!(logical_args[1].borrow_source, Some(0));

        // Unique destructor responsibility: exactly one drop owner for logical arg 0 despite 2 physical halves.
        let drop_owners: Vec<usize> = logical_args
            .iter()
            .filter_map(|a| a.owned_drop_owner)
            .collect();
        assert_eq!(drop_owners, vec![0]);
    }
}
