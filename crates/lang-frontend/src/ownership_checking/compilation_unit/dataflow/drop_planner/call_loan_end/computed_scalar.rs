//! Normal receipt qualification for the actual temporary of a closed checked
//! Int addition. Normal execution owns the pending token; no end is synthesized.
use super::{DropPlanner, UnitLoanFact};
use crate::{
    ast::ExpressionId,
    name_resolution::SymbolKind,
    ownership_checking::{LoanKind, UnitCallArgumentOwnershipKind, UnitLoanTarget},
    parser::{BinaryOperator, Expression, IntegerLiteralKind, LiteralKind},
    type_checking::{
        BuiltinType, CallableResultSource, Copyability, ExpressionCategory, ParameterMode,
        UnitCallTarget, UnitCallableTarget,
    },
};

impl DropPlanner<'_, '_> {
    pub(super) fn observes_computed_scalar_return(
        &self,
        loan: &UnitLoanFact,
        operand: ExpressionId,
    ) -> bool {
        let qualify = || {
            let checker = self.checker;
            let typed = checker.typed;
            let call = loan.call();
            let argument = loan.argument();
            if call.source_unit() != checker.source_unit
                || argument.source_unit() != checker.source_unit
                || loan.kind() != LoanKind::Shared
                || loan.target() != &UnitLoanTarget::Temporary(argument)
                || checker.call_dispatch.get(&call) != Some(&true)
                || !checker.entered_calls.contains(&call)
                || !checker.completed_arguments.contains(&argument)
            {
                return None;
            }
            let int = typed.types().builtin(BuiltinType::Int)?;
            let consumer = typed.call(call)?;
            let UnitCallTarget::Declaration(declaration) = consumer.target() else {
                return None;
            };
            let declared = checker
                .names
                .index()
                .declarations()
                .get(declaration.index())?;
            let signature = typed.signatures().declaration(declaration)?.callable()?;
            let [formal] = signature.parameters() else {
                return None;
            };
            let [mapping] = consumer.arguments() else {
                return None;
            };
            let [contract] = checker.contracts_by_call.get(&call)?.as_slice() else {
                return None;
            };
            let nodes = checker.parsed.ast().expressions();
            let call_node = nodes.get(call.expression()).ok()?;
            let Expression::Call {
                callee,
                arguments,
                type_arguments,
                ..
            } = call_node.payload()
            else {
                return None;
            };
            let [authored] = arguments.as_slice() else {
                return None;
            };
            let argument_node = nodes.get(authored.value).ok()?;
            let argument_span = argument_node.span();
            if declared.id() != declaration
                || declared.kind() != SymbolKind::Function
                || signature.target() != UnitCallableTarget::Declaration(declaration)
                || signature.receiver().is_some()
                || !signature.type_parameters().is_empty()
                || signature.result_source() != CallableResultSource::Owned
                || signature.return_type() != consumer.return_type()
                || formal.mode() != ParameterMode::Borrow
                || formal.ty() != int
                || !formal
                    .symbol()
                    .is_some_and(|symbol| symbol.source_unit() == declared.source_unit())
                || contract.parameter_span() != Some(formal.span())
                || consumer.expression() != call
                || consumer.receiver().is_some()
                || consumer.aborts()
                || consumer.result_source() != CallableResultSource::Owned
                || !consumer.instance().type_arguments().is_empty()
                || !type_arguments.is_empty()
                || !matches!(nodes.get(*callee).ok()?.payload(), Expression::Name)
                || authored.mode_marker.is_some()
                || authored.named_prefix.is_some()
                || checker.unit_expression(authored.value) != argument
                || mapping.argument_index() != 0
                || mapping.parameter_index() != 0
                || mapping.mode() != ParameterMode::Borrow
                || mapping.parameter_type() != int
                || mapping.category() != ExpressionCategory::Temporary
                || mapping.crosses_thread()
                || contract.call() != call
                || contract.argument() != argument
                || contract.parameter_index() != 0
                || contract.parameter_type() != int
                || contract.kind() != UnitCallArgumentOwnershipKind::SharedLoan
                || contract.category() != ExpressionCategory::Temporary
                || contract.crosses_thread()
                || contract.parameter_span().is_none()
                || contract.parameter_span() != loan.parameter_span()
                || contract.argument_span() != argument_span
                || contract.loan_begin_span() != loan.begin_span()
                || loan.begin_span() != argument_span
                || contract.call_span() != call_node.span()
                || loan.end_span() != call_node.span()
                || typed.copyability(int) != Copyability::Copyable
            {
                return None;
            }

            // Follow the authored Group chain while keeping the loan's outer
            // argument identity. Do not replace it with the inner binary node.
            let closed_int = |expression| {
                let id = checker.unit_expression(expression);
                typed.expression_type(id) == Some(int)
                    && typed.expression_category(id) == Some(ExpressionCategory::Temporary)
                    && typed.expression_falls_through(id) == Some(true)
            };
            let mut current = authored.value;
            loop {
                if !closed_int(current) {
                    return None;
                }
                let node = nodes.get(current).ok()?;
                match node.payload() {
                    Expression::Group { expression } => current = *expression,
                    Expression::Binary {
                        left,
                        operator: BinaryOperator::Add,
                        right,
                        ..
                    } if current == operand => {
                        // The bounded slice only proves two canonical Int
                        // literals. A variable, call or further expression needs
                        // a separate source proof, and no unwind is admitted.
                        return [*left, *right]
                            .into_iter()
                            .all(|leaf| {
                                closed_int(leaf)
                                    && nodes.get(leaf).is_ok_and(|node| {
                                        matches!(
                                            node.payload(),
                                            Expression::Literal(LiteralKind::Integer(
                                                IntegerLiteralKind::Unsuffixed
                                            ))
                                        )
                                    })
                            })
                            .then_some(());
                    }
                    _ => return None,
                }
            }
        };
        qualify().is_some()
    }
}
