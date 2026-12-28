//! Scope the alternate transfer to the existing three same-round roots.
use super::{CheckedPrivateListIteration, MixedLoopCleanupProof, MixedLoopTransfer};
use crate::{
    name_resolution::{SourceUnitInput, ValidatedCompilationUnitNames},
    type_checking::{CompilationUnitTypes, UnitCallTarget},
};

impl MixedLoopCleanupProof {
    pub(super) fn retained_callback_transfer_allowed(
        &self,
        inputs: &[SourceUnitInput<'_>],
        names: &ValidatedCompilationUnitNames,
        typed: &CompilationUnitTypes,
        private_iterations: &[CheckedPrivateListIteration],
    ) -> bool {
        let compound = self.plan.has_invariant_peer_compound();
        if self.plan.transfer == MixedLoopTransfer::Continue && !compound {
            return true;
        }
        if (!compound
            && (self.plan.same_round_peers.is_none()
                || self.plan.ordered_peer.is_some()
                || !self.plan.invariant_outer.is_empty()
                || !self.plan.outer_pending.is_empty()))
            || self.alias.is_some()
            || self.independent_alias.is_some()
            || self.private_list_iteration.is_some()
        {
            return false;
        }
        // The host always loads trusted List.fold even when the user program
        // never calls it. Its independent receipt must not authorize or veto
        // this ordinary alternate-transfer caller. Authenticate the actual
        // source caller and reject a trusted forwarding or private helper
        // use inside that scope, including its inline lambda.
        let qualify = || {
            let caller = self.plan.caller;
            let source = names
                .names()
                .index()
                .source_units()
                .get(caller.source_unit().index())?;
            let mut matching = inputs
                .iter()
                .filter(|input| input.source_id() == source.source_id());
            let input = matching.next()?;
            if matching.next().is_some() || source.id() != caller.source_unit() {
                return None;
            }
            let ast = input.parsed().ast();
            let node = ast.items().get(caller.item()).ok()?;
            if !matches!(node.payload(), crate::parser::Item::Function { .. }) {
                return None;
            }
            let scope = node.span();
            let private_targets = private_iterations
                .iter()
                .map(CheckedPrivateListIteration::helper_declaration)
                .collect::<std::collections::BTreeSet<_>>();
            // One pass for the sole sealed caller, never a whole-Unit scan per call.
            for call in typed
                .calls()
                .iter()
                .filter(|call| call.expression().source_unit() == caller.source_unit())
            {
                let span = ast
                    .expressions()
                    .get(call.expression().expression())
                    .ok()?
                    .span();
                if span.source_id() != scope.source_id() {
                    return None;
                }
                if span.start() < scope.start() || span.end() > scope.end() {
                    continue;
                }
                if let UnitCallTarget::Declaration(target) = call.target() {
                    let signature = typed.signatures().declaration(target)?.callable()?;
                    if private_targets.contains(&target) || signature.trusted_extension().is_some()
                    {
                        return None;
                    }
                }
            }
            Some(())
        };
        qualify().is_some()
    }
}
