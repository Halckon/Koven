//! Return-type classification and nullable type helpers for C ABI export planning.

use crate::ssa::model::{Module, SsaTypeId, SsaTypeKind};

use super::{
    CAbiError, CArgExtension, CResultPlan, CScalarType, CTarget, handle::COpaqueHandleRegistry,
    pod::CPodStructRegistry,
};

/// Returns the inner scalar type when `kind` is a non-niche `InlineNullable` wrapping a C scalar.
pub(super) fn nullable_scalar_from_ssa_kind(
    module: &Module,
    kind: &SsaTypeKind,
) -> Option<CScalarType> {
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
pub(super) fn nullable_aggregate_inner_from_ssa_kind(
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

/// Classifies an exported function's SSA return types into a `CResultPlan`.
pub(super) fn classify_c_return(
    target: CTarget,
    module: &Module,
    return_types: &[SsaTypeId],
    export_name: &str,
    pods: &mut CPodStructRegistry<'_>,
    handles: &mut COpaqueHandleRegistry<'_>,
) -> Result<(CResultPlan, Option<SsaTypeId>), CAbiError> {
    match return_types {
        [] => Ok((CResultPlan::Void, None)),
        [ty_id] => {
            let Some(kind) = module.type_kind(*ty_id) else {
                return Err(CAbiError::UnsupportedReturn {
                    export_name: export_name.to_owned(),
                    reason: "unknown SSA return type id",
                });
            };
            match kind {
                SsaTypeKind::Unit => Ok((CResultPlan::Void, Some(*ty_id))),
                SsaTypeKind::StringOwner => Ok((CResultPlan::StringBuffer, Some(*ty_id))),
                SsaTypeKind::InlineNullable { inner, niche: true }
                    if matches!(module.type_kind(*inner), Some(SsaTypeKind::StringOwner)) =>
                {
                    Ok((CResultPlan::NullableStringBuffer, Some(*ty_id)))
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
                    Ok((
                        CResultPlan::NullableOpaqueHandleOut { handle_index },
                        Some(*ty_id),
                    ))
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
                    Ok((CResultPlan::OpaqueHandleOut { handle_index }, Some(*ty_id)))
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
                    Ok((CResultPlan::PodStructOut { struct_index }, Some(*ty_id)))
                }
                _ => {
                    if let Some(scalar) = nullable_scalar_from_ssa_kind(module, kind) {
                        Ok((CResultPlan::NullableScalarOut { ty: scalar }, Some(*ty_id)))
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
                        Ok((
                            CResultPlan::NullablePodStructOut { struct_index },
                            Some(*ty_id),
                        ))
                    } else {
                        let Some(scalar) = CScalarType::from_ssa_kind(kind) else {
                            return Err(CAbiError::UnsupportedReturn {
                                export_name: export_name.to_owned(),
                                reason: "only Unit (void), fixed-width 8/16/32/64-bit integers, Boolean, Char, Float, Double, nullable scalars, POD value classes (numeric/Boolean/Char fields), nullable POD value classes, and String are supported",
                            });
                        };
                        Ok((
                            CResultPlan::Direct {
                                ty: scalar,
                                extension: CArgExtension::for_scalar(target, scalar),
                            },
                            Some(*ty_id),
                        ))
                    }
                }
            }
        }
        _ => Err(CAbiError::UnsupportedReturn {
            export_name: export_name.to_owned(),
            reason: "multiple return values are excluded from C ABI",
        }),
    }
}
