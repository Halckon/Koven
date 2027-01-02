//! Validated C ABI library export plan and aggregate capability queries.

use std::collections::BTreeSet;

use crate::ssa::model::{FunctionId, SsaTypeId};

use super::{
    AbiFamily, CAbiError, CArgExtension, CCallbackSignature, CFnAbiPlan, COpaqueHandleDef,
    CParamPassing, CParamPlan, CPhysicalSlot, CPodStructDef, CResultPlan, CScalarType, CSlotKind,
    CTarget, validate_c_export_symbol_name,
};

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
            export.parameters.iter().any(|param| {
                matches!(
                    param.passing,
                    CParamPassing::InOutPointer | CParamPassing::NullableScalarInOutPtr
                )
            })
        })
    }

    /// Returns true if any exported signature contains an `inout` nullable scalar or POD parameter.
    #[must_use]
    pub fn has_nullable_inout_param(&self) -> bool {
        self.exports.iter().any(|export| {
            export.parameters.iter().any(|param| {
                matches!(
                    param.passing,
                    CParamPassing::NullableScalarInOutPtr
                        | CParamPassing::NullablePodStructInOutPtr(_)
                )
            })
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

    /// Returns true if any exported signature contains a read-only `NullableStringView` parameter.
    #[must_use]
    pub fn has_nullable_string_view(&self) -> bool {
        self.exports.iter().any(|export| {
            export
                .parameters
                .iter()
                .any(|param| param.passing == CParamPassing::NullableStringView)
        })
    }

    /// Returns true if any exported signature contains a caller-buffered `inout String` parameter.
    #[must_use]
    pub fn has_inout_string(&self) -> bool {
        self.exports.iter().any(CFnAbiPlan::has_inout_string)
    }

    /// Returns true if any exported signature returns a `String` or `String?` via fixed-buffer output.
    #[must_use]
    pub fn has_string_buffer_return(&self) -> bool {
        self.exports.iter().any(|export| {
            matches!(
                export.result,
                CResultPlan::StringBuffer | CResultPlan::NullableStringBuffer
            )
        })
    }

    /// Returns SSA `StringOwner` type ids that C export wrappers must drop after copying.
    pub(crate) fn string_buffer_return_types(&self) -> BTreeSet<SsaTypeId> {
        let mut types: BTreeSet<SsaTypeId> = self
            .exports
            .iter()
            .filter(|export| {
                matches!(
                    export.result,
                    CResultPlan::StringBuffer | CResultPlan::NullableStringBuffer
                )
            })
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
                            | CParamPassing::NullablePodStructInOutPtr(idx)
                            | CParamPassing::PodStructSliceView(idx)
                            | CParamPassing::NullablePodStructSliceView(idx)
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

    /// Returns true if any exported signature contains a read-only `NullableScalarSliceView` parameter.
    #[must_use]
    pub fn has_nullable_scalar_slice_view(&self) -> bool {
        self.exports.iter().any(|export| {
            export
                .parameters
                .iter()
                .any(|param| param.passing == CParamPassing::NullableScalarSliceView)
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

    /// Returns true if any exported signature contains a read-only `NullablePodStructSliceView` parameter.
    #[must_use]
    pub fn has_nullable_pod_slice_view(&self) -> bool {
        self.exports.iter().any(|export| {
            export
                .parameters
                .iter()
                .any(|param| matches!(param.passing, CParamPassing::NullablePodStructSliceView(_)))
        })
    }

    /// Returns the minimum alignment (in bytes) required for the empty view sentinel.
    #[must_use]
    pub fn min_sentinel_alignment(&self) -> u32 {
        self.exports
            .iter()
            .flat_map(|export| export.parameters.iter())
            .filter_map(|param| match param.passing {
                CParamPassing::ScalarSliceView | CParamPassing::NullableScalarSliceView => {
                    param.ty.map(|ty| ty.alignment() as u32)
                }
                CParamPassing::PodStructSliceView(idx)
                | CParamPassing::NullablePodStructSliceView(idx) => {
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
            || self.has_nullable_inout_param()
            || self.has_string_view()
            || self.has_nullable_string_view()
            || self.has_inout_string()
            || self.has_string_buffer_return()
            || self.has_char_input()
            || self.has_nullable_scalar_return()
            || self.has_scalar_slice_view()
            || self.has_nullable_scalar_slice_view()
            || self.has_nullable_pod_slice_view()
            || self.has_pod_struct()
            || self.has_opaque_handle()
            || self.has_callback()
    }

    /// Returns true if any C export wrapper needs the non-null empty-view sentinel.
    #[must_use]
    pub fn needs_empty_string_sentinel(&self) -> bool {
        self.has_string_view()
            || self.has_nullable_string_view()
            || self.has_inout_string()
            || self.has_scalar_slice_view()
            || self.has_nullable_scalar_slice_view()
            || self.has_pod_slice_view()
            || self.has_nullable_pod_slice_view()
            || self.callbacks.iter().any(|cb| cb.ret_string.is_some())
    }

    /// Returns true if any exported signature uses `size_t` (requiring `<stddef.h>`).
    #[must_use]
    pub fn uses_stddef(&self) -> bool {
        self.has_string_view()
            || self.has_nullable_string_view()
            || self.has_inout_string()
            || self.has_string_buffer_return()
            || self.has_scalar_slice_view()
            || self.has_nullable_scalar_slice_view()
            || self.has_pod_slice_view()
            || self.has_nullable_pod_slice_view()
            || self.callbacks.iter().any(CCallbackSignature::needs_stddef)
    }

    /// Returns true if any exported signature uses `bool` (including `bool` fields in POD structs).
    #[must_use]
    pub fn uses_bool(&self) -> bool {
        self.pod_structs
            .iter()
            .any(|pod| pod.has_bool_field(&self.pod_structs))
            || self.has_nullable_inout_param()
            || self.has_nullable_string_view()
            || self.has_nullable_scalar_slice_view()
            || self.has_nullable_pod_slice_view()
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
