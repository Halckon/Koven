//! Authenticate the call's actual operand mapped to the signed loan source.

use super::{
    CompilationUnitTypes, IndexedBorrowReturnTrace, UnitCallTarget, UnitExpressionId, UnitItemId,
};
use crate::{
    name_resolution::{CompilationUnitNames, Namespace, UnitReferenceTarget, UnitSymbolId},
    parser::{Expression, ParsedFile},
    type_checking::{BorrowReturnOrigin, BuiltinType, ExpressionCategory, ParameterMode},
};

pub(super) struct LocalBorrowOperand {
    pub(super) call: UnitExpressionId,
    pub(super) argument: UnitExpressionId,
    pub(super) owner: UnitSymbolId,
}

/// Check the typed operand independently of any diagnostic preparation. The
/// caller must first authenticate the analysis, producer, and observed call.
pub(super) fn matches(
    producer: &IndexedBorrowReturnTrace,
    caller: UnitItemId,
    names: &CompilationUnitNames,
    parsed: &ParsedFile,
    typed: &CompilationUnitTypes,
    operand: LocalBorrowOperand,
) -> bool {
    let LocalBorrowOperand {
        call: call_id,
        argument: argument_id,
        owner,
    } = operand;
    let unit = caller.source_unit();
    if call_id.source_unit() != unit
        || argument_id.source_unit() != unit
        || owner.source_unit() != unit
        || !names
            .index()
            .source_units()
            .get(unit.index())
            .is_some_and(|source| source.source_id() == parsed.source_id())
    {
        return false;
    }
    let Some(call) = typed.call(call_id) else {
        return false;
    };
    let contract = producer.declared_contract;
    if call.target() != UnitCallTarget::Declaration(producer.declaration)
        || call.borrow_return() != Some(contract)
        || call.receiver().is_some()
        || call.aborts()
        || !call.instance().type_arguments().is_empty()
        || typed.types().builtin(BuiltinType::String) != Some(call.return_type())
    {
        return false;
    }
    let BorrowReturnOrigin::Parameter(parameter) = contract.origin() else {
        return false;
    };
    let mut mapped = call
        .arguments()
        .iter()
        .filter(|arg| arg.parameter_index() == parameter);
    let Some(arg) = mapped.next() else {
        return false;
    };
    if mapped.next().is_some()
        || arg.mode() != ParameterMode::Borrow
        || arg.category() != ExpressionCategory::Place
        || arg.crosses_thread()
        || typed.expression_type(argument_id) != Some(arg.parameter_type())
        || typed.expression_falls_through(argument_id) != Some(true)
    {
        return false;
    }
    let Ok(node) = parsed.ast().expressions().get(call_id.expression()) else {
        return false;
    };
    let Expression::Call { arguments, .. } = node.payload() else {
        return false;
    };
    if !arguments
        .get(arg.argument_index())
        .is_some_and(|operand| argument_id.expression() == operand.value)
    {
        return false;
    }

    // This bounded caller borrows an existing named owner. Authenticate the
    // original operand resolution independently of the loan and drop rows.
    let mut operand = argument_id.expression();
    loop {
        let Ok(node) = parsed.ast().expressions().get(operand) else {
            return false;
        };
        match node.payload() {
            Expression::Group { expression } => operand = *expression,
            Expression::Name => {
                let mut references = names
                    .references_at(unit, node.span())
                    .iter()
                    .filter(|reference| reference.namespace() == Some(Namespace::Value));
                return references.next().is_some_and(|reference| {
                    reference.span() == node.span()
                        && reference.source_unit() == unit
                        && reference.target() == &UnitReferenceTarget::Symbol(owner)
                }) && references.next().is_none();
            }
            _ => return false,
        }
    }
}
