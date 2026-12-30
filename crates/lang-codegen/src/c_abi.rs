//! Backend-independent C ABI v0.1 classification, export whitelist validation,
//! and public header / symbol-list rendering.
//!
//! Decoupled from LLVM objects: consumes typed SSA signatures and target triples,
//! producing pure `CFnAbiPlan` / `CCallSitePlan` / `CLibraryExportPlan` records
//! shared symmetrically by C export wrappers and reverse C-import fixtures.

use std::collections::BTreeSet;
use std::fmt;

use crate::ssa::model::{
    EntityId, EntityType, Function, FunctionId, LoanKind, Module, SsaTypeId, SsaTypeKind,
};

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

/// Scalar types permitted across the C ABI boundary.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CScalarType {
    /// C11/C++ `bool` (`_Bool`, 1-byte ABI storage, `i1 zeroext` in LLVM IR).
    Bool,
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
    /// IEEE 754 binary32 floating-point (`float`).
    Float32,
    /// IEEE 754 binary64 floating-point (`double`).
    Float64,
}

impl CScalarType {
    /// Maps an SSA type kind to a C ABI scalar type.
    pub(crate) fn from_ssa_kind(kind: &SsaTypeKind) -> Option<Self> {
        match kind {
            SsaTypeKind::Boolean => Some(Self::Bool),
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
            SsaTypeKind::Float32 => Some(Self::Float32),
            SsaTypeKind::Float64 => Some(Self::Float64),
            _ => None,
        }
    }

    /// ABI storage bit width of this scalar type.
    #[must_use]
    pub const fn bits(self) -> u16 {
        match self {
            Self::Bool | Self::Int8 | Self::Uint8 => 8,
            Self::Int16 | Self::Uint16 => 16,
            Self::Int32 | Self::Uint32 | Self::Float32 => 32,
            Self::Int64 | Self::Uint64 | Self::Float64 => 64,
        }
    }

    /// Byte size of this scalar type.
    #[must_use]
    pub const fn size_bytes(self) -> usize {
        (self.bits() / 8) as usize
    }

    /// Natural alignment in bytes on supported targets.
    #[must_use]
    pub const fn alignment(self) -> usize {
        self.size_bytes()
    }

    /// Whether this scalar is a signed integer.
    #[must_use]
    pub const fn is_signed(self) -> bool {
        matches!(self, Self::Int8 | Self::Int16 | Self::Int32 | Self::Int64)
    }

    /// Whether this scalar is an IEEE 754 floating-point type.
    #[must_use]
    pub const fn is_float(self) -> bool {
        matches!(self, Self::Float32 | Self::Float64)
    }

    /// Standard C11/C++ type spelling.
    #[must_use]
    pub const fn c_type_name(self) -> &'static str {
        match self {
            Self::Bool => "bool",
            Self::Int8 => "int8_t",
            Self::Uint8 => "uint8_t",
            Self::Int16 => "int16_t",
            Self::Uint16 => "uint16_t",
            Self::Int32 => "int32_t",
            Self::Uint32 => "uint32_t",
            Self::Int64 => "int64_t",
            Self::Uint64 => "uint64_t",
            Self::Float32 => "float",
            Self::Float64 => "double",
        }
    }
}

/// Narrow-integer / boolean extension attribute required at the LLVM C ABI boundary.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CArgExtension {
    /// No extension attribute required (32/64-bit integers and IEEE 754 floats).
    None,
    /// Sign-extend narrow signed integer (`signext`).
    SignExt,
    /// Zero-extend boolean or narrow unsigned integer (`zeroext`).
    ZeroExt,
}

impl CArgExtension {
    /// Computes the required extension attribute for a scalar type on `target`.
    #[must_use]
    pub const fn for_scalar(target: CTarget, ty: CScalarType) -> Self {
        let _ = target;
        // Both SysV AMD64 and AAPCS64 Darwin require signext/zeroext on bool and <32-bit integers.
        match ty {
            CScalarType::Int8 | CScalarType::Int16 => Self::SignExt,
            CScalarType::Bool | CScalarType::Uint8 | CScalarType::Uint16 => Self::ZeroExt,
            CScalarType::Int32
            | CScalarType::Uint32
            | CScalarType::Int64
            | CScalarType::Uint64
            | CScalarType::Float32
            | CScalarType::Float64 => Self::None,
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

/// How a classified parameter is passed across the C ABI boundary.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CParamPassing {
    /// Passed directly by value (`T argN`).
    ByValue,
    /// Passed by non-null mutable pointer (`T *argN`) for Koven `inout x: T`.
    InOutPointer,
    /// Read-only UTF-8 byte slice (`const uint8_t *argN_ptr, size_t argN_len`) for `s: String`.
    StringView,
}

/// Physical C ABI representation of one argument slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CSlotKind {
    /// Scalar passed by value (`T`).
    Scalar(CScalarType),
    /// Non-null mutable pointer to scalar (`T *`).
    MutableScalarPtr(CScalarType),
    /// Read-only byte pointer (`const uint8_t *`).
    ConstBytePtr,
    /// Unsigned byte length or capacity (`size_t`).
    SizeT,
}

/// One physical argument slot mapped from a logical parameter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CPhysicalSlot {
    /// Logical parameter ordinal in the Koven signature.
    pub logical_index: usize,
    /// Physical parameter ordinal in the C ABI signature.
    pub physical_index: usize,
    /// Physical C ABI slot kind.
    pub kind: CSlotKind,
    /// Required narrow-integer extension attribute (`None` for pointers and `size_t`).
    pub extension: CArgExtension,
}

