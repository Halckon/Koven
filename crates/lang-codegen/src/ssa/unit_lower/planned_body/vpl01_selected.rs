//! Explicit source-selected test route; no default route changes or verifier
//! substitution. A failed exact request returns its error without fallback.
use super::*;
use crate::ssa::{
    model::{BlockId, EntityId, FunctionId, Module, SsaTypeId},
    refine::{RefineInputs, RefineTypes},
};

pub(super) fn emit(
    inputs: &RefineInputs<'_>,
    module: &mut Module,
    types: &mut type_lower::UnitTypeLowering,
    function: FunctionId,
    entry: BlockId,
    entities: &[EntityId],
    scoped_owner_type: Option<SsaTypeId>,
) -> Result<(), LoweringError> {
    let reject = || lowering_error(LoweringErrorKind::UnsupportedNode, inputs.span);
    let item = UnitItemId::new(inputs.source_unit, inputs.function_item.ok_or_else(reject)?);
    let proof = inputs
        .owned
        .vpl01_in_function(inputs.typed, item)
        .ok_or_else(reject)?;
    crate::ssa::refine::prepare_types(inputs, types, module)?;
    let refine_types = RefineTypes {
        type_ids: types.type_ids(),
        heap_payloads: types.heap_payloads(),
        field_indices: types.field_indices(),
        enum_payloads: types.enum_payloads(),
        map_results: &module.map_results,
        nullable_maps: &module.nullable_maps,
        ssa_types: &module.types,
        scoped_owner_type,
    };
    let function = module
        .functions
        .get_mut(function.index())
        .ok_or_else(reject)?;
    crate::ssa::refine::lower_vpl_selected(
        inputs,
        function,
        entry,
        entities,
        &refine_types,
        proof.site().call,
    )
}
