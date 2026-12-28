//! Bounded assembly for a mixed resource loop authenticated by the front end.
use super::*;
use crate::ssa::{
    model::{BlockId, EntityId},
    refine::{
        self, RefineInputs, RefineTypes, build::partial_resource::mixed_loop_input::MixedLoopInput,
    },
};
use lang_frontend::{
    ownership_checking::{CompilationUnitOwnership, MixedLoopCleanupProof, MixedLoopFacts},
    type_checking::{UnitFinalTypeReceipt, ValidatedCompilationUnitTypes},
};

#[derive(Clone, Copy)]
pub(in crate::ssa::unit_lower) struct Selection<'a> {
    pub(in crate::ssa::unit_lower) caller: UnitItemId,
    proof: &'a MixedLoopCleanupProof,
    final_types: &'a UnitFinalTypeReceipt,
    site: (DeclarationId, UnitSymbolId, UnitExpressionId),
    owned: &'a CompilationUnitOwnership,
    scoped: Option<&'a MixedLoopFacts<'a>>,
}

impl<'a> Selection<'a> {
    pub(super) fn checked(
        names: &ValidatedCompilationUnitNames,
        typed: &ValidatedCompilationUnitTypes,
        owned: &'a CompilationUnitOwnership,
        scoped: Option<&'a MixedLoopFacts<'a>>,
        final_types: &'a UnitFinalTypeReceipt,
        proof: &'a MixedLoopCleanupProof,
    ) -> Option<Self> {
        let plan = proof.validated_plan_with_invariant_outer(typed, final_types, owned)?;
        if plan.retained_callback.is_some() != scoped.is_some()
            || scoped.is_some_and(|pair| !pair.matches(owned, proof))
        {
            return None;
        }
        let mut declarations = names
            .names()
            .index()
            .declarations()
            .iter()
            .filter(|row| UnitItemId::new(row.source_unit(), row.root()) == plan.caller);
        let declaration = declarations.next()?.id();
        if declarations.next().is_some() {
            return None;
        }
        Some(Self {
            caller: plan.caller,
            proof,
            final_types,
            site: (declaration, plan.generation.0, plan.guard.3),
            owned,
            scoped,
        })
    }

    pub(super) fn facts(self) -> &'a dyn UnitLoweringFacts {
        match self.scoped {
            Some(scoped) => scoped,
            None => self.owned,
        }
    }

    pub(in crate::ssa::unit_lower) fn private_list_hop(
        self,
        owned: &dyn UnitLoweringFacts,
        typed: &CompilationUnitTypes,
        owner: UnitItemId,
        declaration: DeclarationId,
        forward: UnitExpressionId,
        statement: UnitStatementId,
    ) -> Option<MixedLoopFacts<'a>> {
        self.validate_site(owned, typed).ok()?;
        self.scoped?
            .for_private_list_hop(typed, owner, declaration, forward, statement)
    }

    pub(super) fn restores_source_of(self, call: UnitExpressionId) -> bool {
        self.scoped.is_some() && self.caller.source_unit() == call.source_unit()
    }

    pub(super) fn validate_site(
        &self,
        owned: &dyn UnitLoweringFacts,
        typed: &CompilationUnitTypes,
    ) -> Result<(), LoweringError> {
        let (_, root, jump) = self.site;
        // The proof authenticates a body, not the requested Unit entry.
        // Reachability is checked against the frozen instances separately.
        // A trait object's vtable can be emitted in multiple codegen units.
        // Compare the data address, then authenticate the exact analysis nonce.
        if !std::ptr::addr_eq(owned, self.facts())
            || self
                .scoped
                .is_some_and(|pair| !pair.matches(self.owned, self.proof))
            || !self.proof.matches_ownership(self.owned)
            || self
                .proof
                .for_site_with_invariant_outer(typed, self.final_types, self.caller, root, jump)
                .is_none()
        {
            return Err(LoweringError {
                kind: LoweringErrorKind::InvalidModel,
                span: None,
            });
        }
        Ok(())
    }

    pub(super) fn validate_instances(&self, plans: &[FunctionPlan]) -> Result<(), LoweringError> {
        let (caller, _, _) = self.site;
        let mut selected = plans.iter().filter(|plan| {
            UnitItemId::new(plan.instance.source_unit(), plan.function_item) == self.caller
        });
        if !selected.next().is_some_and(|row| {
            row.instance.key().target() == UnitCallableTarget::Declaration(caller)
                && !row.instance.key().is_specialized()
        }) || selected.next().is_some()
        {
            return Err(LoweringError {
                kind: LoweringErrorKind::InvalidModel,
                span: None,
            });
        }
        Ok(())
    }
}

#[allow(clippy::too_many_arguments)]
pub(in crate::ssa::unit_lower) fn emit<'a>(
    selection: Selection<'a>,
    mut inputs: RefineInputs<'a>,
    types: &mut type_lower::UnitTypeLowering,
    module: &mut crate::ssa::model::Module,
    id: FunctionId,
    entry: BlockId,
    entities: &[EntityId],
    scoped_owner_type: Option<SsaTypeId>,
) -> Result<(), LoweringError> {
    let (caller, root, jump) = selection.site;
    let checked = MixedLoopInput::checked(
        &inputs,
        selection.proof,
        selection.final_types,
        caller,
        root,
        jump,
    )?;
    inputs.loop_resource = Some(checked.carrier());
    if !matches!(refine::route(&inputs), CallableRoute::Refine) {
        return Err(lowering_error(
            LoweringErrorKind::UnsupportedNode,
            inputs.span,
        ));
    }
    refine::prepare_types(&inputs, types, module)?;
    inputs.loop_resource = None;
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
        .get_mut(id.index())
        .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, inputs.span))?;
    refine::lower_mixed_loop_cleanup(
        inputs,
        function,
        entry,
        entities,
        &refine_types,
        selection.proof,
        selection.final_types,
        selection.site,
    )?;
    // This prepared path returns before the ordinary planned-body route
    // observer. Record only the actual successful Refine emission; the
    // existing observer binds this exact FunctionId to its planned source
    // and verifies that identity on the final native object's Program.
    #[cfg(feature = "project-route-observation-test-support")]
    super::super::generated_source_identity::project::refined(function, None);
    Ok(())
}
