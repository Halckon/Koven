//! Re-bind both leaf proofs to the active ordinary Unit instance.
use crate::ssa::provider::borrow_result::terminal_map_split::{Plan, shape};
use lang_frontend::{
    ownership_checking::UnitDropPoint,
    type_checking::{UnitCallableTarget, UnitExpressionId},
};

impl super::RefineInputs<'_> {
    pub(super) fn terminal_map_split(
        &self,
        exit: UnitExpressionId,
        control: UnitExpressionId,
    ) -> Option<Plan> {
        if self.owned.borrow_results().terminal_map_splits().is_empty() {
            return None;
        }
        let key = self.source_plan.source(self.source_token)?;
        let UnitCallableTarget::Declaration(id) = key.target() else {
            return None;
        };
        let decl = self.names.names().index().declarations().get(id.index())?;
        let callable = self.typed.signatures().declaration(id)?.callable()?;
        let point = UnitDropPoint::ControlTransfer(exit);
        if exit.source_unit() != self.source_unit
            || decl.source_unit() != self.source_unit
            || Some(decl.root()) != self.function_item
            || key.is_specialized()
            || callable.target() != key.target()
            || self.return_type != callable.return_type()
        {
            return None;
        }
        let plan = shape(
            self.parsed,
            self.typed,
            self.owned,
            callable,
            decl.root(),
            self.source_unit,
        )?;
        if plan.exit != exit
            || plan.control != control
            || self.parameters.get(self.borrow_return?) != Some(&plan.root)
        {
            return None;
        }
        let drops = self.owned.drops();
        let ends = self.owned.borrow_results().ends();
        let shared_cleanup = match self.drop_index {
            Some(index) => {
                !index.emission_rows(point, drops).is_empty()
                    || !index.binding_end_rows(point, ends).is_empty()
            }
            None => {
                drops.iter().any(|d| d.point() == point) || ends.iter().any(|e| e.point() == point)
            }
        };
        if shared_cleanup {
            return None;
        }
        // shape authenticated both receiver and transient key evidence through
        // the same Unit index as preflight, including duplicate rejection.
        Some(plan)
    }
}
