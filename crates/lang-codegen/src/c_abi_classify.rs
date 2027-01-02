//! SSA-to-C-ABI function classification and whitelist planning.

use std::collections::{BTreeMap, BTreeSet};

use crate::ssa::model::{
    EntityId, EntityType, Function, FunctionId, LoanKind, Module, SequentialContainerKind,
    SsaTypeId, SsaTypeKind,
};

#[cfg(test)]
use super::CExportSpec;
use super::{
    AbiFamily, CAbiError, CArgExtension, CFnAbiPlan, CLibraryExportPlan, CParamPassing, CParamPlan,
    CPhysicalSlot, CResultPlan, CScalarType, CSlotKind, CTarget,
    callback::{CCallbackSignature, classify_callback_signature},
    handle::{COpaqueHandleMeta, COpaqueHandleRegistry},
    pod::{CPodStructMeta, CPodStructRegistry},
    validate_c_export_symbol_name,
};

/// Returns the inner scalar type when `kind` is a non-niche `InlineNullable` wrapping a C scalar.
fn nullable_scalar_from_ssa_kind(module: &Module, kind: &SsaTypeKind) -> Option<CScalarType> {
    let SsaTypeKind::InlineNullable {
        inner,
        niche: false,
    } = kind
    else {
        return None;
    };
    module
        .type_kind(*inner)
        .and_then(CScalarType::from_ssa_kind)
}

/// Returns the inner aggregate `SsaTypeId` when `kind` is a non-niche `InlineNullable` wrapping an `Aggregate`.
fn nullable_aggregate_inner_from_ssa_kind(
    module: &Module,
    kind: &SsaTypeKind,
) -> Option<SsaTypeId> {
    let SsaTypeKind::InlineNullable {
        inner,
        niche: false,
    } = kind
    else {
        return None;
    };
    matches!(
        module.type_kind(*inner),
        Some(SsaTypeKind::Aggregate { .. })
    )
    .then_some(*inner)
}

/// Classifies a single SSA function under the C ABI contract (standalone test entry).
#[cfg(test)]
pub(crate) fn classify_c_fn_abi(
    target: CTarget,
    module: &Module,
    function: &Function,
    export_name: &str,
) -> Result<CFnAbiPlan, CAbiError> {
    let mut pods = CPodStructRegistry::new(None);
    let mut handles = COpaqueHandleRegistry::new(None);
    let mut callbacks = Vec::new();
    classify_c_fn_abi_with_registries(
        target,
        module,
        function,
        export_name,
        &mut pods,
        &mut handles,
        &mut callbacks,
    )
}

