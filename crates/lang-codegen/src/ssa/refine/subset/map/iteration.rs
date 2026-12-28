//! Map iteration subset checks for `for ((k, v) in map)`.
use std::collections::BTreeMap;

use lang_frontend::{
    ast::ExpressionId,
    ownership_checking::{
        IterationSource, UnitIterationCleanupAction as Action, UnitIterationExitKind,
        UnitIterationExitPlan, UnitIterationSourceAccess, UnitLoanTarget,
    },
    type_checking::{IterationProvider, UnitStatementId},
};

use super::super::Checker;

impl Checker<'_, '_> {
    /// Match all element ends against the complete return of their own
    /// sequential provider. A shared propagation may follow an explicit return.
    fn map_iteration_exits(&self, exits: &[UnitIterationExitPlan]) -> bool {
        let mut providers = BTreeMap::new();
        for exit in exits {
            for action in exit.actions() {
                match action {
                    Action::Drop(_)
                    | Action::DropConditionalReceiver(_)
                    | Action::EndBinding { .. }
                    | Action::FinishProvider(_)
                    | Action::EndSource(_)
                    | Action::EndCallLoan(_)
                    | Action::EndReceiverLoan(_)
                    | Action::EndCaptureLoan { .. } => {}
                    Action::EndElement(other) => {
                        let UnitIterationExitKind::Return(id) = exit.kind() else {
                            return false;
                        };
                        let returns = providers.entry(*other).or_insert_with(BTreeMap::new);
                        if returns.insert(id, exit).is_some() {
                            return false;
                        }
                    }
                }
            }
        }
        for (other, mut returns) in providers {
            let Some(seq) = self.inputs.ordinary_iteration(other) else {
                return false;
            };
            let IterationProvider::Sequential(_) = seq.descriptor().provider() else {
                return false;
            };
            let mut shared_propagation = false;
            for exit in seq.exits() {
                if let UnitIterationExitKind::Return(id) = exit.kind()
                    && let Some(expected) = returns.remove(&id)
                {
                    if exit != expected {
                        return false;
                    }
                    shared_propagation |= self.inputs.typed.result_propagation(id).is_some();
                }
            }
            if !shared_propagation || !returns.is_empty() {
                return false;
            }
        }
        true
    }

    /// `for ((k, v) in map)` over a named or temporary `Map<K, V>` / `MutableMap<K, V>`.
    pub(in crate::ssa::refine::subset) fn map_for(
        &mut self,
        statement: lang_frontend::ast::StatementId,
        source: ExpressionId,
        body: lang_frontend::ast::StatementId,
    ) -> bool {
        let statement_id = UnitStatementId::new(self.inputs.source_unit, statement);
        let (Some(plan), Some(descriptor)) = (
            self.inputs.owned.map_iteration(statement_id),
            self.inputs.typed.map_iteration(statement_id),
        ) else {
            return false;
        };
        let source_id = self.id(source);
        if plan.descriptor() != descriptor
            || descriptor.statement() != statement_id
            || descriptor.source() != source_id
        {
            return false;
        }
        let container_ty = self.c(descriptor.source_type());
        let key_ty = self.c(descriptor.key_type());
        let value_ty = self.c(descriptor.value_type());
        if self.map_kv(container_ty) != Some((key_ty, value_ty))
            || self.expression_type(source) != Some(container_ty)
        {
            return false;
        }
        match (plan.source_access(), plan.source_kind()) {
            (
                UnitIterationSourceAccess::Owned
                | UnitIterationSourceAccess::Shared
                | UnitIterationSourceAccess::Exclusive,
                IterationSource::BorrowedSource(UnitLoanTarget::Place(place)),
            ) if self.is_projected_source(source) => {
                if !self.projected_source(source, container_ty, place) {
                    return false;
                }
            }
            (
                UnitIterationSourceAccess::Exclusive,
                IterationSource::BorrowedSource(UnitLoanTarget::Place(place)),
            ) if place.is_root() => {
                if self.named_container_binding(source, container_ty) != Some(place.root()) {
                    return false;
                }
            }
            (
                UnitIterationSourceAccess::Owned,
                IterationSource::BorrowedSource(UnitLoanTarget::Place(place)),
            ) if place.is_root() => {
                if self.named_map_owner(source, container_ty, true) != Some(place.root()) {
                    return false;
                }
            }
            (
                UnitIterationSourceAccess::Shared,
                IterationSource::BorrowedSource(UnitLoanTarget::Place(place)),
            ) => {
                let Some(symbol) = self.named_map_owner(source, container_ty, true) else {
                    return false;
                };
                let origin_matches = symbol == place.root()
                    || (self.for_borrowed.contains(&symbol)
                        && self
                            .inputs
                            .owned
                            .borrow_results()
                            .bindings()
                            .iter()
                            .any(|fact| {
                                fact.binding() == symbol
                                    && fact.origin() == &UnitLoanTarget::Place(place.clone())
                            }));
                if !origin_matches {
                    return false;
                }
            }
            (UnitIterationSourceAccess::Temporary, _) => {
                if !self.expression(source) {
                    return false;
                }
            }
            _ => return false,
        }
        if !self.map_iteration_exits(plan.exits()) {
            return false;
        }
        for (symbol, ty) in [
            (descriptor.key_binding(), key_ty),
            (descriptor.value_binding(), value_ty),
        ] {
            // Unit 键只占零尺寸槽位；值类型仍须是一般存储类型。
            let stored =
                self.storage_type(ty) || (symbol == descriptor.key_binding() && self.unit(ty));
            if self.symbol_type(symbol) != Some(ty) || !stored {
                return false;
            }
            self.note_nullable(ty);
            self.known.insert(symbol);
            self.for_borrowed.insert(symbol);
        }
        let ok = self.loop_body(body);
        if ok
            && plan.source_access() == UnitIterationSourceAccess::Temporary
            && let Some(UnitLoanTarget::Temporary(owner)) = plan.source()
        {
            // Grouping keeps the descriptor on the outer expression, but the
            // hidden owner and its drop belong to the actual source expression.
            self.record_temporary_provider_exits(statement_id, *owner, plan.exits());
        }
        self.migrated |= ok;
        ok
    }
}
