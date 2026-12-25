//! A continuing call between an ended Borrow and a later Move must not
//! access the caller's owner. This is an operand/cleanup condition, not a
//! purity claim or a second lowering path.
use super::Checker;
use lang_frontend::{
    ast::StatementId,
    ownership_checking::{LoanKind, UnitDropPoint, UnitLoanTarget},
    parser::{Expression, Statement},
    type_checking::{
        BuiltinType, CallableResultSource, ExpressionCategory, ParameterMode, UnitCallTarget,
        UnitCallableTarget, UnitStatementId,
    },
};

impl Checker<'_, '_> {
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
