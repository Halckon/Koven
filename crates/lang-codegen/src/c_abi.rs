//! Backend-independent C ABI v0.1 classification, export whitelist validation,
//! and public header / symbol-list rendering.
//!
//! Decoupled from LLVM objects: consumes typed SSA signatures and target triples,
//! producing pure `CFnAbiPlan` / `CCallSitePlan` / `CLibraryExportPlan` records
//! shared symmetrically by C export wrappers and reverse C-import fixtures.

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
    /// Exclusive non-null pointer pair (`T *argN_val, bool *argN_present`) for `inout x: T?`.
    NullableScalarInOutPtr,
    /// Read-only UTF-8 byte slice (`const uint8_t *argN_ptr, size_t argN_len`) for `s: String`.
    StringView,
    /// Nullable read-only UTF-8 byte slice (`const uint8_t *argN_ptr, size_t argN_len, bool argN_present`) for `s: String?`.
    NullableStringView,
    /// Caller-buffered mutable UTF-8 string (`uint8_t *argN_ptr, size_t argN_cap, size_t *argN_len`) for `inout s: String`.
    InOutStringBuffer,
    /// Read-only numeric scalar sequence view (`const T *argN_ptr, size_t argN_len`) for `List<T>` / `Array<T>`.
    ScalarSliceView,
    /// Nullable read-only scalar sequence view (`const T *argN_ptr, size_t argN_len, bool argN_present`) for `List<T>?` / `Array<T>?`.
    NullableScalarSliceView,
    /// Read-only non-null pointer to POD struct (`const S *argN`) indexed into `pod_structs`.
    PodStructConstPtr(usize),
    /// Exclusive non-null pointer to POD struct (`S *argN`) for `inout x: S`.
    PodStructInOutPtr(usize),
    /// Nullable read-only pointer to POD struct (`const S *argN`, `NULL` = `null`) for `x: S?`.
    NullablePodStructPtr(usize),
    /// Exclusive non-null pointer pair (`S *argN_val, bool *argN_present`) for `inout x: S?`.
    NullablePodStructInOutPtr(usize),
    /// Read-only POD struct sequence view (`const S *argN_ptr, size_t argN_len`) for `List<S>` / `Array<S>`.
    PodStructSliceView(usize),
    /// Nullable read-only POD struct sequence view (`const S *argN_ptr, size_t argN_len, bool argN_present`) for `List<S>?` / `Array<S>?`.
    NullablePodStructSliceView(usize),
    /// Borrowed non-null opaque handle (`const Koven_T *argN`) for `h: T`.
    OpaqueHandlePtr(usize),
    /// Borrowed nullable opaque handle (`const Koven_T *argN`, `NULL` = `null`) for `h: T?`.
    NullableOpaqueHandlePtr(usize),
    /// Exclusive non-null opaque handle (`Koven_T **argN`, `*argN` non-null) for `inout h: T`.
    OpaqueHandleInOutPtr(usize),
    /// Exclusive nullable opaque handle (`Koven_T **argN`, `argN` non-null, `*argN` may be `NULL`) for `inout h: T?`.
    NullableOpaqueHandleInOutPtr(usize),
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
    /// Non-null mutable pointer to boolean presence flag (`bool *`).
    MutableBoolPtr,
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
    /// Nullable caller-supplied fixed-buffer output (`uint8_t *out_ptr, size_t out_cap, size_t *out_len`)
    /// returning `int32_t` status (`0` = ok, `1` = buffer too small, `2` = null).
    NullableStringBuffer,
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
    /// Nullable owned opaque heap-class handle (`Koven_T *`, `NULL` = `null`); release non-null with `<T>_free`.
    NullableOpaqueHandleOut {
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
            Self::StringBuffer | Self::NullableStringBuffer => "int32_t",
            Self::NullableScalarOut { .. } | Self::NullablePodStructOut { .. } => "bool",
            Self::OpaqueHandleOut { .. } | Self::NullableOpaqueHandleOut { .. } => "void *",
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
            CResultPlan::StringBuffer | CResultPlan::NullableStringBuffer => {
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
            CResultPlan::OpaqueHandleOut { handle_index }
            | CResultPlan::NullableOpaqueHandleOut { handle_index }
                if self.has_inout_string() =>
            {
                physical_arguments.push(CPhysicalSlot {
                    logical_index: self.parameters.len(),
                    physical_index: physical_arguments.len(),
                    kind: CSlotKind::MutableHandlePtr(handle_index),
                    extension: CArgExtension::None,
                });
            }
            CResultPlan::Void
            | CResultPlan::Direct { .. }
            | CResultPlan::OpaqueHandleOut { .. }
            | CResultPlan::NullableOpaqueHandleOut { .. } => {}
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

#[path = "c_abi_callback.rs"]
mod callback;
#[path = "c_abi_classify.rs"]
mod classify;
#[path = "c_abi_classify_ret.rs"]
mod classify_ret;
#[path = "c_abi_classify_slice.rs"]
mod classify_slice;
#[path = "c_abi_error.rs"]
mod error;
#[path = "c_abi_handle.rs"]
mod handle;
#[cfg(test)]
#[path = "c_abi_import.rs"]
mod import;
#[cfg(test)]
#[path = "c_abi_import_cstr.rs"]
mod import_cstr;
#[cfg(test)]
#[path = "c_abi_import_link.rs"]
mod import_link;
#[path = "c_abi_plan.rs"]
mod plan;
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
pub use error::CAbiError;
pub use handle::COpaqueHandleDef;
pub(crate) use handle::extract_opaque_handle_metadata;
#[cfg(test)]
pub(crate) use import::{CImportFnPlan, CImportLinkError, CImportPlan, CImportPlanError};
#[cfg(test)]
pub(crate) use import_cstr::{
    CImportCStringError, decode_explicit_c_string, encode_explicit_c_string,
};
#[cfg(test)]
pub(crate) use import_link::{CLinkInput, CLinkInputError, render_c_import_linker_args};
pub use plan::CLibraryExportPlan;
pub(crate) use pod::extract_pod_struct_metadata;
pub use pod::{CPodField, CPodFieldType, CPodStructDef};
pub use symbols::{sanitize_library_header_guard, validate_c_export_symbol_name};

#[cfg(test)]
#[path = "c_abi_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "c_abi_tests_extra.rs"]
mod tests_extra;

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
#[path = "c_abi_v04_tests_extra.rs"]
mod v04_tests_extra;

#[cfg(test)]
#[path = "c_abi_v05_tests.rs"]
mod v05_tests;

#[cfg(test)]
#[path = "c_abi_v06_tests.rs"]
mod v06_tests;

#[cfg(test)]
#[path = "c_abi_v07_tests.rs"]
mod v07_tests;

#[cfg(test)]
#[path = "c_abi_v08_tests.rs"]
mod v08_tests;

#[cfg(test)]
#[path = "c_abi_v09_tests.rs"]
mod v09_tests;
