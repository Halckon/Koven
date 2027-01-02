//! Slice-view parameter classification helpers (scalar and POD, nullable and non-nullable).

use crate::ssa::model::{Module, SequentialContainerKind, SsaTypeId, SsaTypeKind};

use super::{
    CAbiError, CArgExtension, CParamPassing, CParamPlan, CPhysicalSlot, CScalarType, CSlotKind,
    CTarget, pod::CPodStructRegistry,
};

pub(super) struct SliceParamCtx<'a> {
    pub target: CTarget,
    pub export_name: &'a str,
    pub logical_index: usize,
    pub next_physical_index: usize,
    pub ty_id: SsaTypeId,
    pub container_kind: SequentialContainerKind,
    pub element: SsaTypeId,
    pub is_shared_loan: bool,
    pub is_exclusive_loan: bool,
    pub nullable: bool,
}

pub(super) fn classify_slice_view_param(
    module: &Module,
    pods: &mut CPodStructRegistry<'_>,
    ctx: SliceParamCtx<'_>,
) -> Result<(CParamPlan, usize), CAbiError> {
    if ctx.nullable && ctx.is_exclusive_loan {
        return Err(CAbiError::UnsupportedParameter {
            export_name: ctx.export_name.to_owned(),
            index: ctx.logical_index,
            reason: "inout nullable sequence parameters are excluded from C ABI",
        });
    }
    if ctx.is_shared_loan
        && matches!(
            ctx.container_kind,
            SequentialContainerKind::Array | SequentialContainerKind::List
        )
    {
        let elem_kind = module.type_kind(ctx.element);
        if let Some(scalar) = elem_kind
            .and_then(CScalarType::from_ssa_kind)
            .filter(|s| s.is_slice_view_element())
        {
            let (param, consumed) = build_slice_param(
                ctx.target,
                ctx.logical_index,
                ctx.next_physical_index,
                ctx.ty_id,
                Some(scalar),
                CSlotKind::ConstScalarPtr(scalar),
                if ctx.nullable {
                    CParamPassing::NullableScalarSliceView
                } else {
                    CParamPassing::ScalarSliceView
                },
                ctx.nullable,
            );
            return Ok((param, consumed));
        }
        if matches!(elem_kind, Some(SsaTypeKind::Aggregate { .. })) {
            let struct_index = match pods.register(module, ctx.element) {
                Ok(idx) => idx,
                Err(Ok(err)) => return Err(err),
                Err(Err(reason)) => {
                    return Err(CAbiError::UnsupportedParameter {
                        export_name: ctx.export_name.to_owned(),
                        index: ctx.logical_index,
                        reason,
                    });
                }
            };
            let (param, consumed) = build_slice_param(
                ctx.target,
                ctx.logical_index,
                ctx.next_physical_index,
                ctx.ty_id,
                None,
                CSlotKind::ConstStructPtr(struct_index),
                if ctx.nullable {
                    CParamPassing::NullablePodStructSliceView(struct_index)
                } else {
                    CParamPassing::PodStructSliceView(struct_index)
                },
                ctx.nullable,
            );
            return Ok((param, consumed));
        }
    }
    let reason = if ctx.nullable {
        "only read-only List<T>? / Array<T>? of scalar types (excluding MutableList) or POD value classes are supported"
    } else {
        "only read-only List<T> / Array<T> of scalar types (excluding MutableList) or POD value classes are supported"
    };
    Err(CAbiError::UnsupportedParameter {
        export_name: ctx.export_name.to_owned(),
        index: ctx.logical_index,
        reason,
    })
}

#[allow(clippy::too_many_arguments)]
fn build_slice_param(
    target: CTarget,
    logical_index: usize,
    next_physical_index: usize,
    ty_id: SsaTypeId,
    ty: Option<CScalarType>,
    ptr_kind: CSlotKind,
    passing: CParamPassing,
    nullable: bool,
) -> (CParamPlan, usize) {
    let mut physical_slots = vec![
        CPhysicalSlot {
            logical_index,
            physical_index: next_physical_index,
            kind: ptr_kind,
            extension: CArgExtension::None,
        },
        CPhysicalSlot {
            logical_index,
            physical_index: next_physical_index + 1,
            kind: CSlotKind::SizeT,
            extension: CArgExtension::None,
        },
    ];
    let mut consumed = 2;
    if nullable {
        physical_slots.push(CPhysicalSlot {
            logical_index,
            physical_index: next_physical_index + 2,
            kind: CSlotKind::Scalar(CScalarType::Bool),
            extension: CArgExtension::for_scalar(target, CScalarType::Bool),
        });
        consumed = 3;
    }
    (
        CParamPlan {
            logical_index,
            name: format!("arg{logical_index}"),
            ty,
            passing,
            extension: CArgExtension::None,
            physical_slots,
            internal_shared_slot: true,
            ssa_type: Some(ty_id),
        },
        consumed,
    )
}
