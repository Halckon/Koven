//! Backend-independent C ABI v0.1 classification, export whitelist validation,
//! and public header / symbol-list rendering.
//!
//! Decoupled from LLVM objects: consumes typed SSA signatures and target triples,
//! producing pure `CFnAbiPlan` / `CCallSitePlan` / `CLibraryExportPlan` records
//! shared symmetrically by C export wrappers and reverse C-import fixtures.

use std::collections::BTreeSet;
use std::fmt;

#[cfg(test)]
use crate::ssa::model::{EntityType, LoanKind, Module};
use crate::ssa::model::{FunctionId, SsaTypeId, SsaTypeKind};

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
    /// Unicode scalar value (`uint32_t`, validated at C ABI entry).
    Char,
}

impl CScalarType {
    /// Maps an SSA type kind to a C ABI scalar type.
    pub(crate) fn from_ssa_kind(kind: &SsaTypeKind) -> Option<Self> {
        match kind {
            SsaTypeKind::Boolean => Some(Self::Bool),
            SsaTypeKind::Char => Some(Self::Char),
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
            Self::Int32 | Self::Uint32 | Self::Float32 | Self::Char => 32,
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

    /// Whether this scalar has bit-identical C and Koven memory layout for zero-copy slice views.
    #[must_use]
    pub const fn is_numeric_slice_element(self) -> bool {
        !matches!(self, Self::Bool | Self::Char)
    }

    /// Whether this scalar is permitted as an element of a read-only `List<T>` / `Array<T>` C ABI view.
    /// `Char` (`uint32_t`) is validated element-wise as a Unicode scalar value and `Bool` (`bool`)
    /// is validated element-wise as `0` or `1` at wrapper entry.
    #[must_use]
    pub const fn is_slice_view_element(self) -> bool {
        let _ = self;
        true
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
            Self::Char => "uint32_t",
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
            | CScalarType::Float64
            | CScalarType::Char => Self::None,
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
    /// Passed by nullable read-only pointer (`const T *argN`, `NULL` = `null`) for `x: T?`.
    NullableScalarPtr,
    /// Read-only UTF-8 byte slice (`const uint8_t *argN_ptr, size_t argN_len`) for `s: String`.
    StringView,
    /// Caller-buffered mutable UTF-8 string (`uint8_t *argN_ptr, size_t argN_cap, size_t *argN_len`) for `inout s: String`.
    InOutStringBuffer,
    /// Read-only numeric scalar sequence view (`const T *argN_ptr, size_t argN_len`) for `List<T>` / `Array<T>`.
    ScalarSliceView,
    /// Read-only non-null pointer to POD struct (`const S *argN`) indexed into `pod_structs`.
    PodStructConstPtr(usize),
    /// Exclusive non-null pointer to POD struct (`S *argN`) for `inout x: S`.
    PodStructInOutPtr(usize),
    /// Nullable read-only pointer to POD struct (`const S *argN`, `NULL` = `null`) for `x: S?`.
    NullablePodStructPtr(usize),
    /// Read-only POD struct sequence view (`const S *argN_ptr, size_t argN_len`) for `List<S>` / `Array<S>`.
    PodStructSliceView(usize),
    /// Borrowed non-null opaque handle (`const Koven_T *argN`) for `h: T`.
    OpaqueHandlePtr(usize),
    /// Exclusive non-null opaque handle (`Koven_T *argN`) for `inout h: T`.
    OpaqueHandleInOutPtr(usize),
    /// Read-only synchronous borrowed callback (`ret (*argN_fn)(..., void *user_data), void *argN_data`).
    CallbackFn(usize),
}

/// Physical C ABI representation of one argument slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CSlotKind {
    /// Scalar passed by value (`T`).
    Scalar(CScalarType),
    /// Non-null mutable pointer to scalar (`T *`).
    MutableScalarPtr(CScalarType),
    /// Nullable read-only pointer to scalar (`const T *`).
    ConstScalarPtr(CScalarType),
    /// Non-null read-only pointer to POD struct (`const S *`).
    ConstStructPtr(usize),
    /// Non-null mutable pointer to POD struct (`S *`).
    MutableStructPtr(usize),
    /// Non-null read-only opaque handle (`const Koven_T *`).
    ConstHandlePtr(usize),
    /// Non-null mutable opaque handle (`Koven_T *`).
    MutableHandlePtr(usize),
    /// Read-only byte pointer (`const uint8_t *`).
    ConstBytePtr,
    /// Writable output byte pointer (`uint8_t *`).
    MutableBytePtr,
    /// Unsigned byte length or capacity (`size_t`).
    SizeT,
    /// Non-null pointer to output byte length (`size_t *`).
    MutableSizeTPtr,
    /// Non-null synchronous callback function pointer indexed into `callbacks`.
    CallbackFnPtr(usize),
    /// Opaque caller context pointer (`void *`) forwarded to a callback.
    UserDataPtr,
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
    /// Direct scalar return with optional extension attribute.
    Direct {
        /// Scalar return type.
        ty: CScalarType,
        /// Required extension attribute on the return value.
        extension: CArgExtension,
    },
    /// Caller-supplied fixed-buffer output (`uint8_t *out_ptr, size_t out_cap, size_t *out_len`)
    /// returning `int32_t` status (`0` = ok, `1` = buffer too small).
    StringBuffer,
    /// Nullable scalar return via out-pointer (`T *out_val`) returning `bool` (`true` = present).
    NullableScalarOut {
        /// Inner scalar type written to `*out_val` when present.
        ty: CScalarType,
    },
    /// POD struct return via non-null out-pointer (`S *out_val`) returning `void`.
    PodStructOut {
        /// Index into `CLibraryExportPlan::pod_structs`.
        struct_index: usize,
    },
    /// Nullable POD struct return via out-pointer (`S *out_val`) returning `bool` (`true` = present).
    NullablePodStructOut {
        /// Index into `CLibraryExportPlan::pod_structs`.
        struct_index: usize,
    },
    /// Owned opaque heap-class handle returned directly (`Koven_T *`); release with `<T>_free`.
    OpaqueHandleOut {
        /// Index into `CLibraryExportPlan::opaque_handles`.
        handle_index: usize,
    },
}

impl CResultPlan {
    /// Standard C return type spelling.
    #[must_use]
    pub const fn c_type_name(self) -> &'static str {
        match self {
            Self::Void | Self::PodStructOut { .. } => "void",
            Self::Direct { ty, .. } => ty.c_type_name(),
            Self::StringBuffer => "int32_t",
            Self::NullableScalarOut { .. } | Self::NullablePodStructOut { .. } => "bool",
            Self::OpaqueHandleOut { .. } => "void *",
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
    /// Underlying SSA return type id for non-scalar return handling (e.g. `StringOwner` drop).
    pub(crate) result_ssa_type: Option<SsaTypeId>,
}

impl CFnAbiPlan {
    /// Returns true if any parameter is a caller-buffered `inout String`.
    #[must_use]
    pub fn has_inout_string(&self) -> bool {
        self.parameters
            .iter()
            .any(|param| param.passing == CParamPassing::InOutStringBuffer)
    }

    /// Standard C return type spelling for the exported wrapper.
    #[must_use]
    pub fn c_return_type_name(&self) -> &'static str {
        if self.has_inout_string() {
            "int32_t"
        } else {
            self.result.c_type_name()
        }
    }

    /// Builds a symmetric call-site binding plan for either export wrapping or reverse import.
    #[must_use]
    pub fn call_site_plan(&self, direction: CCallDirection) -> CCallSitePlan {
        let mut physical_arguments: Vec<CPhysicalSlot> = self
            .parameters
            .iter()
            .flat_map(|param| param.physical_slots.iter().copied())
            .collect();
        match self.result {
            CResultPlan::StringBuffer => {
                let logical_index = self.parameters.len();
                let base = physical_arguments.len();
                for (offset, kind) in [
                    CSlotKind::MutableBytePtr,
                    CSlotKind::SizeT,
                    CSlotKind::MutableSizeTPtr,
                ]
                .into_iter()
                .enumerate()
                {
                    physical_arguments.push(CPhysicalSlot {
                        logical_index,
                        physical_index: base + offset,
                        kind,
                        extension: CArgExtension::None,
                    });
                }
            }
            CResultPlan::NullableScalarOut { ty } => {
                physical_arguments.push(CPhysicalSlot {
                    logical_index: self.parameters.len(),
                    physical_index: physical_arguments.len(),
                    kind: CSlotKind::MutableScalarPtr(ty),
                    extension: CArgExtension::None,
                });
            }
            CResultPlan::PodStructOut { struct_index }
            | CResultPlan::NullablePodStructOut { struct_index } => {
                physical_arguments.push(CPhysicalSlot {
                    logical_index: self.parameters.len(),
                    physical_index: physical_arguments.len(),
                    kind: CSlotKind::MutableStructPtr(struct_index),
                    extension: CArgExtension::None,
                });
            }
            CResultPlan::Direct { ty, .. } if self.has_inout_string() => {
                physical_arguments.push(CPhysicalSlot {
                    logical_index: self.parameters.len(),
                    physical_index: physical_arguments.len(),
                    kind: CSlotKind::MutableScalarPtr(ty),
                    extension: CArgExtension::None,
                });
            }
            CResultPlan::OpaqueHandleOut { handle_index } if self.has_inout_string() => {
                physical_arguments.push(CPhysicalSlot {
                    logical_index: self.parameters.len(),
                    physical_index: physical_arguments.len(),
                    kind: CSlotKind::MutableHandlePtr(handle_index),
                    extension: CArgExtension::None,
                });
            }
            CResultPlan::Void
            | CResultPlan::Direct { .. }
            | CResultPlan::OpaqueHandleOut { .. } => {}
        }
        CCallSitePlan {
            family: self.family,
            target: self.target,
            direction,
            symbol_name: self.export_name.clone(),
            physical_arguments,
            result: self.result,
        }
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
    /// Topologically ordered C11/C++17 POD struct definitions referenced by `exports`.
    pub pod_structs: Vec<CPodStructDef>,
    /// Opaque heap-class handle definitions referenced by `exports`.
    pub opaque_handles: Vec<COpaqueHandleDef>,
    /// Read-only synchronous callback signatures referenced by `exports`.
    pub callbacks: Vec<CCallbackSignature>,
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
                result_ssa_type: None,
            });
        }
        Ok(Self {
            target,
            pod_structs: Vec::new(),
            opaque_handles: Vec::new(),
            callbacks: Vec::new(),
            exports,
        })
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

