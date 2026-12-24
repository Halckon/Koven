//! 只输出字面文本的调用：不读取调用方的任何绑定。
use super::*;
use lang_frontend::{
    ownership_checking::{LoanKind as SourceLoanKind, UnitDropTarget},
    parser::StringPart,
};

/// The fundamental independently certified effect is this typed intrinsic. Its
/// sole operand contains no references or interpolation, and before the
/// fresh guard any lowering facts may concern only its own literal.
pub(in crate::ssa::refine) fn static_output(
    inputs: &RefineInputs<'_>,
    effect: ExpressionId,
    before_guard: Option<UnitStatementId>,
) -> Option<()> {
    let ast = inputs.parsed.ast();
    let id = |expr| UnitExpressionId::new(inputs.source_unit, expr);
    let Expression::Call {
        arguments,
        type_arguments,
        ..
    } = ast.expressions().get(effect).ok()?.payload()
    else {
        return None;
    };
    let [argument] = arguments.as_slice() else {
        return None;
    };
    let Expression::String { parts } = ast.expressions().get(argument.value).ok()?.payload() else {
        return None;
    };
    let call = inputs.typed.call(id(effect))?;
    if argument.mode_marker.is_some()
        || argument.named_prefix.is_some()
        || !type_arguments.is_empty()
        || !parts.iter().all(|part| matches!(part, StringPart::Text(_)))
        || !call.prints_line()
    {
        return None;
    }
    if let Some(statement) = before_guard {
        let literal = id(argument.value);
        let effect = id(effect);
        if call.receiver().is_some()
            || call.aborts()
            || call.result_source() != CallableResultSource::Owned
            || inputs.typed.types().get(call.return_type())
                != Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
            || inputs.typed.expression_falls_through(effect) != Some(true)
            || inputs.typed.expression_falls_through(literal) != Some(true)
        {
            return None;
        }
        let index = inputs.drop_index?;
        let drops = inputs.owned.drops();
        let ends = inputs.owned.direct_call_loan_ends();
        for point in [
            UnitDropPoint::AfterExpression(literal),
            UnitDropPoint::CallReturn(effect),
            UnitDropPoint::AfterExpression(effect),
            UnitDropPoint::AfterStatement(statement),
        ] {
            for &row in index.emission_rows(point, drops) {
                if drops.get(row)?.target() != UnitDropTarget::Temporary(literal) {
                    return None;
                }
            }
            for &row in index.direct_call_end_rows(point, ends) {
                let loan = ends.get(row)?.loan();
                if loan.kind() != SourceLoanKind::Shared
                    || loan.call() != effect
                    || loan.argument() != literal
                    || loan.target() != &UnitLoanTarget::Temporary(literal)
                {
                    return None;
                }
            }
        }
    }
    Some(())
}