/// Classified C ABI parameter plan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CParamPlan {
    /// Logical parameter ordinal in the Koven signature.
    pub logical_index: usize,
    /// Parameter name stem used for header emission.
    pub name: String,
    /// Scalar type (`Some` for `ByValue`/`InOutPointer`, `None` for `StringView`).
    pub ty: Option<CScalarType>,
    /// By-value, mutable `inout` pointer, or read-only `StringView` passing.
    pub passing: CParamPassing,
    /// Extension attribute for single-slot scalar parameters (`None` for pointers / `StringView`).
    pub extension: CArgExtension,
    /// Physical slots carrying this logical parameter (1 for scalars, 2 for `StringView`).
    pub physical_slots: Vec<CPhysicalSlot>,
    /// True when the internal KovenNative function expects a shared-loan pointer to a stack slot.
    pub(crate) internal_shared_slot: bool,
    /// Underlying SSA type id for non-scalar stack-slot allocation (e.g. `StringOwner`).
    pub(crate) ssa_type: Option<SsaTypeId>,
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
                .map(|param| match param.passing {
                    CParamPassing::ByValue => format!(
                        "{} {}",
                        param.ty.expect("scalar param").c_type_name(),
                        param.name
                    ),
                    CParamPassing::InOutPointer => format!(
                        "{} *{}",
                        param.ty.expect("scalar inout param").c_type_name(),
                        param.name
                    ),
                    CParamPassing::StringView => {
                        format!("const uint8_t *{0}_ptr, size_t {0}_len", param.name)
                    }
                })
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
                        ty: Some(ty),
                        passing: CParamPassing::ByValue,
                        extension,
                        physical_slots: vec![CPhysicalSlot {
                            logical_index: p_idx,
                            physical_index: p_idx,
                            kind: CSlotKind::Scalar(ty),
                            extension,
                        }],
                        internal_shared_slot: false,
                        ssa_type: None,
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

    /// Returns true if any exported signature contains an `inout` scalar pointer parameter.
    #[must_use]
    pub fn has_inout_pointer(&self) -> bool {
        self.exports.iter().any(|export| {
            export
                .parameters
                .iter()
                .any(|param| param.passing == CParamPassing::InOutPointer)
        })
    }

    /// Returns true if any exported signature contains a read-only `StringView` parameter.
    #[must_use]
    pub fn has_string_view(&self) -> bool {
        self.exports.iter().any(|export| {
            export
                .parameters
                .iter()
                .any(|param| param.passing == CParamPassing::StringView)
        })
    }

    /// Returns true if any C export wrapper emits a runtime safety abort check.
    #[must_use]
    pub fn needs_runtime_abort(&self) -> bool {
        self.has_inout_pointer() || self.has_string_view()
    }

    /// Returns true if any C export wrapper needs the non-null empty-String sentinel.
    #[must_use]
    pub fn needs_empty_string_sentinel(&self) -> bool {
        self.has_string_view()
    }

    /// Returns true if any exported signature uses `size_t` (requiring `<stddef.h>`).
    #[must_use]
    pub fn uses_stddef(&self) -> bool {
        self.has_string_view()
    }

    /// Returns true if any exported signature uses `bool`.
    #[must_use]
    pub fn uses_bool(&self) -> bool {
        self.exports.iter().any(|export| {
            export
                .parameters
                .iter()
                .any(|param| param.ty == Some(CScalarType::Bool))
                || matches!(
                    export.result,
                    CResultPlan::Direct {
                        ty: CScalarType::Bool,
                        ..
                    }
                )
        })
    }

    /// Renders a C11/C++ compatible public header matching the validated export table.
    #[must_use]
    pub fn render_c_header(&self, header_guard: &str) -> String {
        let guard = symbols::sanitize_header_guard(header_guard);
        let mut out = String::new();
        out.push_str(&format!("#ifndef {guard}\n#define {guard}\n\n"));
        out.push_str("#include <stdint.h>\n");
        if self.uses_stddef() {
            out.push_str("#include <stddef.h>\n");
        }
        if self.uses_bool() {
            out.push_str("#include <stdbool.h>\n");
        }
        out.push('\n');
        out.push_str("#ifdef __cplusplus\nextern \"C\" {\n#endif\n\n");
        out.push_str("#ifndef KOVEN_API\n");
        out.push_str("  #if defined(__GNUC__) || defined(__clang__)\n");
        out.push_str("    #define KOVEN_API __attribute__((visibility(\"default\")))\n");
        out.push_str("  #else\n");
        out.push_str("    #define KOVEN_API\n");
        out.push_str("  #endif\n");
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

#[path = "c_abi_symbols.rs"]
mod symbols;

pub use symbols::{sanitize_library_header_guard, validate_c_export_symbol_name};

/// Classifies a single SSA function under the v0.1 C ABI contract.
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
    let mut next_physical_index = 0usize;
    for (index, &entity_id) in entry.parameters.iter().enumerate() {
        let entity_ty = function.entity(entity_id).map(|data| data.ty);
        let (ty_id, is_shared_loan, is_exclusive_loan) = match (entity_id, entity_ty) {
            (EntityId::Value(_), Some(EntityType::Value(ty_id))) => (ty_id, false, false),
            (
                EntityId::Loan(_),
                Some(EntityType::Loan {
                    kind: LoanKind::Shared,
                    target,
                }),
            ) => (target, true, false),
            (
                EntityId::Loan(_),
                Some(EntityType::Loan {
                    kind: LoanKind::Exclusive,
                    target,
                }),
            ) => (target, false, true),
            (EntityId::Place(_), _) => {
                return Err(CAbiError::UnsupportedParameter {
                    export_name: export_name.to_owned(),
                    index,
                    reason: "bare place parameters are excluded from C ABI",
                });
            }
            _ => {
                return Err(CAbiError::UnsupportedParameter {
                    export_name: export_name.to_owned(),
                    index,
                    reason: "missing or unsupported SSA parameter entity type",
                });
            }
        };
        let Some(kind) = module.type_kind(ty_id) else {
            return Err(CAbiError::UnsupportedParameter {
                export_name: export_name.to_owned(),
                index,
                reason: "unknown SSA type id",
            });
        };
        if matches!(kind, SsaTypeKind::StringOwner) && is_shared_loan {
            let ptr_slot = CPhysicalSlot {
                logical_index: index,
                physical_index: next_physical_index,
                kind: CSlotKind::ConstBytePtr,
                extension: CArgExtension::None,
            };
            let len_slot = CPhysicalSlot {
                logical_index: index,
                physical_index: next_physical_index + 1,
                kind: CSlotKind::SizeT,
                extension: CArgExtension::None,
            };
            next_physical_index += 2;
            parameters.push(CParamPlan {
                logical_index: index,
                name: format!("arg{index}"),
                ty: None,
                passing: CParamPassing::StringView,
                extension: CArgExtension::None,
                physical_slots: vec![ptr_slot, len_slot],
                internal_shared_slot: true,
                ssa_type: Some(ty_id),
            });
            continue;
        }
        let Some(scalar) = CScalarType::from_ssa_kind(kind) else {
            return Err(CAbiError::UnsupportedParameter {
                export_name: export_name.to_owned(),
                index,
                reason: "only fixed-width 8/16/32/64-bit integers, Boolean, Float, Double, and read-only String parameters are supported",
            });
        };
        let (passing, extension, slot_kind) = if is_exclusive_loan {
            (
                CParamPassing::InOutPointer,
                CArgExtension::None,
                CSlotKind::MutableScalarPtr(scalar),
            )
        } else {
            (
                CParamPassing::ByValue,
                CArgExtension::for_scalar(target, scalar),
                CSlotKind::Scalar(scalar),
            )
        };
        let physical_index = next_physical_index;
        next_physical_index += 1;
        parameters.push(CParamPlan {
            logical_index: index,
            name: format!("arg{index}"),
            ty: Some(scalar),
            passing,
            extension,
            physical_slots: vec![CPhysicalSlot {
                logical_index: index,
                physical_index,
                kind: slot_kind,
                extension,
            }],
            internal_shared_slot: is_shared_loan,
            ssa_type: Some(ty_id),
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
                            reason: "only Unit (void), fixed-width 8/16/32/64-bit integers, Boolean, Float, and Double are supported",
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

/// Validates an explicit `(FunctionId, export_name)` whitelist against an SSA module.
pub(crate) fn plan_c_library_exports_by_id(
    target: CTarget,
    module: &Module,
    bindings: &[(FunctionId, &str)],
) -> Result<CLibraryExportPlan, CAbiError> {
    if bindings.is_empty() {
        return Err(CAbiError::EmptyExportWhitelist);
    }

    let mut seen_exports = BTreeSet::new();
    let mut exports = Vec::with_capacity(bindings.len());

    for &(function_id, export_name) in bindings {
        if !seen_exports.insert(export_name) {
            return Err(CAbiError::DuplicateExportSymbol(export_name.to_owned()));
        }
        let function = module
            .function(function_id)
            .ok_or_else(|| CAbiError::UnknownExportFunction(export_name.to_owned()))?;
        let plan = classify_c_fn_abi(target, module, function, export_name)?;
        exports.push(plan);
    }

    Ok(CLibraryExportPlan { target, exports })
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

#[cfg(test)]
#[path = "c_abi_tests.rs"]
mod tests;
