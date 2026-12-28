//! One independently retired local String owner within an ordinary scalar body.
use super::{Checker, RefineBody};
use lang_frontend::{
    parser::{Expression, Item, Statement, StringPart, VariableKind},
    type_checking::ParameterMode,
};

impl Checker<'_, '_> {
    pub(super) fn closed_string_local_output(&self) -> Option<()> {
        use lang_frontend::{parser::NameMarker, type_checking::ExpressionCategory};

        let inputs = self.inputs;
        if !inputs.parameters.is_empty()
            || inputs.receiver.is_some()
            || inputs.static_self.is_some()
            || inputs.borrow_return.is_some()
            || inputs.carrier_return.is_some()
            || !inputs.substitutions.is_empty()
            || !self.unit(inputs.return_type)
        {
            return None;
        }
        let RefineBody::Block(body) = inputs.body else {
            return None;
        };
        let ast = inputs.parsed.ast();
        let Statement::Block { elements } = ast.statements().get(body).ok()?.payload() else {
            return None;
        };
        let string_index = elements
            .iter()
            .position(|&stmt| !self.linear_scalar_statement(stmt))?;
        let [local, observer, suffix @ ..] = elements.get(string_index..)? else {
            return None;
        };
        if !suffix
            .iter()
            .all(|&stmt| self.linear_scalar_statement(stmt))
        {
            return None;
        }
        let Statement::LocalVariable { declaration } = ast.statements().get(*local).ok()?.payload()
        else {
            return None;
        };
        let Item::Variable {
            kind: VariableKind::Val,
            name: NameMarker::Present(name),
            initializer,
            ..
        } = ast.items().get(*declaration).ok()?.payload()
        else {
            return None;
        };
        let control = self.id(*initializer);
        let ty = self.expression_type(*initializer)?;
        if !self.string(ty)
            || inputs.typed.expression_falls_through(control) != Some(true)
            || inputs.typed.expression_category(control) != Some(ExpressionCategory::Temporary)
            || (self.static_string_selection(*initializer, ty).is_none()
                && self.string_local_call_result(*initializer, ty).is_none())
        {
            return None;
        }
        self.closed_string_print_receipt(*observer, *name, ty)
            .map(|_| ())
    }

    /// Authenticate the existing one-shot Shared print and its exact owner
    /// retirement. The caller must independently prove formation and scope.
    pub(in crate::ssa::refine::subset) fn closed_string_print_receipt(
        &self,
        observer: lang_frontend::ast::StatementId,
        name: lang_frontend::source::Span,
        ty: lang_frontend::type_checking::UnitTypeId,
    ) -> Option<(
        lang_frontend::name_resolution::UnitSymbolId,
        lang_frontend::type_checking::UnitExpressionId,
    )> {
        use lang_frontend::ownership_checking::{UnitDropPoint, UnitDropTarget};
        let (symbol, argument, call) = self.authenticated_string_print_loan(observer, name, ty)?;
        let inputs = self.inputs;
        let index = inputs.drop_index?;
        let point = UnitDropPoint::CallReturn(call);
        let drops = inputs.owned.drops();
        let [drop] = index.emission_rows(point, drops) else {
            return None;
        };
        let drop = drops.get(*drop)?;
        (drop.point() == point
            && drop.target() == UnitDropTarget::Named(symbol)
            && drop.value_origin() == name
            && !drop.is_conditional_temporary())
        .then_some((symbol, argument))
    }