    /// Returns true if any exported signature contains a caller-buffered `inout String` parameter.
    #[must_use]
    pub fn has_inout_string(&self) -> bool {
        self.exports.iter().any(CFnAbiPlan::has_inout_string)
    }

    /// Returns true if any exported signature returns a `String` via fixed-buffer output.
    #[must_use]
    pub fn has_string_buffer_return(&self) -> bool {
        self.exports
            .iter()
            .any(|export| export.result == CResultPlan::StringBuffer)
    }

    /// Returns SSA `StringOwner` type ids that C export wrappers must drop after copying.
    pub(crate) fn string_buffer_return_types(&self) -> BTreeSet<SsaTypeId> {
        let mut types: BTreeSet<SsaTypeId> = self
            .exports
            .iter()
            .filter(|export| export.result == CResultPlan::StringBuffer)
            .filter_map(|export| export.result_ssa_type)
            .collect();
        for export in &self.exports {
            for param in &export.parameters {
                if param.passing == CParamPassing::InOutStringBuffer
                    && let Some(ty) = param.ssa_type
                {
                    types.insert(ty);
                }
            }
        }
        types
    }

    /// Returns true if any exported signature accepts a `Char` input (value, `inout`, nullable, slice, or POD field).
    #[must_use]
    pub fn has_char_input(&self) -> bool {
        self.exports.iter().any(|export| {
            export.parameters.iter().any(|param| {
                param.ty == Some(CScalarType::Char)
                    || matches!(
                        param.passing,
                        CParamPassing::PodStructConstPtr(idx)
                            | CParamPassing::PodStructInOutPtr(idx)
                            | CParamPassing::NullablePodStructPtr(idx)
                            | CParamPassing::PodStructSliceView(idx)
                            if self.pod_structs[idx].has_char_field(&self.pod_structs)
                    )
            })
        })
    }

