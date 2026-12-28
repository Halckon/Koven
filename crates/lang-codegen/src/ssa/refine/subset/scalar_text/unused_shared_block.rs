//! Ordinary scalar compound/loop block with one untouched incoming Shared String.
use super::super::source_function_identity::source_function_item;
use super::*;
use lang_frontend::{
    name_resolution::SymbolKind,
    ownership_checking::{OwnershipBindingKind, UnitDropPoint},
    parser::{FunctionBody, FunctionForm, NameMarker, ParameterModeMarker},
    type_checking::{CallableResultSource, Copyability, UnitCallableTarget, UnitItemId},
};

impl Checker<'_, '_> {
    /// Preserve both original Borrow formals and the already checked scalar body.
    /// The additional family proof authorizes no use or local retirement of String.
    pub(super) fn unused_shared_scalar_block(&self) -> bool {
        self.checked_unused_shared_scalar_block().is_some()
    }

    fn checked_unused_shared_scalar_block(&self) -> Option<()> {
        let inputs = self.inputs;
        let (Some(item), RefineBody::Block(body), [scalar, shared]) = (
            inputs.function_item,
            &inputs.body,
            inputs.parameters.as_slice(),
        ) else {
            return None;
        };
        let int = inputs.typed.types().builtin(BuiltinType::Int)?;
        let string = inputs.typed.types().builtin(BuiltinType::String)?;
        if inputs.receiver.is_some()
            || inputs.function_owner.is_some()
            || inputs.static_self.is_some()
            || inputs.borrow_return.is_some()
            || inputs.carrier_return.is_some()
            || !inputs.substitutions.is_empty()
            || !inputs.callables.is_empty()
            || inputs.direct_capture_worker.is_some()
            || inputs.return_type != int
            || inputs.typed.copyability(int) != Copyability::Copyable
            || inputs.typed.copyability(string) != Copyability::MoveOnly
            || inputs.modes.as_slice() != [ParameterMode::Borrow, ParameterMode::Borrow]
            || scalar == shared
        {
            return None;
        }
        let key = inputs.source_plan.source(inputs.source_token)?;
        let UnitCallableTarget::Declaration(declaration) = key.target() else {
            return None;
        };
        if key.is_specialized() || key.deinit_owner().is_some() {
            return None;
        }
        let names = inputs.names.names();
        let record = names.index().declarations().get(declaration.index())?;
        let source = names.source_units().get(inputs.source_unit.index())?;
        let indexed = names
            .index()
            .source_units()
            .get(inputs.source_unit.index())?;
        if record.id() != declaration
            || record.source_unit() != inputs.source_unit
            || record.kind() != SymbolKind::Function
            || source.source_unit() != inputs.source_unit
            || indexed.id() != inputs.source_unit
            || indexed.source_id() != inputs.parsed.source_id()
            || source_function_item(
                inputs.parsed,
                record.root(),
                record.name_span(),
                item,
                &inputs.body,
            )?
        {
            return None;
        }
        let ast = inputs.parsed.ast();
        let function = ast.items().get(item).ok()?;
        let block = ast.statements().get(*body).ok()?;
        let Item::Function {
            extension_receiver: None,
            type_parameters,
            parameters,
            form:
                FunctionForm::Explicit {
                    result_source: None,
                    body: FunctionBody::Block(actual),
                    ..
                },
            ..
        } = function.payload()
        else {
            return None;
        };
        let signature = inputs
            .typed
            .signatures()
            .declaration(declaration)?
            .callable()?;
        if actual != body
            || !type_parameters.is_empty()
            || !signature.has_body()
            || signature.target() != key.target()
            || signature.name_span() != record.name_span()
            || signature.receiver().is_some()
            || signature.extension_receiver_symbol().is_some()
            || !signature.type_parameters().is_empty()
            || signature.return_type() != int
            || signature.result_source() != CallableResultSource::Owned
            || parameters.len() != 2
            || signature.parameters().len() != 2
        {
            return None;
        }
        for ((symbol, expected), (parameter, checked)) in [(*scalar, int), (*shared, string)]
            .into_iter()
            .zip(parameters.iter().zip(signature.parameters()))
        {
            let NameMarker::Present(marker) = parameter.name else {
                return None;
            };
            let local = source.resolution().symbols().get(symbol.symbol().index())?;
            if symbol.source_unit() != inputs.source_unit
                || local.id() != symbol.symbol()
                || local.kind() != SymbolKind::ValueParameter
                || local.span() != marker
                || local.is_synthetic()
                || !matches!(
                    parameter.mode_marker,
                    None | Some(ParameterModeMarker::Borrow(_))
                )
                || checked.symbol() != Some(symbol)
                || checked.mode() != ParameterMode::Borrow
                || checked.ty() != expected
                || inputs.typed.symbol_type(symbol) != Some(expected)
                || self.symbol_type(symbol) != Some(expected)
                || inputs.owned.binding_kind(symbol) != Some(OwnershipBindingKind::Shared)
            {
                return None;
            }
        }
        let scope = function.span();
        let block_span = block.span();
        if scope.source_id() != indexed.source_id()
            || block_span.source_id() != scope.source_id()
            || block_span.start() < scope.start()
            || block_span.end() > scope.end()
            || inputs
                .references
                .range((block_span.start(), 0)..=(block_span.end(), usize::MAX))
                .any(|(_, symbol)| symbol == shared)
        {
            return None;
        }
        // This slice only adds the existing local compound and bare-loop
        // families; do not open every other ordinary or called scalar block.
        let Statement::Block { elements } = block.payload() else {
            return None;
        };
        let [prefix, action, tail] = elements.as_slice() else {
            return None;
        };
        let Statement::LocalVariable { declaration } =
            ast.statements().get(*prefix).ok()?.payload()
        else {
            return None;
        };
        if !matches!(
            ast.items().get(*declaration).ok()?.payload(),
            Item::Variable {
                kind: VariableKind::Var,
                ..
            }
        ) {
            return None;
        }
        let action_ok = match ast.statements().get(*action).ok()?.payload() {
            Statement::Loop { .. } => true,
            Statement::Expression { expression } => matches!(
                ast.expressions().get(*expression).ok()?.payload(),
                Expression::Assignment { operator, .. } if *operator != AssignmentOperator::Assign
            ),
            _ => false,
        };
        let Statement::Expression { expression: result } =
            ast.statements().get(*tail).ok()?.payload()
        else {
            return None;
        };
        if !action_ok
            || !matches!(
                ast.expressions().get(*result).ok()?.payload(),
                Expression::Return { value: Some(_), .. }
            )
        {
            return None;
        }
        let index = inputs.drop_index?;
        let facts = inputs.owned.drops();
        let entry = UnitDropPoint::FunctionEntry(UnitItemId::new(inputs.source_unit, item));
        let exit = UnitDropPoint::AfterStatement(UnitStatementId::new(inputs.source_unit, *body));
        if !index
            .candidates(inputs.names, inputs.source_unit, scope, facts)?
            .is_empty()
            || !index
                .conditional_candidates(
                    inputs.names,
                    inputs.source_unit,
                    scope,
                    inputs.owned.conditional_receiver_drops(),
                )?
                .is_empty()
            || ![entry, exit].into_iter().all(|point| {
                index.emission_rows(point, facts).is_empty()
                    && index
                        .direct_call_end_rows(point, inputs.owned.direct_call_loan_ends())
                        .is_empty()
                    && index
                        .binding_end_rows(point, inputs.owned.borrow_results().ends())
                        .is_empty()
            })
        {
            return None;
        }
        self.linear_scalar_statement_with_string(*body, ScalarBodyContext::ClosedUnusedShared)
            .then_some(())
    }

    /// Checked operations and the ordinary scalar CFG stay authoritative. No
    /// nested calls, ownership operations or loan facts may qualify this trigger.
    pub(super) fn unused_shared_scalar_expression_facts(&self, expression: ExpressionId) -> bool {
        let inputs = self.inputs;
        let id = self.id(expression);
        let Some(index) = inputs.drop_index else {
            return false;
        };
        inputs.typed.call(id).is_none()
            && inputs.typed.ownership_primitive(id).is_none()
            && inputs.typed.construction(id).is_none()
            && inputs.typed.aggregate_projection(id).is_none()
            && inputs.typed.result_propagation(id).is_none()
            && index.call_loan_count(id, inputs.owned.loans()) == 0
            && index.direct_call_end_count(id, inputs.owned.direct_call_loan_ends()) == 0
    }
}