    /// Authenticate the Shared print and its exact loan end. This alone
    /// does not prove owner retirement or permission to keep the owner live.
    pub(in crate::ssa::refine::subset) fn authenticated_string_print_loan(
        &self,
        observer: lang_frontend::ast::StatementId,
        name: lang_frontend::source::Span,
        ty: lang_frontend::type_checking::UnitTypeId,
    ) -> Option<(
        lang_frontend::name_resolution::UnitSymbolId,
        lang_frontend::type_checking::UnitExpressionId,
        lang_frontend::type_checking::UnitExpressionId,
    )> {
        use lang_frontend::{
            name_resolution::SymbolKind,
            ownership_checking::{LoanKind, UnitDropPoint, UnitLoanTarget},
            type_checking::{CallableResultSource, ExpressionCategory, UnitCallTarget},
        };
        let inputs = self.inputs;
        let ast = inputs.parsed.ast();
        let Statement::Expression { expression } = ast.statements().get(observer).ok()?.payload()
        else {
            return None;
        };
        let Expression::Call {
            arguments,
            type_arguments,
            ..
        } = ast.expressions().get(*expression).ok()?.payload()
        else {
            return None;
        };
        let [arg] = arguments.as_slice() else {
            return None;
        };
        if arg.mode_marker.is_some()
            || arg.named_prefix.is_some()
            || !type_arguments.is_empty()
            || !matches!(
                ast.expressions().get(arg.value).ok()?.payload(),
                Expression::Name
            )
        {
            return None;
        }
        let symbol = self.reference(arg.value)?;
        let source = inputs
            .names
            .names()
            .source_units()
            .get(symbol.source_unit().index())?;
        let declared = source.resolution().symbols().get(symbol.symbol().index())?;
        let call = self.id(*expression);
        let argument = self.id(arg.value);
        let descriptor = inputs.typed.call(call)?;
        let [mapping] = descriptor.arguments() else {
            return None;
        };
        if symbol.source_unit() != inputs.source_unit
            || declared.kind() != SymbolKind::Variable
            || declared.span() != name
            || self.symbol_type(symbol) != Some(ty)
            || inputs
                .owned
                .formed_owned_locals()
                .binary_search(&symbol)
                .is_err()
            || !matches!(descriptor.target(), UnitCallTarget::External(_))
            || !descriptor.prints_line()
            || descriptor.receiver().is_some()
            || descriptor.result_source() != CallableResultSource::Owned
            || descriptor.aborts()
            || !self.unit(self.c(descriptor.return_type()))
            || mapping.argument_index() != 0
            || mapping.parameter_index() != 0
            || mapping.mode() != ParameterMode::Borrow
            || mapping.category() != ExpressionCategory::Place
            || self.c(mapping.parameter_type()) != ty
            || mapping.crosses_thread()
            || !inputs.owned.call_site_was_entered(call)
            || inputs.owned.call_may_dispatch(call) != Some(true)
            || !inputs.owned.call_argument_completed(argument)
        {
            return None;
        }
        let index = inputs.drop_index?;
        let loans = inputs.owned.loans();
        let loan = index.exact_call_loan(call, argument, loans)?;
        let point = UnitDropPoint::CallReturn(call);
        let ends = inputs.owned.direct_call_loan_ends();
        let [end] = index.direct_call_end_rows(point, ends) else {
            return None;
        };
        let end = ends.get(*end)?;
        if index.call_loan_count(call, loans) != 1
            || loan.kind() != LoanKind::Shared
            || !matches!(loan.target(), UnitLoanTarget::Place(place) if place.is_root() && place.root() == symbol)
            || end.loan() != loan
            || end.point() != point
            || index.direct_call_end_count(call, ends) != 1
            || end.preceding_call_loan_ends() != 0
            || end.preceding_drops() != 0
        {
            return None;
        }

        Some((symbol, argument, call))
    }

    fn static_string_selection(
        &self,
        expression: lang_frontend::ast::ExpressionId,
        ty: lang_frontend::type_checking::UnitTypeId,
    ) -> Option<()> {
        let inputs = self.inputs;
        let ast = inputs.parsed.ast();
        let Expression::If {
            condition,
            then_branch,
            else_branch: Some(other),
            ..
        } = ast.expressions().get(expression).ok()?.payload()
        else {
            return None;
        };
        if !self.linear_scalar_expression(*condition) {
            return None;
        }
        for branch in [*then_branch, *other] {
            let payload = ast.statements().get(branch).ok()?.payload();
            let value = match payload {
                Statement::Expression { expression } => *expression,
                Statement::ControlBody { elements } => {
                    let [element] = elements.as_slice() else {
                        return None;
                    };
                    let Statement::Expression { expression } =
                        ast.statements().get(*element).ok()?.payload()
                    else {
                        return None;
                    };
                    *expression
                }
                _ => return None,
            };
            let Expression::String { parts } = ast.expressions().get(value).ok()?.payload() else {
                return None;
            };
            if self.expression_type(value) != Some(ty)
                || inputs.typed.expression_falls_through(self.id(value)) != Some(true)
                || !parts.iter().all(|p| matches!(p, StringPart::Text(_)))
            {
                return None;
            }
        }

        Some(())
    }