    /// Returns true if any exported signature returns a nullable value via `bool` + `out_val`.
    #[must_use]
    pub fn has_nullable_scalar_return(&self) -> bool {
        self.exports.iter().any(|export| {
            matches!(
                export.result,
                CResultPlan::NullableScalarOut { .. } | CResultPlan::NullablePodStructOut { .. }
            )
        })
    }

    /// Returns true if any exported signature contains a read-only `ScalarSliceView` parameter.
    #[must_use]
    pub fn has_scalar_slice_view(&self) -> bool {
        self.exports.iter().any(|export| {
            export
                .parameters
                .iter()
                .any(|param| param.passing == CParamPassing::ScalarSliceView)
        })
    }

    /// Returns true if any exported signature contains a read-only `PodStructSliceView` parameter.
    #[must_use]
    pub fn has_pod_slice_view(&self) -> bool {
        self.exports.iter().any(|export| {
            export
                .parameters
                .iter()
                .any(|param| matches!(param.passing, CParamPassing::PodStructSliceView(_)))
        })
    }

    /// Returns the minimum alignment (in bytes) required for the empty view sentinel.
    #[must_use]
    pub fn min_sentinel_alignment(&self) -> u32 {
        self.exports
            .iter()
            .flat_map(|export| export.parameters.iter())
            .filter_map(|param| match param.passing {
                CParamPassing::ScalarSliceView => param.ty.map(|ty| ty.alignment() as u32),
                CParamPassing::PodStructSliceView(idx) => {
                    let (_, align) = self.pod_structs[idx].layout(&self.pod_structs);
                    Some(align as u32)
                }
                _ => None,
            })
            .max()
            .unwrap_or(1)
            .max(1)
    }

