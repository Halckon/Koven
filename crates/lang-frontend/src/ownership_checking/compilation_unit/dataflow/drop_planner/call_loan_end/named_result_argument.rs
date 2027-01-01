//! Exact authored singleton named Int actual for the bounded Result loan-end receipt.
use super::DropPlanner;
use crate::{
    name_resolution::{SymbolKind, UnitReferenceTarget},
    ownership_checking::UnitCallArgumentOwnershipKind,
    parser::{Expression, IntegerLiteralKind, Item, LiteralKind, NameMarker, ParameterModeMarker},
    type_checking::{
        BuiltinType, CallableResultSource, ExpressionCategory, ParameterMode, UnitCallTarget,
        UnitCallableTarget, UnitExpressionId, integer_literal_magnitude,
    },
};

impl DropPlanner<'_, '_> {
    pub(super) fn named_singleton_result_argument(&self, call: UnitExpressionId) -> Option<()> {
        let checker = self.checker;
        let typed = checker.typed;
        let ast = checker.parsed.ast();
        let int = typed.types().builtin(BuiltinType::Int)?;
        let descriptor = typed.call(call)?;
        let UnitCallTarget::Declaration(target) = descriptor.target() else {
            return None;
        };
        let declared = checker.names.index().declarations().get(target.index())?;
        let signature = typed.signatures().declaration(target)?.callable()?;
        let [formal] = signature.parameters() else {
            return None;
        };
        let [mapped] = descriptor.arguments() else {
            return None;
        };
        if call.source_unit() != checker.source_unit
            || declared.id() != target
            || declared.source_unit() != checker.source_unit
            || declared.name_span().source_id() != checker.parsed.source_id()
            || declared.kind() != SymbolKind::Function
            || signature.target() != UnitCallableTarget::Declaration(target)
            || signature.name_span() != declared.name_span()
            || signature.receiver().is_some()
            || signature.extension_receiver_symbol().is_some()
            || !signature.has_body()
            || !signature.type_parameters().is_empty()
            || signature.return_type() != descriptor.return_type()
            || signature.result_source() != CallableResultSource::Owned
        {
            return None;
        }
        let function = ast.items().get(declared.root()).ok()?;
        let Item::Function {
            name: NameMarker::Present(name),
            extension_receiver: None,
            type_parameters,
            parameters,
            ..
        } = function.payload()
        else {
            return None;
        };
        let [parameter] = parameters.as_slice() else {
            return None;
        };
        let NameMarker::Present(marker) = parameter.name else {
            return None;
        };
        let symbol = formal.symbol()?;
        let resolution = checker
            .names
            .source_units()
            .get(checker.source_unit.index())?
            .resolution();
        let actual = resolution.symbols().get(symbol.symbol().index())?;
        let node = ast.expressions().get(call.expression()).ok()?;
        let Expression::Call {
            callee,
            arguments,
            type_arguments,
            ..
        } = node.payload()
        else {
            return None;
        };
        let [argument] = arguments.as_slice() else {
            return None;
        };
        let prefix = argument.named_prefix?;
        let callee = ast.expressions().get(*callee).ok()?;
        let [reference] = checker
            .names
            .references_at(checker.source_unit, callee.span())
        else {
            return None;
        };
        let literal = ast.expressions().get(argument.value).ok()?;
        let value = checker.unit_expression(argument.value);
        let [contract] = checker.contracts_by_call.get(&call)?.as_slice() else {
            return None;
        };
        let spelling = checker.sources.slice(prefix.name_span).ok()?;
        let magnitude = integer_literal_magnitude(
            checker.sources.slice(literal.span()).ok()?,
            IntegerLiteralKind::Unsuffixed,
        )?;
        (name == &declared.name_span()
            && type_parameters.is_empty()
            && type_arguments.is_empty()
            && matches!(
                parameter.mode_marker,
                None | Some(ParameterModeMarker::Borrow(_))
            )
            && symbol.source_unit() == checker.source_unit
            && actual.id() == symbol.symbol()
            && actual.kind() == SymbolKind::ValueParameter
            && !actual.is_synthetic()
            && actual.span() == marker
            && actual.name() == spelling
            && checker.sources.slice(marker).ok()? == spelling
            && formal.name() == Some(spelling)
            && formal.span() == parameter.span
            && formal.mode() == ParameterMode::Borrow
            && formal.ty() == int
            && typed.symbol_type(symbol) == Some(int)
            && argument.mode_marker.is_none()
            && prefix.name_span.source_id() == node.span().source_id()
            && checker.sources.slice(prefix.equals_span).ok()? == "="
            && matches!(callee.payload(), Expression::Name)
            && reference.target() == &UnitReferenceTarget::Declaration(target)
            && matches!(
                literal.payload(),
                Expression::Literal(LiteralKind::Integer(IntegerLiteralKind::Unsuffixed))
            )
            && magnitude > 0
            && magnitude <= i32::MAX as u128
            && mapped.argument_index() == 0
            && mapped.parameter_index() == 0
            && mapped.mode() == ParameterMode::Borrow
            && mapped.parameter_type() == int
            && mapped.category() == ExpressionCategory::Temporary
            && !mapped.crosses_thread()
            && contract.call() == call
            && contract.argument() == value
            && contract.parameter_index() == 0
            && contract.parameter_type() == int
            && contract.kind() == UnitCallArgumentOwnershipKind::SharedLoan
            && contract.category() == ExpressionCategory::Temporary
            && !contract.crosses_thread()
            && contract.parameter_span() == Some(parameter.span)
            && contract.argument_span() == literal.span()
            && contract.loan_begin_span() == literal.span()
            && contract.call_span() == node.span()
            && checker.entered_calls.contains(&call)
            && checker.call_dispatch.get(&call) == Some(&true)
            && checker.completed_arguments.contains(&value)
            && typed.expression_type(value) == Some(int)
            && typed.expression_category(value) == Some(ExpressionCategory::Temporary))
        .then_some(())
    }
}