/// Classifies a single SSA function under the C ABI contract, registering POD structs and opaque handles.
fn classify_c_fn_abi_with_registries(
    target: CTarget,
    module: &Module,
    function: &Function,
    export_name: &str,
    pods: &mut CPodStructRegistry<'_>,
    handles: &mut COpaqueHandleRegistry<'_>,
    callbacks: &mut Vec<CCallbackSignature>,
) -> Result<CFnAbiPlan, CAbiError> {
    validate_c_export_symbol_name(export_name)?;

    if function.borrow_return.is_some() || function.carrier_return.is_some() {
        return Err(CAbiError::UnsupportedReturn {
            export_name: export_name.to_owned(),
            reason: "borrow and carrier returns are excluded from C ABI",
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
        if let SsaTypeKind::InlineNullable { inner, niche: true } = kind
            && matches!(module.type_kind(*inner), Some(SsaTypeKind::StringOwner))
        {
            if is_exclusive_loan {
                return Err(CAbiError::UnsupportedParameter {
                    export_name: export_name.to_owned(),
                    index,
                    reason: "inout nullable String parameters are excluded from C ABI",
                });
            }
            if !is_shared_loan {
                return Err(CAbiError::UnsupportedParameter {
                    export_name: export_name.to_owned(),
                    index,
                    reason: "by-value consuming nullable String parameters are excluded from C ABI; pass borrowed",
                });
            }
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
            let present_slot = CPhysicalSlot {
                logical_index: index,
                physical_index: next_physical_index + 2,
                kind: CSlotKind::Scalar(CScalarType::Bool),
                extension: CArgExtension::for_scalar(target, CScalarType::Bool),
            };
            next_physical_index += 3;
            parameters.push(CParamPlan {
                logical_index: index,
                name: format!("arg{index}"),
                ty: None,
                passing: CParamPassing::NullableStringView,
                extension: CArgExtension::None,
                physical_slots: vec![ptr_slot, len_slot, present_slot],
                internal_shared_slot: true,
                ssa_type: Some(ty_id),
            });
            continue;
        }
        if matches!(kind, SsaTypeKind::StringOwner) && is_exclusive_loan {
            let ptr_slot = CPhysicalSlot {
                logical_index: index,
                physical_index: next_physical_index,
                kind: CSlotKind::MutableBytePtr,
                extension: CArgExtension::None,
            };
            let cap_slot = CPhysicalSlot {
                logical_index: index,
                physical_index: next_physical_index + 1,
                kind: CSlotKind::SizeT,
                extension: CArgExtension::None,
            };
            let len_slot = CPhysicalSlot {
                logical_index: index,
                physical_index: next_physical_index + 2,
                kind: CSlotKind::MutableSizeTPtr,
                extension: CArgExtension::None,
            };
            next_physical_index += 3;
            parameters.push(CParamPlan {
                logical_index: index,
                name: format!("arg{index}"),
                ty: None,
                passing: CParamPassing::InOutStringBuffer,
                extension: CArgExtension::None,
                physical_slots: vec![ptr_slot, cap_slot, len_slot],
                internal_shared_slot: true,
                ssa_type: Some(ty_id),
            });
            continue;
        }
        if let SsaTypeKind::InlineNullable { inner, niche: true } = kind
            && let Some(SsaTypeKind::SequentialContainer {
                kind: container_kind,
                element,
            }) = module.type_kind(*inner)
        {
            if is_exclusive_loan {
                return Err(CAbiError::UnsupportedParameter {
                    export_name: export_name.to_owned(),
                    index,
                    reason: "inout nullable sequence parameters are excluded from C ABI",
                });
            }
            if is_shared_loan
                && matches!(
                    container_kind,
                    SequentialContainerKind::Array | SequentialContainerKind::List
                )
            {
                let elem_kind = module.type_kind(*element);
                if let Some(scalar) = elem_kind
                    .and_then(CScalarType::from_ssa_kind)
                    .filter(|s| s.is_slice_view_element())
                {
                    let ptr_slot = CPhysicalSlot {
                        logical_index: index,
                        physical_index: next_physical_index,
                        kind: CSlotKind::ConstScalarPtr(scalar),
                        extension: CArgExtension::None,
                    };
                    let len_slot = CPhysicalSlot {
                        logical_index: index,
                        physical_index: next_physical_index + 1,
                        kind: CSlotKind::SizeT,
                        extension: CArgExtension::None,
                    };
                    let present_slot = CPhysicalSlot {
                        logical_index: index,
                        physical_index: next_physical_index + 2,
                        kind: CSlotKind::Scalar(CScalarType::Bool),
                        extension: CArgExtension::for_scalar(target, CScalarType::Bool),
                    };
                    next_physical_index += 3;
                    parameters.push(CParamPlan {
                        logical_index: index,
                        name: format!("arg{index}"),
                        ty: Some(scalar),
                        passing: CParamPassing::NullableScalarSliceView,
                        extension: CArgExtension::None,
                        physical_slots: vec![ptr_slot, len_slot, present_slot],
                        internal_shared_slot: true,
                        ssa_type: Some(ty_id),
                    });
                    continue;
                }
                if matches!(elem_kind, Some(SsaTypeKind::Aggregate { .. })) {
                    let struct_index = match pods.register(module, *element) {
                        Ok(idx) => idx,
                        Err(Ok(err)) => return Err(err),
                        Err(Err(reason)) => {
                            return Err(CAbiError::UnsupportedParameter {
                                export_name: export_name.to_owned(),
                                index,
                                reason,
                            });
                        }
                    };
                    let ptr_slot = CPhysicalSlot {
                        logical_index: index,
                        physical_index: next_physical_index,
                        kind: CSlotKind::ConstStructPtr(struct_index),
                        extension: CArgExtension::None,
                    };
                    let len_slot = CPhysicalSlot {
                        logical_index: index,
                        physical_index: next_physical_index + 1,
                        kind: CSlotKind::SizeT,
                        extension: CArgExtension::None,
                    };
                    let present_slot = CPhysicalSlot {
                        logical_index: index,
                        physical_index: next_physical_index + 2,
                        kind: CSlotKind::Scalar(CScalarType::Bool),
                        extension: CArgExtension::for_scalar(target, CScalarType::Bool),
                    };
                    next_physical_index += 3;
                    parameters.push(CParamPlan {
                        logical_index: index,
                        name: format!("arg{index}"),
                        ty: None,
                        passing: CParamPassing::NullablePodStructSliceView(struct_index),
                        extension: CArgExtension::None,
                        physical_slots: vec![ptr_slot, len_slot, present_slot],
                        internal_shared_slot: true,
                        ssa_type: Some(ty_id),
                    });
                    continue;
                }
            }
            return Err(CAbiError::UnsupportedParameter {
                export_name: export_name.to_owned(),
                index,
                reason: "only read-only List<T>? / Array<T>? of scalar types (excluding MutableList) or POD value classes are supported",
            });
        }
        if let SsaTypeKind::SequentialContainer {
            kind: container_kind,
            element,
        } = kind
        {
            if is_shared_loan
                && matches!(
                    container_kind,
                    SequentialContainerKind::Array | SequentialContainerKind::List
                )
            {
                let elem_kind = module.type_kind(*element);
                if let Some(scalar) = elem_kind
                    .and_then(CScalarType::from_ssa_kind)
                    .filter(|s| s.is_slice_view_element())
                {
                    let ptr_slot = CPhysicalSlot {
                        logical_index: index,
                        physical_index: next_physical_index,
                        kind: CSlotKind::ConstScalarPtr(scalar),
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
                        ty: Some(scalar),
                        passing: CParamPassing::ScalarSliceView,
                        extension: CArgExtension::None,
                        physical_slots: vec![ptr_slot, len_slot],
                        internal_shared_slot: true,
                        ssa_type: Some(ty_id),
                    });
                    continue;
                }
                if matches!(elem_kind, Some(SsaTypeKind::Aggregate { .. })) {
                    let struct_index = match pods.register(module, *element) {
                        Ok(idx) => idx,
                        Err(Ok(err)) => return Err(err),
                        Err(Err(reason)) => {
                            return Err(CAbiError::UnsupportedParameter {
                                export_name: export_name.to_owned(),
                                index,
                                reason,
                            });
                        }
                    };
                    let ptr_slot = CPhysicalSlot {
                        logical_index: index,
                        physical_index: next_physical_index,
                        kind: CSlotKind::ConstStructPtr(struct_index),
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
                        passing: CParamPassing::PodStructSliceView(struct_index),
                        extension: CArgExtension::None,
                        physical_slots: vec![ptr_slot, len_slot],
                        internal_shared_slot: true,
                        ssa_type: Some(ty_id),
                    });
                    continue;
                }
            }
            return Err(CAbiError::UnsupportedParameter {
                export_name: export_name.to_owned(),
                index,
                reason: "only read-only List<T> / Array<T> of scalar types (excluding MutableList) or POD value classes are supported",
            });
        }
        if let Some(scalar) = nullable_scalar_from_ssa_kind(module, kind) {
            if is_exclusive_loan {
                return Err(CAbiError::UnsupportedParameter {
                    export_name: export_name.to_owned(),
                    index,
                    reason: "inout nullable scalar parameters are excluded from C ABI",
                });
            }
            let physical_index = next_physical_index;
            next_physical_index += 1;
            parameters.push(CParamPlan {
                logical_index: index,
                name: format!("arg{index}"),
                ty: Some(scalar),
                passing: CParamPassing::NullableScalarPtr,
                extension: CArgExtension::None,
                physical_slots: vec![CPhysicalSlot {
                    logical_index: index,
                    physical_index,
                    kind: CSlotKind::ConstScalarPtr(scalar),
                    extension: CArgExtension::None,
                }],
                internal_shared_slot: is_shared_loan,
                ssa_type: Some(ty_id),
            });
            continue;
        }
        if let Some(inner_agg_ty) = nullable_aggregate_inner_from_ssa_kind(module, kind) {
            if is_exclusive_loan {
                return Err(CAbiError::UnsupportedParameter {
                    export_name: export_name.to_owned(),
                    index,
                    reason: "inout nullable POD struct parameters are excluded from C ABI",
                });
            }
            let struct_index = match pods.register(module, inner_agg_ty) {
                Ok(idx) => idx,
                Err(Ok(err)) => return Err(err),
                Err(Err(reason)) => {
                    return Err(CAbiError::UnsupportedParameter {
                        export_name: export_name.to_owned(),
                        index,
                        reason,
                    });
                }
            };
            let physical_index = next_physical_index;
            next_physical_index += 1;
            parameters.push(CParamPlan {
                logical_index: index,
                name: format!("arg{index}"),
                ty: None,
                passing: CParamPassing::NullablePodStructPtr(struct_index),
                extension: CArgExtension::None,
                physical_slots: vec![CPhysicalSlot {
                    logical_index: index,
                    physical_index,
                    kind: CSlotKind::ConstStructPtr(struct_index),
                    extension: CArgExtension::None,
                }],
                internal_shared_slot: is_shared_loan,
                ssa_type: Some(ty_id),
            });
            continue;
        }
        if let SsaTypeKind::CallableView { signature } = kind {
            if is_exclusive_loan {
                return Err(CAbiError::UnsupportedParameter {
                    export_name: export_name.to_owned(),
                    index,
                    reason: "inout callback parameters are excluded from C ABI; pass as read-only borrowed callback",
                });
            }
            let cb_sig = match classify_callback_signature(module, signature, true, pods, handles) {
                Ok(sig) => sig,
                Err(Ok(err)) => return Err(err),
                Err(Err(reason)) => {
                    return Err(CAbiError::UnsupportedParameter {
                        export_name: export_name.to_owned(),
                        index,
                        reason,
                    });
                }
            };
            let cb_index = callbacks.len();
            callbacks.push(cb_sig);
            let fn_slot = CPhysicalSlot {
                logical_index: index,
                physical_index: next_physical_index,
                kind: CSlotKind::CallbackFnPtr(cb_index),
                extension: CArgExtension::None,
            };
            let data_slot = CPhysicalSlot {
                logical_index: index,
                physical_index: next_physical_index + 1,
                kind: CSlotKind::UserDataPtr,
                extension: CArgExtension::None,
            };
            next_physical_index += 2;
            parameters.push(CParamPlan {
                logical_index: index,
                name: format!("arg{index}"),
                ty: None,
                passing: CParamPassing::CallbackFn(cb_index),
                extension: CArgExtension::None,
                physical_slots: vec![fn_slot, data_slot],
                internal_shared_slot: is_shared_loan,
                ssa_type: Some(ty_id),
            });
            continue;
        }
        if matches!(kind, SsaTypeKind::HeapOwner { boxed: false, .. }) {
            if !is_shared_loan && !is_exclusive_loan {
                return Err(CAbiError::UnsupportedParameter {
                    export_name: export_name.to_owned(),
                    index,
                    reason: "by-value consuming opaque handle parameters are excluded from C ABI; pass borrowed or inout",
                });
            }
            let handle_index = match handles.register(module, ty_id) {
                Ok(idx) => idx,
                Err(Ok(err)) => return Err(err),
                Err(Err(reason)) => {
                    return Err(CAbiError::UnsupportedParameter {
                        export_name: export_name.to_owned(),
                        index,
                        reason,
                    });
                }
            };
            let (passing, slot_kind) = if is_exclusive_loan {
                (
                    CParamPassing::OpaqueHandleInOutPtr(handle_index),
                    CSlotKind::MutableHandlePtr(handle_index),
                )
            } else {
                (
                    CParamPassing::OpaqueHandlePtr(handle_index),
                    CSlotKind::ConstHandlePtr(handle_index),
                )
            };
            let physical_index = next_physical_index;
            next_physical_index += 1;
            parameters.push(CParamPlan {
                logical_index: index,
                name: format!("arg{index}"),
                ty: None,
                passing,
                extension: CArgExtension::None,
                physical_slots: vec![CPhysicalSlot {
                    logical_index: index,
                    physical_index,
                    kind: slot_kind,
                    extension: CArgExtension::None,
                }],
                internal_shared_slot: true,
                ssa_type: Some(ty_id),
            });
            continue;
        }
        if let SsaTypeKind::NullableHandle { inner }
        | SsaTypeKind::InlineNullable { inner, niche: true } = kind
            && matches!(
                module.type_kind(*inner),
                Some(SsaTypeKind::HeapOwner { boxed: false, .. })
            )
        {
            if is_exclusive_loan {
                return Err(CAbiError::UnsupportedParameter {
                    export_name: export_name.to_owned(),
                    index,
                    reason: "inout nullable opaque handle parameters are excluded from C ABI",
                });
            }
            if !is_shared_loan {
                return Err(CAbiError::UnsupportedParameter {
                    export_name: export_name.to_owned(),
                    index,
                    reason: "by-value consuming nullable opaque handle parameters are excluded from C ABI; pass borrowed",
                });
            }
            let handle_index = match handles.register(module, *inner) {
                Ok(idx) => idx,
                Err(Ok(err)) => return Err(err),
                Err(Err(reason)) => {
                    return Err(CAbiError::UnsupportedParameter {
                        export_name: export_name.to_owned(),
                        index,
                        reason,
                    });
                }
            };
            let physical_index = next_physical_index;
            next_physical_index += 1;
            parameters.push(CParamPlan {
                logical_index: index,
                name: format!("arg{index}"),
                ty: None,
                passing: CParamPassing::NullableOpaqueHandlePtr(handle_index),
                extension: CArgExtension::None,
                physical_slots: vec![CPhysicalSlot {
                    logical_index: index,
                    physical_index,
                    kind: CSlotKind::ConstHandlePtr(handle_index),
                    extension: CArgExtension::None,
                }],
                internal_shared_slot: true,
                ssa_type: Some(ty_id),
            });
            continue;
        }
        if matches!(kind, SsaTypeKind::Aggregate { .. }) {
            let struct_index = match pods.register(module, ty_id) {
                Ok(idx) => idx,
                Err(Ok(err)) => return Err(err),
                Err(Err(reason)) => {
                    return Err(CAbiError::UnsupportedParameter {
                        export_name: export_name.to_owned(),
                        index,
                        reason,
                    });
                }
            };
            let (passing, slot_kind) = if is_exclusive_loan {
                (
                    CParamPassing::PodStructInOutPtr(struct_index),
                    CSlotKind::MutableStructPtr(struct_index),
                )
            } else {
                (
                    CParamPassing::PodStructConstPtr(struct_index),
                    CSlotKind::ConstStructPtr(struct_index),
                )
            };
            let physical_index = next_physical_index;
            next_physical_index += 1;
            parameters.push(CParamPlan {
                logical_index: index,
                name: format!("arg{index}"),
                ty: None,
                passing,
                extension: CArgExtension::None,
                physical_slots: vec![CPhysicalSlot {
                    logical_index: index,
                    physical_index,
                    kind: slot_kind,
                    extension: CArgExtension::None,
                }],
                internal_shared_slot: is_shared_loan,
                ssa_type: Some(ty_id),
            });
            continue;
        }
        let Some(scalar) = CScalarType::from_ssa_kind(kind) else {
            return Err(CAbiError::UnsupportedParameter {
                export_name: export_name.to_owned(),
                index,
                reason: "only fixed-width 8/16/32/64-bit integers, Boolean, Char, Float, Double, nullable scalars, POD value classes (numeric/Boolean/Char fields), nullable POD value classes, read-only numeric/Char/POD List/Array views, and read-only String parameters are supported",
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

    let (result, result_ssa_type) = match function.return_types.as_slice() {
        [] => (CResultPlan::Void, None),
        [ty_id] => {
            let Some(kind) = module.type_kind(*ty_id) else {
                return Err(CAbiError::UnsupportedReturn {
                    export_name: export_name.to_owned(),
                    reason: "unknown SSA return type id",
                });
            };
            match kind {
                SsaTypeKind::Unit => (CResultPlan::Void, Some(*ty_id)),
                SsaTypeKind::StringOwner => (CResultPlan::StringBuffer, Some(*ty_id)),
                SsaTypeKind::InlineNullable { inner, niche: true }
                    if matches!(module.type_kind(*inner), Some(SsaTypeKind::StringOwner)) =>
                {
                    (CResultPlan::NullableStringBuffer, Some(*ty_id))
                }
                SsaTypeKind::NullableHandle { inner }
                | SsaTypeKind::InlineNullable { inner, niche: true }
                    if matches!(
                        module.type_kind(*inner),
                        Some(SsaTypeKind::HeapOwner { boxed: false, .. })
                    ) =>
                {
                    let handle_index = match handles.register(module, *inner) {
                        Ok(idx) => idx,
                        Err(Ok(err)) => return Err(err),
                        Err(Err(reason)) => {
                            return Err(CAbiError::UnsupportedReturn {
                                export_name: export_name.to_owned(),
                                reason,
                            });
                        }
                    };
                    (
                        CResultPlan::NullableOpaqueHandleOut { handle_index },
                        Some(*ty_id),
                    )
                }
                SsaTypeKind::HeapOwner { boxed: false, .. } => {
                    let handle_index = match handles.register(module, *ty_id) {
                        Ok(idx) => idx,
                        Err(Ok(err)) => return Err(err),
                        Err(Err(reason)) => {
                            return Err(CAbiError::UnsupportedReturn {
                                export_name: export_name.to_owned(),
                                reason,
                            });
                        }
                    };
                    (CResultPlan::OpaqueHandleOut { handle_index }, Some(*ty_id))
                }
                SsaTypeKind::Aggregate { .. } => {
                    let struct_index = match pods.register(module, *ty_id) {
                        Ok(idx) => idx,
                        Err(Ok(err)) => return Err(err),
                        Err(Err(reason)) => {
                            return Err(CAbiError::UnsupportedReturn {
                                export_name: export_name.to_owned(),
                                reason,
                            });
                        }
                    };
                    (CResultPlan::PodStructOut { struct_index }, Some(*ty_id))
                }
                _ => {
                    if let Some(scalar) = nullable_scalar_from_ssa_kind(module, kind) {
                        (CResultPlan::NullableScalarOut { ty: scalar }, Some(*ty_id))
                    } else if let Some(inner_agg_ty) =
                        nullable_aggregate_inner_from_ssa_kind(module, kind)
                    {
                        let struct_index = match pods.register(module, inner_agg_ty) {
                            Ok(idx) => idx,
                            Err(Ok(err)) => return Err(err),
                            Err(Err(reason)) => {
                                return Err(CAbiError::UnsupportedReturn {
                                    export_name: export_name.to_owned(),
                                    reason,
                                });
                            }
                        };
                        (
                            CResultPlan::NullablePodStructOut { struct_index },
                            Some(*ty_id),
                        )
                    } else {
                        let Some(scalar) = CScalarType::from_ssa_kind(kind) else {
                            return Err(CAbiError::UnsupportedReturn {
                                export_name: export_name.to_owned(),
                                reason: "only Unit (void), fixed-width 8/16/32/64-bit integers, Boolean, Char, Float, Double, nullable scalars, POD value classes (numeric/Boolean/Char fields), nullable POD value classes, and String are supported",
                            });
                        };
                        (
                            CResultPlan::Direct {
                                ty: scalar,
                                extension: CArgExtension::for_scalar(target, scalar),
                            },
                            Some(*ty_id),
                        )
                    }
                }
            }
        }
        _ => {
            return Err(CAbiError::UnsupportedReturn {
                export_name: export_name.to_owned(),
                reason: "multiple return values are excluded from C ABI",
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
        result_ssa_type,
    })
}

/// Validates an explicit `(FunctionId, export_name)` whitelist against an SSA module
/// with optional frontend POD struct metadata.
pub(crate) fn plan_c_library_exports_by_id_with_meta(
    target: CTarget,
    module: &Module,
    bindings: &[(FunctionId, &str)],
    pod_meta: Option<&BTreeMap<SsaTypeId, CPodStructMeta>>,
    handle_meta: Option<&BTreeMap<SsaTypeId, COpaqueHandleMeta>>,
) -> Result<CLibraryExportPlan, CAbiError> {
    if bindings.is_empty() {
        return Err(CAbiError::EmptyExportWhitelist);
    }

    let mut seen_exports = BTreeSet::new();
    let mut exports = Vec::with_capacity(bindings.len());
    let mut pods = CPodStructRegistry::new(pod_meta);
    let mut handles = COpaqueHandleRegistry::new(handle_meta);
    let mut callbacks = Vec::new();

    for &(function_id, export_name) in bindings {
        if !seen_exports.insert(export_name) {
            return Err(CAbiError::DuplicateExportSymbol(export_name.to_owned()));
        }
        let function = module
            .function(function_id)
            .ok_or_else(|| CAbiError::UnknownExportFunction(export_name.to_owned()))?;
        let plan = classify_c_fn_abi_with_registries(
            target,
            module,
            function,
            export_name,
            &mut pods,
            &mut handles,
            &mut callbacks,
        )?;
        exports.push(plan);
    }

    let pod_structs = pods.finish();
    for pod in &pod_structs {
        if seen_exports.contains(pod.name.as_str()) {
            return Err(CAbiError::DuplicateExportSymbol(pod.name.clone()));
        }
    }
    let opaque_handles = handles.finish();
    let pod_names: BTreeSet<&str> = pod_structs.iter().map(|p| p.name.as_str()).collect();
    for handle in &opaque_handles {
        if seen_exports.contains(handle.c_typedef.as_str())
            || pod_names.contains(handle.c_typedef.as_str())
        {
            return Err(CAbiError::DuplicateExportSymbol(handle.c_typedef.clone()));
        }
        if seen_exports.contains(handle.free_symbol.as_str())
            || pod_names.contains(handle.free_symbol.as_str())
        {
            return Err(CAbiError::DuplicateExportSymbol(handle.free_symbol.clone()));
        }
    }

    Ok(CLibraryExportPlan {
        target,
        pod_structs,
        opaque_handles,
        callbacks,
        exports,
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
    let mut pods = CPodStructRegistry::new(None);
    let mut handles = COpaqueHandleRegistry::new(None);
    let mut callbacks = Vec::new();

    for spec in specs {
        if !seen_exports.insert(spec.export_name.as_str()) {
            return Err(CAbiError::DuplicateExportSymbol(spec.export_name.clone()));
        }
        let function = module
            .functions
            .iter()
            .find(|func| func.name == spec.function_name)
            .ok_or_else(|| CAbiError::UnknownExportFunction(spec.function_name.clone()))?;
        let plan = classify_c_fn_abi_with_registries(
            target,
            module,
            function,
            &spec.export_name,
            &mut pods,
            &mut handles,
            &mut callbacks,
        )?;
        exports.push(plan);
    }

    let pod_structs = pods.finish();
    for pod in &pod_structs {
        if seen_exports.contains(pod.name.as_str()) {
            return Err(CAbiError::DuplicateExportSymbol(pod.name.clone()));
        }
    }
    let opaque_handles = handles.finish();
    let pod_names: BTreeSet<&str> = pod_structs.iter().map(|p| p.name.as_str()).collect();
    for handle in &opaque_handles {
        if seen_exports.contains(handle.c_typedef.as_str())
            || pod_names.contains(handle.c_typedef.as_str())
        {
            return Err(CAbiError::DuplicateExportSymbol(handle.c_typedef.clone()));
        }
        if seen_exports.contains(handle.free_symbol.as_str())
            || pod_names.contains(handle.free_symbol.as_str())
        {
            return Err(CAbiError::DuplicateExportSymbol(handle.free_symbol.clone()));
        }
    }

    Ok(CLibraryExportPlan {
        target,
        pod_structs,
        opaque_handles,
        callbacks,
        exports,
    })
}