    /// Reuse the ordinary, resolved Value ABI. The actual literal temporary
    /// is delivered once; the result is an independent typed owner even
    /// when the producer happens to return the same physical allocation.
    fn string_local_call_result(
        &self,
        expression: lang_frontend::ast::ExpressionId,
        ty: lang_frontend::type_checking::UnitTypeId,
    ) -> Option<()> {
        use lang_frontend::{
            ownership_checking::{UnitDropPoint, UnitValueDeliveryKind, UnitValueDeliverySource},
            type_checking::{
                CallableResultSource, ExpressionCategory, UnitCallTarget, UnitCallableTarget,
            },
        };
        let inputs = self.inputs;
        let ast = inputs.parsed.ast();
        let call = self.id(expression);
        let Expression::Call { arguments, .. } = ast.expressions().get(expression).ok()?.payload()
        else {
            return None;
        };
        let [actual] = arguments.as_slice() else {
            return None;
        };
        let source = self.id(actual.value);
        let descriptor = inputs.typed.call(call)?;
        let UnitCallTarget::Declaration(target) = descriptor.target() else {
            return None;
        };
        let [argument] = descriptor.arguments() else {
            return None;
        };
        if actual.mode_marker.is_some()
            || actual.named_prefix.is_some()
            || !matches!(ast.expressions().get(actual.value).ok()?.payload(),
                Expression::String { parts } if parts.iter().all(|part| matches!(part, StringPart::Text(_))))
            || descriptor.receiver().is_some()
            || descriptor.aborts()
            || descriptor.result_source() != CallableResultSource::Owned
            || self.c(descriptor.return_type()) != ty
            || argument.argument_index() != 0
            || argument.parameter_index() != 0
            || argument.mode() != ParameterMode::Value
            || argument.crosses_thread()
            || argument.category() != ExpressionCategory::Temporary
            || self.c(argument.parameter_type()) != ty
            || self.expression_type_of(source) != Some(ty)
            || inputs.typed.expression_falls_through(source) != Some(true)
            || !inputs.owned.call_site_was_entered(call)
            || inputs.owned.call_may_dispatch(call) != Some(true)
            || !inputs.owned.call_argument_completed(source)
        {
            return None;
        }
        let site = inputs.source_plan.call_site(inputs.source_token, call)?;
        let key = site.dispatch_key()?;
        if !site.delegation().is_empty()
            || key.target() != UnitCallableTarget::Declaration(target)
            || key.static_self().is_some()
            || !key.callable_arguments().is_empty()
            || !key.type_arguments().iter().copied().eq(descriptor
                .instance()
                .type_arguments()
                .iter()
                .map(|&arg| self.c(arg)))
            || !inputs.function_ids.contains_key(key)
        {
            return None;
        }
        let index = inputs.drop_index?;
        let deliveries = inputs.owned.value_deliveries();
        let [row] = index.value_delivery_rows(call, deliveries) else {
            return None;
        };
        let delivery = deliveries.get(*row)?;
        (delivery.call() == call
            && delivery.argument() == source
            && delivery.kind() == UnitValueDeliveryKind::Temporary
            && delivery.source() == &UnitValueDeliverySource::Temporary(source)
            && index.call_loan_count(call, inputs.owned.loans()) == 0
            && [
                UnitDropPoint::CallReturn(call),
                UnitDropPoint::AfterExpression(source),
                UnitDropPoint::AfterExpression(call),
            ]
            .into_iter()
            .all(|point| {
                index
                    .direct_call_end_rows(point, inputs.owned.direct_call_loan_ends())
                    .is_empty()
                    && index.emission_rows(point, inputs.owned.drops()).is_empty()
            }))
        .then_some(())
    }
}
