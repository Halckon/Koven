//! The residual nonresource Shared formal field equality and literal output.
//! Ordinary body/drop prechecks and the same builder remain mandatory.
use super::super::{Checker, RefineBody};
use lang_frontend::{
    name_resolution::SymbolKind,
    ownership_checking::{OwnershipBindingKind, UnitDropPoint},
    parser::{
        BinaryOperator, Expression, FunctionBody, FunctionForm, IntegerLiteralKind, Item,
        LiteralKind, NameMarker, ParameterModeMarker, Statement,
    },
    type_checking::{
        BuiltinType, Copyability, ParameterMode, UnitAggregateProjectionKind,
        UnitAggregateProjectionReceiver, UnitCallableTarget, UnitItemId,
    },
};

impl Checker<'_, '_> {
    pub(in crate::ssa::refine::subset) fn shared_formal_literal_field_output(&self) -> Option<()> {
        let inputs = self.inputs;
        let (Some(item), RefineBody::Block(body), [formal], [ParameterMode::Borrow]) = (
            inputs.function_item,
            &inputs.body,
            inputs.parameters.as_slice(),
            inputs.modes.as_slice(),
        ) else {
            return None;
        };
        if !self.ordinary_r05_caller()
            || inputs.receiver.is_some()
            || inputs.static_self.is_some()
            || inputs.borrow_return.is_some()
            || inputs.carrier_return.is_some()
            || inputs.constant_owned.is_some()
            || !inputs.substitutions.is_empty()
            || !inputs.callables.is_empty()
            || inputs.direct_capture_worker.is_some()
            || formal.source_unit() != inputs.source_unit
            || inputs.owned.binding_kind(*formal) != Some(OwnershipBindingKind::Shared)
            || !self.unit(inputs.return_type)
        {
            return None;
        }
        let key = inputs.source_plan.source(inputs.source_token)?;
        let UnitCallableTarget::Declaration(declaration) = key.target() else {
            return None;
        };
        let names = inputs.names.names();
        let record = names.index().declarations().get(declaration.index())?;
        let source = names.source_units().get(inputs.source_unit.index())?;
        let source_record = names
            .index()
            .source_units()
            .get(inputs.source_unit.index())?;
        if record.id() != declaration
            || record.kind() != SymbolKind::Function
            || record.source_unit() != inputs.source_unit
            || record.root() != item
            || source.source_unit() != inputs.source_unit
            || source_record.id() != inputs.source_unit
            || source_record.source_id() != inputs.parsed.source_id()
        {
            return None;
        }
        let ast = inputs.parsed.ast();
        let function = ast.items().get(item).ok()?;
        let Item::Function {
            extension_receiver: None,
            type_parameters,
            name: NameMarker::Present(declared_name),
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
        let [parameter] = parameters.as_slice() else {
            return None;
        };
        let NameMarker::Present(marker) = parameter.name else {
            return None;
        };
        if *actual != *body
            || *declared_name != record.name_span()
            || !type_parameters.is_empty()
            || !matches!(
                parameter.mode_marker,
                None | Some(ParameterModeMarker::Borrow(_))
            )
            || function.span().source_id() != source_record.source_id()
        {
            return None;
        }
        let symbol = source.resolution().symbols().get(formal.symbol().index())?;
        let ty = self.symbol_type(*formal)?;
        let int = inputs.typed.types().builtin(BuiltinType::Int)?;
        let boolean = inputs.typed.types().builtin(BuiltinType::Boolean)?;
        let (nominal, arguments) = self.class_signature(ty)?;
        let [field] = nominal.fields() else {
            return None;
        };
        let signature = inputs
            .typed
            .signatures()
            .declaration(declaration)?
            .callable()?;
        let [checked] = signature.parameters() else {
            return None;
        };
        if symbol.id() != formal.symbol()
            || symbol.kind() != SymbolKind::ValueParameter
            || symbol.span() != marker
            || symbol.is_synthetic()
            || inputs.typed.symbol_type(*formal) != Some(ty)
            || inputs.typed.copyability(ty) != Copyability::MoveOnly
            || !self.closed_nonresource_class(ty)
            || !arguments.is_empty()
            || !nominal.type_parameters().is_empty()
            || self.class_fields(ty).as_deref() != Some(&[int])
            || signature.receiver().is_some()
            || checked.symbol() != Some(*formal)
            || checked.mode() != ParameterMode::Borrow
            || checked.ty() != ty
            || signature.return_type() != inputs.return_type
        {
            return None;
        }
        let Statement::Block { elements } = ast.statements().get(*body).ok()?.payload() else {
            return None;
        };
        let [statement] = elements.as_slice() else {
            return None;
        };
        let Statement::Expression { expression } = ast.statements().get(*statement).ok()?.payload()
        else {
            return None;
        };
        let Expression::If {
            condition,
            then_branch,
            else_branch: None,
            ..
        } = ast.expressions().get(*expression).ok()?.payload()
        else {
            return None;
        };
        let Expression::Binary {
            left,
            operator: BinaryOperator::Equal,
            right,
            ..
        } = ast.expressions().get(*condition).ok()?.payload()
        else {
            return None;
        };
        if !matches!(
            ast.expressions().get(*right).ok()?.payload(),
            Expression::Literal(LiteralKind::Integer(IntegerLiteralKind::Unsuffixed))
        ) {
            return None;
        }
        let index = inputs.drop_index?;
        let projection = index.r06_projection(inputs.typed, self.id(*left))?;
        let UnitAggregateProjectionReceiver::Expression(receiver) = projection.receiver() else {
            return None;
        };
        if projection.expression() != self.id(*left)
            || projection.kind() != UnitAggregateProjectionKind::Field
            || projection.field() != field.symbol()
            || projection.ty() != int
            || receiver.source_unit() != inputs.source_unit
            || !matches!(
                ast.expressions().get(receiver.expression()).ok()?.payload(),
                Expression::Name
            )
            || self.reference(receiver.expression()) != Some(*formal)
        {
            return None;
        }
        let if_id = self.id(*expression);
        let condition_id = self.id(*condition);
        let checked = [
            (*expression, inputs.return_type),
            (*condition, boolean),
            (*left, int),
            (*right, int),
            (receiver.expression(), ty),
        ];
        let scope = function.span();
        if checked.into_iter().any(|(expr, expected)| {
            let id = self.id(expr);
            ast.expressions().get(expr).ok().is_none_or(|node| {
                let span = node.span();
                span.source_id() != scope.source_id()
                    || span.start() < scope.start()
                    || span.end() > scope.end()
            }) || inputs.typed.expression_type(id) != Some(expected)
                || inputs.typed.expression_falls_through(id) != Some(true)
                || inputs.typed.call(id).is_some()
                || index.r05_typed_effect_present(inputs.typed, id)
                || inputs.typed.result_propagation(id).is_some()
        }) || inputs.typed.ordinary_boolean_outcomes(condition_id) != (true, true)
            || inputs.typed.syntactic_if_outcomes(if_id) != (true, true)
        {
            return None;
        }
        let (Statement::Block { elements } | Statement::ControlBody { elements }) =
            ast.statements().get(*then_branch).ok()?.payload()
        else {
            return None;
        };
        let [output] = elements.as_slice() else {
            return None;
        };
        // The frontend publishes fallthrough for the two expression statements,
        // not their containing Block/ControlBody nodes. Their exact single-child
        // structure above supplies the container continuation proof.
        if [*statement, *output]
            .into_iter()
            .any(|id| inputs.statement_falls_through(id) != Some(true))
        {
            return None;
        }
        // Only the actual independently borrowed literal owns a temporary.
        // Its existing helper validates the sole scoped drop and direct ends.
        self.closed_literal_output(*output)?;
        if !self.quiet_r05_points(
            &[
                if_id,
                condition_id,
                self.id(*left),
                self.id(*right),
                receiver,
            ],
            &[*statement, *then_branch, *body],
            None,
        ) {
            return None;
        }
        let drops = inputs.owned.drops();
        let conditional = inputs.owned.conditional_receiver_drops();
        let ends = inputs.owned.direct_call_loan_ends();
        let bindings = inputs.owned.borrow_results().ends();
        let loans = inputs.owned.loans();
        if [
            if_id,
            condition_id,
            self.id(*left),
            self.id(*right),
            receiver,
        ]
        .into_iter()
        .any(|id| index.call_loan_count(id, loans) != 0)
        {
            return None;
        }
        [
            UnitDropPoint::FunctionEntry(UnitItemId::new(inputs.source_unit, item)),
            UnitDropPoint::BranchEntry {
                control: if_id,
                branch: 0,
            },
            UnitDropPoint::BranchEntry {
                control: if_id,
                branch: 1,
            },
            UnitDropPoint::BranchExit {
                control: if_id,
                branch: 0,
            },
            UnitDropPoint::BranchExit {
                control: if_id,
                branch: 1,
            },
        ]
        .into_iter()
        .all(|point| {
            index.emission_rows(point, drops).is_empty()
                && index
                    .first_conditional_emission(point, conditional)
                    .is_none()
                && index.direct_call_end_rows(point, ends).is_empty()
                && index.binding_end_rows(point, bindings).is_empty()
        })
        .then_some(())
    }
}
