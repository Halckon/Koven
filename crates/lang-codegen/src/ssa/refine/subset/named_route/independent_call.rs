//! A continuing call between an ended Borrow and a later Move must not
//! access the caller's owner. This is an operand/cleanup condition, not a
//! purity claim or a second lowering path.
use super::Checker;
use lang_frontend::{
    ast::StatementId,
    ownership_checking::{LoanKind, UnitDropPoint, UnitDropTarget, UnitLoanTarget},
    parser::{Expression, Statement},
    type_checking::{
        BuiltinType, CallableResultSource, ExpressionCategory, ParameterMode, UnitCallTarget,
        UnitCallableTarget, UnitStatementId,
    },
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct LiteralOutputDrop {
    point: UnitDropPoint,
    target: UnitDropTarget,
    origin: lang_frontend::source::Span,
    conditional: bool,
}

impl From<&lang_frontend::ownership_checking::UnitDropFact> for LiteralOutputDrop {
    fn from(row: &lang_frontend::ownership_checking::UnitDropFact) -> Self {
        Self {
            point: row.point(),
            target: row.target(),
            origin: row.value_origin(),
            conditional: row.is_conditional_temporary(),
        }
    }
}

fn exact_literal_output_drop(
    actual: LiteralOutputDrop,
    point: UnitDropPoint,
    literal: lang_frontend::type_checking::UnitExpressionId,
    origin: lang_frontend::source::Span,
) -> bool {
    actual
        == LiteralOutputDrop {
            point,
            target: UnitDropTarget::Temporary(literal),
            origin,
            conditional: false,
        }
}

#[cfg(test)]
mod literal_output_tests;

impl Checker<'_, '_> {
    /// The R05 prefix/middle effect contains one independently owned literal.
    /// Intrinsic output does not carry a declaration-only direct loan end.
    /// The ordinary emitter ends the real temporary loan and consumes the
    /// single checked CallReturn Drop; no other callable cleanup is admitted.
    pub(in crate::ssa::refine::subset) fn closed_literal_output(
        &self,
        statement: StatementId,
    ) -> Option<()> {
        let ordinal = self.exact_literal_output_statement(statement)?;
        let inputs = self.inputs;
        let ast = inputs.parsed.ast();
        let index = inputs.drop_index?;
        let drops = inputs.owned.drops();
        let conditional = inputs.owned.conditional_receiver_drops();
        let scope = ast.items().get(inputs.function_item?).ok()?.span();
        if index
            .candidates(inputs.names, inputs.source_unit, scope, drops)?
            .as_slice()
            != [ordinal]
            || !index
                .conditional_candidates(inputs.names, inputs.source_unit, scope, conditional)?
                .is_empty()
        {
            return None;
        }
        Some(())
    }

    /// Same authentic literal call and cleanup point, without assuming it is
    /// the only drop in the caller. The enclosing family must authenticate
    /// the exact entire scoped drop inventory before admission.
    pub(in crate::ssa::refine::subset) fn exact_literal_output_statement(
        &self,
        statement: StatementId,
    ) -> Option<usize> {
        let inputs = self.inputs;
        let ast = inputs.parsed.ast();
        let Statement::Expression { expression } = ast.statements().get(statement).ok()?.payload()
        else {
            return None;
        };
        let Expression::Call { arguments, .. } = ast.expressions().get(*expression).ok()?.payload()
        else {
            return None;
        };
        let [argument] = arguments.as_slice() else {
            return None;
        };
        let literal = self.id(argument.value);
        let call = self.id(*expression);
        let literal_span = ast.expressions().get(argument.value).ok()?.span();
        let typed = inputs.typed.call(call)?;
        if !typed.prints_line() || !matches!(typed.target(), UnitCallTarget::External(_)) {
            return None;
        }
        self.independent_continuing_call(statement)?;
        let index = inputs.drop_index?;
        let contracts = inputs.owned.call_argument_contracts();
        let [contract] = index.argument_contract_rows(call, contracts) else {
            return None;
        };
        let contract = contracts.get(*contract)?;
        if contract.call() != call
            || contract.argument() != literal
            || contract.kind()
                != lang_frontend::ownership_checking::UnitCallArgumentOwnershipKind::SharedLoan
            || contract.category() != ExpressionCategory::Temporary
            || contract.parameter_index() != 0
            || contract.parameter_type() != inputs.typed.types().builtin(BuiltinType::String)?
            || contract.crosses_thread()
        {
            return None;
        }
        let drops = inputs.owned.drops();
        let ends = inputs.owned.direct_call_loan_ends();
        let bindings = inputs.owned.borrow_results().ends();
        let conditional = inputs.owned.conditional_receiver_drops();
        let expected = UnitDropPoint::CallReturn(call);
        let [ordinal] = index.emission_rows(expected, drops) else {
            return None;
        };
        let actual = drops.get(*ordinal)?;
        if !exact_literal_output_drop(actual.into(), expected, literal, literal_span)
            || index.direct_call_end_count(call, ends) != 0
        {
            return None;
        }
        let points = [literal, call]
            .into_iter()
            .flat_map(|id| {
                [
                    UnitDropPoint::AfterExpression(id),
                    UnitDropPoint::AfterBinaryOperands(id),
                    UnitDropPoint::CallReturn(id),
                    UnitDropPoint::ControlTransfer(id),
                    UnitDropPoint::LambdaEntry(id),
                    UnitDropPoint::BeforeReplacement(id),
                    UnitDropPoint::AfterReplacement(id),
                ]
            })
            .chain([UnitDropPoint::AfterStatement(UnitStatementId::new(
                inputs.source_unit,
                statement,
            ))]);
        points
            .into_iter()
            .all(|point| {
                (if point == expected {
                    index.emission_rows(point, drops) == [*ordinal]
                } else {
                    index.emission_rows(point, drops).is_empty()
                }) && index
                    .first_conditional_emission(point, conditional)
                    .is_none()
                    && index.direct_call_end_rows(point, ends).is_empty()
                    && index.binding_end_rows(point, bindings).is_empty()
            })
            .then_some(*ordinal)
    }

    pub(super) fn independent_continuing_call(&self, statement: StatementId) -> Option<()> {
        let inputs = self.inputs;
        let ast = inputs.parsed.ast();
        let Statement::Expression { expression } = ast.statements().get(statement).ok()?.payload()
        else {
            return None;
        };
        let Expression::Call {
            callee,
            arguments,
            type_arguments,
            ..
        } = ast.expressions().get(*expression).ok()?.payload()
        else {
            return None;
        };
        if !matches!(
            ast.expressions().get(*callee).ok()?.payload(),
            Expression::Name
        ) || !type_arguments.is_empty()
        {
            return None;
        }
        let id = self.id(*expression);
        let statement = UnitStatementId::new(inputs.source_unit, statement);
        let typed = inputs.typed.call(id)?;
        let index = inputs.drop_index?;
        if typed.receiver().is_some()
            || typed.aborts()
            || typed.result_source() != CallableResultSource::Owned
            || !typed.instance().type_arguments().is_empty()
            || !self.unit(self.c(typed.return_type()))
            || inputs.typed.expression_falls_through(id) != Some(true)
            || inputs.owned.call_may_dispatch(id) != Some(true)
            || !index
                .value_delivery_rows(id, inputs.owned.value_deliveries())
                .is_empty()
        {
            return None;
        }

        // The existing independently proved literal operand may own a
        // temporary, but only its own loan and cleanup belong to this call.
        if typed.prints_line() {
            let [argument] = arguments.as_slice() else {
                return None;
            };
            let literal = self.id(argument.value);
            let string = inputs.typed.types().builtin(BuiltinType::String)?;
            let [formal] = typed.arguments() else {
                return None;
            };
            let loans = inputs.owned.loans();
            let loan = index.exact_call_loan(id, literal, loans)?;
            if !matches!(typed.target(), UnitCallTarget::External(_))
                || formal.argument_index() != 0
                || formal.parameter_index() != 0
                || formal.mode() != ParameterMode::Borrow
                || formal.parameter_type() != string
                || formal.category() != ExpressionCategory::Temporary
                || formal.crosses_thread()
                || inputs.typed.expression_type(literal) != Some(string)
                || !inputs.owned.call_argument_completed(literal)
                || index.call_loan_count(id, loans) != 1
                || loan.kind() != LoanKind::Shared
                || loan.target() != &UnitLoanTarget::Temporary(literal)
            {
                return None;
            }
            // Literal intrinsic calls do not publish the declaration-only
            // direct end receipt; the normal builder retires its actual
            // short argument loan. If a source end exists it must be this
            // exact loan at the normal call-return boundary.
            let ends = inputs.owned.direct_call_loan_ends();
            match index.direct_call_end_rows_for_call(id, ends) {
                [] => {}
                [row]
                    if ends.get(*row).is_some_and(|end| {
                        end.loan() == loan
                            && end.point() == UnitDropPoint::CallReturn(id)
                            && end.preceding_drops() == 0
                            && end.preceding_call_loan_ends() == 0
                    }) => {}
                _ => return None,
            }
            return crate::ssa::refine::nullable_when::static_output(
                inputs,
                *expression,
                Some(statement),
            );
        }

        // A concrete static nullary call has no caller-held operand, not
        // necessarily no effects. Its body may print or perform other legal
        // operations; normal Refine lowers the actual DirectCall in order.
        let UnitCallTarget::Declaration(declaration) = typed.target() else {
            return None;
        };
        if !arguments.is_empty() || !typed.arguments().is_empty() {
            return None;
        }
        let site = inputs.source_plan.call_site(inputs.source_token, id)?;
        let dispatch = site.dispatch_key()?;
        if !site.delegation().is_empty()
            || dispatch.is_specialized()
            || dispatch.target() != UnitCallableTarget::Declaration(declaration)
            || !inputs.function_ids.contains_key(dispatch)
            || index.call_loan_count(id, inputs.owned.loans()) != 0
            || index.direct_call_end_count(id, inputs.owned.direct_call_loan_ends()) != 0
        {
            return None;
        }
        [
            UnitDropPoint::CallReturn(id),
            UnitDropPoint::AfterExpression(id),
            UnitDropPoint::AfterStatement(statement),
        ]
        .into_iter()
        .all(|point| {
            index.emission_rows(point, inputs.owned.drops()).is_empty()
                && index
                    .direct_call_end_rows(point, inputs.owned.direct_call_loan_ends())
                    .is_empty()
        })
        .then_some(())
    }
}
