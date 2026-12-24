//! Ordinary direct String print of a concrete field of a retained Map slot.
use super::{Checker, ExpressionId, ParameterMode, UnitCallTarget, UnitSymbolId, UnitTypeId};
use lang_frontend::{
    ownership_checking::{LoanKind, UnitDropPoint},
    type_checking::{BuiltinType, CallableResultSource},
};

impl Checker<'_, '_> {
    pub(super) fn projected_map_print(
        &self,
        call: ExpressionId,
        value: ExpressionId,
        parameter: UnitTypeId,
        parent_symbol: UnitSymbolId,
    ) -> bool {
        let inputs = self.inputs;
        let typed = inputs.typed;
        let call = self.id(call);
        let operand = self.id(value);
        let Some(index) = inputs.drop_index else {
            return false;
        };
        let Some(string) = typed.types().builtin(BuiltinType::String) else {
            return false;
        };
        let Some(unit) = typed.types().builtin(BuiltinType::Unit) else {
            return false;
        };
        let Some(consumer) = typed.call(call) else {
            return false;
        };
        let [binding] = consumer.arguments() else {
            return false;
        };
        if parameter != string
            || typed.expression_type(operand) != Some(string)
            || matches!(inputs.body, super::RefineBody::Lambda(_))
            || consumer.expression() != call
            || !matches!(consumer.target(), UnitCallTarget::External(_))
            || !consumer.prints_line()
            || consumer.aborts()
            || consumer.receiver().is_some()
            || consumer.return_type() != unit
            || consumer.result_source() != CallableResultSource::Owned
            || binding.argument_index() != 0
            || binding.parameter_index() != 0
            || binding.mode() != ParameterMode::Borrow
            || binding.parameter_type() != string
        {
            return false;
        }
        let loans = inputs.owned.loans();
        let Some(current) = index.exact_call_loan(call, operand, loans) else {
            return false;
        };
        if current.kind() != LoanKind::Shared || index.call_loan_count(call, loans) != 1 {
            return false;
        }
        let point = UnitDropPoint::CallReturn(call);
        let ends = inputs.owned.direct_call_loan_ends();
        let ([ordinal], 1) = (
            index.direct_call_end_rows(point, ends),
            index.direct_call_end_count(call, ends),
        ) else {
            return false;
        };
        let Some(end) = ends.get(*ordinal) else {
            return false;
        };
        if end.loan() != current
            || end.point() != point
            || end.preceding_drops() != 0
            || end.preceding_call_loan_ends() != 0
        {
            return false;
        }
        let bindings = inputs.owned.borrow_results().bindings();
        let first = bindings.partition_point(|fact| fact.binding() < parent_symbol);
        let last = bindings.partition_point(|fact| fact.binding() <= parent_symbol);
        let [parent] = &bindings[first..last] else {
            return false;
        };
        if parent.origin() != current.target() {
            return false;
        }
        crate::ssa::provider::borrow_result::projected_string_parent(
            inputs.parsed,
            inputs.names,
            typed,
            inputs.owned.formed_owned_locals(),
            parent,
            operand,
            |source, receiver, target| {
                index
                    .exact_call_loan(source, receiver, loans)
                    .is_some_and(|loan| loan.kind() == LoanKind::Shared && loan.target() == target)
            },
        )
    }
}
