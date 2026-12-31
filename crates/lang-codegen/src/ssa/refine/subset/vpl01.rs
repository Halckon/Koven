//! Explicit test-only admission of the authentic selected call; all other
//! statements and final drop checks use the normal subset traversal.
use super::*;
use crate::ssa::refine::inline_projection_authority::source_gate;

pub(in crate::ssa::refine) fn accepts_vpl(
    inputs: &RefineInputs<'_>,
    call: UnitExpressionId,
) -> bool {
    source_gate::select(inputs).is_some_and(|proof| proof.site().call == call)
        && accepts_with_loop_route(inputs, LoopRoute::Existing, Some(call)).0
}

impl Checker<'_, '_> {
    pub(super) fn vpl_statement(&mut self, expression: ExpressionId) -> bool {
        let Some(proof) = source_gate::select(self.inputs) else {
            return false;
        };
        let site = proof.site();
        if self.test_vpl_call.take() != Some(site.call)
            || self.id(expression) != site.call
            || !self.known.contains(&site.root)
            || !matches!(
                self.parameter_mode(site.root),
                None | Some(ParameterMode::Inout)
            )
        {
            return false;
        }
        let Some(root) = self.symbol_type(site.root) else {
            return false;
        };
        let Some(field) = self.expression_type_of(site.operand) else {
            return false;
        };
        if !self.storage_type(root) || !self.storage_type(field) {
            return false;
        }
        if let Some(index) = site.index
            && (!self.is_int_index(index.expression()) || !self.expression(index.expression()))
        {
            return false;
        }
        let Some(int) = self.inputs.typed.types().builtin(BuiltinType::Int) else {
            return false;
        };
        let Ok(node) = self.inputs.parsed.ast().expressions().get(expression) else {
            return false;
        };
        let Expression::Call { arguments, .. } = node.payload() else {
            return false;
        };
        for arg in arguments {
            if self.id(arg.value) == site.operand && !proof.receiver() {
                continue;
            }
            if !self.adaptable_element(arg.value, int) || !self.delivered(arg.value) {
                return false;
            }
        }
        self.migrated = true;
        true
    }
}
