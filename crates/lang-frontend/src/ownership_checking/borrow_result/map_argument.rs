//! Shared typed syntax boundary; checker and shadow still prove their own live places.
use crate::{
    parser::{Expression, StringPart, SyntaxAst},
    type_checking::{
        BorrowReturnOrigin, BuiltinType, CallableResultSource, CompilationUnitTypes, ParameterMode,
        UnitCallTarget, UnitExpressionId, UnitMapRequireValueDescriptor, UnitTypeId, UnitTypeKind,
    },
};

pub(in crate::ownership_checking) fn shape(
    ast: &SyntaxAst,
    typed: &CompilationUnitTypes,
    call: UnitExpressionId,
    argument: UnitExpressionId,
    parameter: UnitTypeId,
    map: UnitMapRequireValueDescriptor,
) -> bool {
    let payload = |id| ast.expressions().get(id).ok().map(|node| node.payload());
    let Some(Expression::Call {
        callee,
        type_arguments,
        arguments,
        ..
    }) = payload(call.expression())
    else {
        return false;
    };
    let [syntax] = arguments.as_slice() else {
        return false;
    };
    let Some(outer) = typed.call(call) else {
        return false;
    };
    let [formal] = outer.arguments() else {
        return false;
    };
    let supported_target = match outer.target() {
        UnitCallTarget::Declaration(_) | UnitCallTarget::Symbol(_) => true,
        UnitCallTarget::External(_) => outer.prints_line(),
        _ => false,
    };
    let key = match payload(map.key().expression()) {
        Some(Expression::Name) => true,
        Some(Expression::String { parts }) => {
            parts.iter().all(|part| matches!(part, StringPart::Text(_)))
        }
        _ => false,
    };
    supported_target
        && outer.receiver().is_none()
        && !outer.aborts()
        && outer.result_source() == CallableResultSource::Owned
        && outer.instance().type_arguments().is_empty()
        && typed.types().get(outer.return_type()) == Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
        && matches!(payload(*callee), Some(Expression::Name))
        && type_arguments.is_empty()
        && syntax.value == argument.expression()
        && syntax.named_prefix.is_none()
        && syntax.mode_marker.is_none()
        && formal.argument_index() == 0
        && formal.parameter_index() == 0
        && formal.mode() == ParameterMode::Borrow
        && !formal.crosses_thread()
        && formal.parameter_type() == parameter
        && typed.types().get(parameter) == Some(&UnitTypeKind::Builtin(BuiltinType::String))
        && typed.expression_type(argument) == Some(parameter)
        && map.expression() == argument
        && map.value_type() == parameter
        && map.key_type() == parameter
        && map.key().source_unit() == call.source_unit()
        && map.receiver().source_unit() == call.source_unit()
        && argument.source_unit() == call.source_unit()
        && matches!(payload(map.receiver().expression()), Some(Expression::Name))
        && typed.expression_type(map.key()) == Some(parameter)
        && key
        && map.borrow_return().origin() == BorrowReturnOrigin::Receiver
}
