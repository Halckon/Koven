//! A positive Result test has a real retained false predecessor.
//! Observe the true transfer, then settle the untouched owner on that edge.
use super::{Custody, DropPlanner, ExpressionId, PlannerDropPoint, ValueState, WhenArm, settled};
use crate::{
    parser::{Expression, Item, Statement, VariableKind},
    type_checking::{Copyability, UnitAggregateProjectionReceiver, UnitTypeKind, UnitTypeRefId},
};

impl DropPlanner<'_, '_> {
    pub(in super::super) fn begin_result_test(
        &mut self,
        id: ExpressionId,
        state: &ValueState,
    ) -> Option<ExpressionId> {
        let checker = self.checker;
        let tail = self.function_tail == Some(id);
        if (!tail && state.values.len() != 1)
            || checker.constant_control
            || !checker.diagnostics.is_empty()
        {
            return None;
        }
        let ast = checker.parsed.ast();
        let Expression::If {
            condition,
            then_branch,
            else_branch,
            ..
        } = ast.expressions().get(id).ok()?.payload()
        else {
            return None;
        };
        if tail {
            // The real false predecessor may run a single proven static
            // output before the latest owner is released at function exit.
            if let Some(otherwise) = else_branch {
                let (Statement::Block { elements } | Statement::ControlBody { elements }) =
                    ast.statements().get(*otherwise).ok()?.payload()
                else {
                    return None;
                };
                let [single] = elements.as_slice() else {
                    return None;
                };
                let Statement::Expression { expression } =
                    ast.statements().get(*single).ok()?.payload()
                else {
                    return None;
                };
                super::super::partial_resource::static_output(checker, *expression)?;
            }
        } else {
            // A continuing predecessor still needs the existing SSA carrier
            // and the explicit non-tail certificate, never an early drop.
            else_branch.as_ref()?;
        }
        let Expression::TypeTest {
            expression,
            negated: false,
            type_ref,
            ..
        } = ast.expressions().get(*condition).ok()?.payload()
        else {
            return None;
        };
        let incoming = self.when_resource(id, Some(*expression), state)?;
        if incoming.scope_depth != 1
            || state.values.last()? != incoming
            || state.values.iter().any(|v| v.indexed_generation.is_some())
        {
            return None;
        }
        let typed = checker.typed;
        let case_type = typed.type_ref_type(UnitTypeRefId::new(checker.source_unit, *type_ref))?;
        let UnitTypeKind::EnumCase { root, case } = typed.types().get(case_type)? else {
            return None;
        };
        let UnitTypeKind::Nominal {
            declaration,
            arguments,
        } = typed.types().get(*root)?
        else {
            return None;
        };
        let [success, _] = arguments.as_slice() else {
            return None;
        };
        if checker.names.builtin_result_declaration()? != *declaration
            || typed.symbol_type(incoming.symbol)? != *root
            || typed.expression_type(checker.unit_expression(*expression))? != *root
            || typed.is_resource_type(*success) != Some(true)
            || typed.copyability(*success) != Copyability::MoveOnly
        {
            return None;
        }
        // Authenticate the *declared* success field even for Result<R, R>.
        let nominal = typed.signatures().declaration(*declaration)?.nominal()?;
        let [first, _] = nominal.type_parameters() else {
            return None;
        };
        let variant = nominal
            .enum_cases()
            .iter()
            .find(|c| c.type_symbol() == *case)?;
        let [field] = variant.payloads() else {
            return None;
        };
        if !matches!(typed.types().get(field.ty()), Some(UnitTypeKind::TypeParameter(p)) if p == first)
        {
            return None;
        }

        // The transfer must dominate any nested control, not just happen to
        // appear on one path whose owner is absent after intersection.
        let (Statement::Block { elements } | Statement::ControlBody { elements }) =
            ast.statements().get(*then_branch).ok()?.payload()
        else {
            return None;
        };
        let Statement::LocalVariable { declaration } =
            ast.statements().get(*elements.first()?).ok()?.payload()
        else {
            return None;
        };
        let Item::Variable {
            kind: VariableKind::Val,
            initializer,
            ..
        } = ast.items().get(*declaration).ok()?.payload()
        else {
            return None;
        };
        let take = checker.unit_expression(*initializer);
        let place = checker.place(*initializer).ok()??;
        let projection = typed.aggregate_projection(take)?;
        let UnitAggregateProjectionReceiver::Expression(receiver) = projection.receiver() else {
            return None;
        };
        if place.root() != incoming.symbol
            || !checker.consumes_narrowed_case_subject(&place, *initializer)
            || typed.expression_type(receiver)? != case_type
            || typed.expression_type(take)? != *success
            || projection.field() != field.symbol()
        {
            return None;
        }
        self.partial_resource.when_arm = Some(WhenArm {
            tail_prior_len: if tail { state.values.len() - 1 } else { 0 },
            ..WhenArm::begin(0, incoming, state)
        });
        Some(*initializer)
    }

    pub(in super::super) fn finish_result_test(
        &mut self,
        initializer: ExpressionId,
        before: &ValueState,
        taken: &ValueState,
    ) -> bool {
        let Some(arm) = self.partial_resource.when_arm.take() else {
            return false;
        };
        let Some((incoming, earlier)) = before.values.split_last() else {
            return false;
        };
        taken.values == earlier
            && taken.values.iter().all(|v| v.indexed_generation.is_none())
            && arm
                .finish(incoming, taken)
                .is_some_and(|edge| edge.custody == Custody::Consumed(initializer))
    }
    /// The retained owner is still the most recent original lexical binding.
    /// Its true edge already transferred the same generation, and both edges
    /// are exiting the function. This is an ordinary drop on the real false
    /// edge, before the common prefix is released by the lexical scope.
    pub(in super::super) fn drop_retained_result(
        &mut self,
        id: ExpressionId,
        before: &ValueState,
        skipped: &mut ValueState,
    ) {
        if settled(skipped)
            && skipped.values == before.values
            && skipped
                .values
                .iter()
                .all(|v| v.indexed_generation.is_none())
            && let Some(owner) = skipped.values.last()
        {
            self.drop_named(
                PlannerDropPoint::BranchExit {
                    control: id,
                    branch: 1,
                },
                owner.symbol,
                skipped,
            );
        }
    }
}