    /// Returns true if any exported signature uses a POD struct parameter or return.
    #[must_use]
    pub fn has_pod_struct(&self) -> bool {
        !self.pod_structs.is_empty()
    }

    /// Returns true if any exported signature uses an opaque resource handle.
    #[must_use]
    pub fn has_opaque_handle(&self) -> bool {
        !self.opaque_handles.is_empty()
    }

    /// Returns true if any exported signature uses a read-only synchronous callback.
    #[must_use]
    pub fn has_callback(&self) -> bool {
        !self.callbacks.is_empty()
    }

    /// Returns SSA `HeapOwner` type ids that require `koven.drop.t*` for `<T>_free`.
    pub(crate) fn opaque_handle_drop_types(&self) -> BTreeSet<SsaTypeId> {
        self.opaque_handles.iter().map(|h| h.ssa_type).collect()
    }

    /// Returns true if any C export wrapper emits a runtime safety abort check.
    #[must_use]
    pub fn needs_runtime_abort(&self) -> bool {
        self.has_inout_pointer()
            || self.has_string_view()
            || self.has_inout_string()
            || self.has_string_buffer_return()
            || self.has_char_input()
            || self.has_nullable_scalar_return()
            || self.has_scalar_slice_view()
            || self.has_pod_struct()
            || self.has_opaque_handle()
            || self.has_callback()
    }

    /// Returns true if any C export wrapper needs the non-null empty-view sentinel.
    #[must_use]
    pub fn needs_empty_string_sentinel(&self) -> bool {
        self.has_string_view()
            || self.has_inout_string()
            || self.has_scalar_slice_view()
            || self.has_pod_slice_view()
            || self.callbacks.iter().any(|cb| cb.ret_string.is_some())
    }

    /// Returns true if any exported signature uses `size_t` (requiring `<stddef.h>`).
    #[must_use]
    pub fn uses_stddef(&self) -> bool {
        self.has_string_view()
            || self.has_inout_string()
            || self.has_string_buffer_return()
            || self.has_scalar_slice_view()
            || self.has_pod_slice_view()
            || self.callbacks.iter().any(CCallbackSignature::needs_stddef)
    }

    /// Returns true if any exported signature uses `bool` (including `bool` fields in POD structs).
    #[must_use]
    pub fn uses_bool(&self) -> bool {
        self.pod_structs
            .iter()
            .any(|pod| pod.has_bool_field(&self.pod_structs))
            || self.callbacks.iter().any(CCallbackSignature::needs_stdbool)
            || self.exports.iter().any(|export| {
                export
                    .parameters
                    .iter()
                    .any(|param| param.ty == Some(CScalarType::Bool))
                    || matches!(
                        export.result,
                        CResultPlan::Direct {
                            ty: CScalarType::Bool,
                            ..
                        } | CResultPlan::NullableScalarOut { .. }
                            | CResultPlan::NullablePodStructOut { .. }
                    )
            })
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

#[path = "c_abi_callback.rs"]
mod callback;
#[path = "c_abi_classify.rs"]
mod classify;
#[path = "c_abi_handle.rs"]
mod handle;
#[path = "c_abi_pod.rs"]
mod pod;
#[path = "c_abi_render.rs"]
mod render;
#[path = "c_abi_symbols.rs"]
mod symbols;

pub use callback::{CCallbackNullableRet, CCallbackParam, CCallbackParamKind, CCallbackSignature};
pub(crate) use classify::plan_c_library_exports_by_id_with_meta;
#[cfg(test)]
pub(crate) use classify::{classify_c_fn_abi, plan_c_library_exports};
pub use handle::COpaqueHandleDef;
pub(crate) use handle::extract_opaque_handle_metadata;
pub(crate) use pod::extract_pod_struct_metadata;
pub use pod::{CPodField, CPodFieldType, CPodStructDef};
pub use symbols::{sanitize_library_header_guard, validate_c_export_symbol_name};

#[cfg(test)]
#[path = "c_abi_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "c_abi_v02_tests.rs"]
mod v02_tests;

#[cfg(test)]
#[path = "c_abi_v03_tests.rs"]
mod v03_tests;

#[cfg(test)]
#[path = "c_abi_v04_tests.rs"]
mod v04_tests;

#[cfg(test)]
#[path = "c_abi_v05_tests.rs"]
mod v05_tests;

#[cfg(test)]
#[path = "c_abi_v06_tests.rs"]
mod v06_tests;
