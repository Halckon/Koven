//! Consumer of the original two concrete predecessor recipes.
use super::*;
use crate::ssa::unit_lower::closure::alternative_owned::OuterPair;
use lang_frontend::{
    ownership_checking::{
        UnitIterationCleanupAction as Action, UnitIterationExitKind as Exit,
        UnitIterationSourceAccess, UnitLoanTarget,
    },
    parser::Item,
    type_checking::{
        IterationProvider, SequentialContainerKind, UnitCallTarget, UnitSequentialIterationBinding,
    },
};

impl Builder<'_, '_> {
    pub(super) fn lower_alternative_owned_caller(
        &mut self,
        pair: &OuterPair,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let plan = &pair.caller;
        let missing = || error(LoweringErrorKind::MissingFact, span);
        let split = self.unit(plan.split);
        let call = self.unit(plan.call);
        let point = self.inputs.typed.call(call).ok_or_else(missing)?;
        if point.target() != UnitCallTarget::FunctionValue
            || point.aborts()
            || !point.arguments().is_empty()
            || !self.loops.is_empty()
            || !self.pending_call_loans.is_empty()
        {
            return Err(missing());
        }

        for initial in plan.initial {
            if self.statement(initial)? != Lowered::Unit {
                return Err(missing());
            }
        }
        let base = *self.bindings.get(&plan.base).ok_or_else(missing)?;
        let thin = [
            *self.bindings.get(&plan.slots[0]).ok_or_else(missing)?,
            *self.bindings.get(&plan.slots[1]).ok_or_else(missing)?,
        ];
        {
            let provider = UnitStatementId::new(self.inputs.source_unit, plan.provider);
            let receipt = self
                .inputs
                .owned
                .alternative_owned_terminal(UnitStatementId::new(
                    self.inputs.source_unit,
                    plan.root,
                ))
                .ok_or_else(missing)?;
            if !self
                .collect_drops(UnitDropPoint::CallReturn(call))
                .is_empty()
            {
                return Err(missing());
            }
            for (side, lane) in receipt.iter().enumerate() {
                let mut members = plan.thin;
                members[side] = plan.arms[side];
                if !lane.authorizes(
                    (side, split, call, provider, plan.enclosing),
                    members,
                    plan.slots,
                    plan.outer,
                ) {
                    return Err(missing());
                }
            }
        }
        let [matched, missed] = [self.body.block(), self.body.block()];
        let joined = self.body.block();
        self.condition_for_control(plan.condition, matched, missed, self.node(plan.split)?.1)?;
        let for_id = UnitStatementId::new(self.inputs.source_unit, plan.provider);
        let ast = self.inputs.parsed.ast();
        let provider = self.inputs.ordinary_iteration(for_id).ok_or_else(missing)?;
        let Ok(provider_ast) = ast.statements().get(plan.provider) else {
            return Err(missing());
        };
        let Statement::For { source, body, .. } = provider_ast.payload() else {
            return Err(missing());
        };
        let (source, body) = (*source, *body);
        let out = provider.exits();
        if provider.descriptor().provider()
            != IterationProvider::Sequential(SequentialContainerKind::List)
            || provider.descriptor().source() != self.unit(source)
            || *provider.descriptor().binding() != UnitSequentialIterationBinding::Discard
            || provider.source_access() != UnitIterationSourceAccess::Shared
            || !matches!(provider.source(), Some(UnitLoanTarget::Place(place)) if place.is_root())
            || out.len() != 2
            || !out.iter().any(|e| {
                e.kind() == Exit::Fallthrough && e.actions() == [Action::EndElement(for_id)]
            })
            || !out.iter().any(|e| {
                e.kind() == Exit::Exhaustion
                    && e.actions() == [Action::FinishProvider(for_id), Action::EndSource(for_id)]
            })
        {
            return Err(missing());
        }
        let terminal_statement = ast.statements().get(plan.last).map_err(|_| missing())?;
        let Statement::LocalVariable { declaration } = terminal_statement.payload() else {
            return Err(missing());
        };
        let terminal_item = ast.items().get(*declaration).map_err(|_| missing())?;
        let Item::Variable {
            initializer: actual_call,
            ..
        } = terminal_item.payload()
        else {
            return Err(missing());
        };
        let actual_call = *actual_call;
        if actual_call != plan.call {
            return Err(missing());
        }
        for (side, block) in [matched, missed].into_iter().enumerate() {
            for (symbol, slot) in plan.slots.into_iter().zip(thin) {
                self.bindings.insert(symbol, slot);
            }
            self.bindings.remove(&plan.outer);
            let mark = self.enter(block);
            self.sync_dead();
            if self.dead.contains(&plan.base) || self.bindings.get(&plan.base) != Some(&base) {
                return Err(missing());
            }
            let selected = plan.slots[side];
            let branch_entry = UnitDropPoint::BranchEntry {
                control: split,
                branch: side,
            };
            let drops_at_entry = self.collect_drops(branch_entry);
            let (Expression::Assignment { value, .. }, _) = self.node(plan.assignments[side])?
            else {
                return Err(missing());
            };
            let rhs = UnitDropPoint::AfterExpression(self.unit(value));
            let drops_at_rhs = self.collect_drops(rhs);
            if drops_at_entry.len() + drops_at_rhs.len() != 1
                || !drops_at_entry
                    .iter()
                    .chain(&drops_at_rhs)
                    .all(|(_, target, _)| *target == UnitDropTarget::Named(selected))
            {
                return Err(missing());
            }
            self.drops(branch_entry)?;
            let arm = plan.arms[side];
            let wrapper = self.form_callable(arm.expression(), self.node(arm.expression())?.1)?;
            self.drops(rhs)?;
            if !self.dead.contains(&selected)
                || !self.dead.contains(&plan.base)
                || self.dead.contains(&plan.slots[1 - side])
            {
                return Err(missing());
            }
            let branch_exit = UnitDropPoint::BranchExit {
                control: split,
                branch: side,
            };
            if !self.collect_drops(branch_exit).is_empty() {
                return Err(missing());
            }

            let env_plan = &pair.plans[side];
            let mut actual = thin;
            actual[side] = wrapper;
            let fields = pair.fields(side).ok_or_else(missing)?;
            if fields.map(|(symbol, _)| symbol) != plan.slots
                || fields.map(|(_, ty)| EntityType::Value(ty))
                    != actual.map(|slot| self.body.slots[slot.0])
            {
                return Err(missing());
            }
            let outer_owner = self.value(
                ROp::ClosureConstruct {
                    closure: env_plan.callable,
                    thunk: env_plan.thunk,
                    captures: actual.to_vec(),
                },
                EntityType::Value(env_plan.callable),
                self.node(plan.enclosing.expression())?.1,
            )?;
            self.bindings.insert(plan.outer, outer_owner);
            self.dead.remove(&plan.outer);
            self.dead.extend(plan.slots);
            self.temporaries.remove(&arm);

            if self.sequential_for(
                plan.provider,
                source,
                body,
                self.statement_span(plan.provider)?,
                None,
            )? != Lowered::Unit
            {
                return Err(missing());
            }
            self.push(
                ROp::CallableInvoke {
                    callable: outer_owner,
                    arguments: Vec::new(),
                },
                Vec::new(),
                self.node(actual_call)?.1,
            )?;
            // The checked lane recipe authorizes this exact concrete environment.
            // Its drop glue executes the two owned slots in reverse order.
            if !self.dead.insert(plan.outer) || self.bindings.get(&plan.outer) != Some(&outer_owner)
            {
                return Err(missing());
            }
            self.push(
                ROp::Drop { owner: outer_owner },
                Vec::new(),
                self.node(actual_call)?.1,
            )?;
            self.leave(mark, span)?;
            self.goto(joined, span)?;
        }
        let mark = self.enter(joined);
        self.leave_unclaimed(mark, span)?;
        Ok(Lowered::Unit)
    }
}
