//! R05 exact ordered two/three Owned formal scalar field tests and literal output.
//! Ordinary body/drop prechecks and the same builder remain mandatory.
use super::super::{Checker, RefineBody};
use lang_frontend::{
    name_resolution::{SymbolKind, UnitSymbolId},
    ownership_checking::{OwnershipBindingKind, UnitDropPoint, UnitDropTarget},
    parser::{
        BinaryOperator, Expression, FunctionBody, FunctionForm, IntegerLiteralKind, Item,
        LiteralKind, NameMarker, ParameterModeMarker, Statement,
    },
    type_checking::{
        BuiltinType, Copyability, ParameterMode, UnitAggregateProjectionKind,
        UnitAggregateProjectionReceiver, UnitCallableTarget, UnitItemId, UnitTypeId,
    },
};

impl Checker<'_, '_> {
    pub(in crate::ssa::refine::subset) fn r05_formal_field_output(&self) -> bool {
        self.shared_formal_literal_field_output().is_some()
            || self.r05_owned_field_outputs().is_some()
    }

    fn r05_owned_field_outputs(&self) -> Option<()> {
        let inputs = self.inputs;
        let (Some(item), RefineBody::Block(body), formals, modes) = (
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
            || !matches!(formals.len(), 2 | 3)
            || modes.len() != formals.len()
            || modes.iter().any(|mode| *mode != ParameterMode::Value)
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
        if *actual != *body
            || *declared_name != record.name_span()
            || !type_parameters.is_empty()
            || parameters.len() != formals.len()
            || function.span().source_id() != source_record.source_id()
        {
            return None;
        }
        let signature = inputs
            .typed
            .signatures()
            .declaration(declaration)?
            .callable()?;
        if signature.receiver().is_some()
            || signature.parameters().len() != formals.len()
            || signature.return_type() != inputs.return_type
        {
            return None;
        }
        let Statement::Block { elements } = ast.statements().get(*body).ok()?.payload() else {
            return None;
        };
        if elements.len() != formals.len() {
            return None;
        }
        let index = inputs.drop_index?;
        let int = inputs.typed.types().builtin(BuiltinType::Int)?;
        let mut distinct = Vec::new();
        let mut expected_rows = Vec::new();
        for (((&formal, parameter), checked), &statement) in formals
            .iter()
            .zip(parameters)
            .zip(signature.parameters())
            .zip(elements)
        {
            let NameMarker::Present(marker) = parameter.name else {
                return None;
            };
            if !matches!(parameter.mode_marker, Some(ParameterModeMarker::Own(_)))
                || formal.source_unit() != inputs.source_unit
                || inputs.owned.binding_kind(formal) != Some(OwnershipBindingKind::Owned)
                || distinct.iter().any(|(prior, _)| *prior == formal)
            {
                return None;
            }
            let symbol = source.resolution().symbols().get(formal.symbol().index())?;
            let ty = self.symbol_type(formal)?;
            let (nominal, arguments) = self.class_signature(ty)?;
            let [field] = nominal.fields() else {
                return None;
            };
            if symbol.id() != formal.symbol()
                || symbol.kind() != SymbolKind::ValueParameter
                || symbol.span() != marker
                || symbol.is_synthetic()
                || inputs.typed.symbol_type(formal) != Some(ty)
                || inputs.typed.copyability(ty) != Copyability::MoveOnly
                || !self.closed_nonresource_class(ty)
                || !arguments.is_empty()
                || !nominal.type_parameters().is_empty()
                || self.class_fields(ty).as_deref() != Some(&[int])
                || checked.symbol() != Some(formal)
                || checked.mode() != ParameterMode::Value
                || checked.ty() != ty
                || distinct.iter().any(|(_, prior)| *prior == ty)
            {
                return None;
            }
            distinct.push((formal, ty));
            expected_rows.extend(self.r05_owned_field_output(
                statement,
                formal,
                ty,
                field.symbol(),
                marker,
                function.span(),
            )?);
        }
        let drops = inputs.owned.drops();
        let conditional = inputs.owned.conditional_receiver_drops();
        let point = UnitDropPoint::FunctionEntry(UnitItemId::new(inputs.source_unit, item));
        (index.candidates(inputs.names, inputs.source_unit, function.span(), drops)?
            == expected_rows
            && index
                .conditional_candidates(
                    inputs.names,
                    inputs.source_unit,
                    function.span(),
                    conditional,
                )?
                .is_empty()
            && self.quiet_r05_points(&[], &[*body], None)
            && index.emission_rows(point, drops).is_empty()
            && index
                .first_conditional_emission(point, conditional)
                .is_none()
            && index
                .direct_call_end_rows(point, inputs.owned.direct_call_loan_ends())
                .is_empty()
            && index
                .binding_end_rows(point, inputs.owned.borrow_results().ends())
                .is_empty())
        .then_some(())
    }

    pub(in crate::ssa::refine::subset) fn r05_owned_field_output(
        &self,
        statement: lang_frontend::ast::StatementId,
        formal: UnitSymbolId,
        ty: UnitTypeId,
        field: UnitSymbolId,
        marker: lang_frontend::source::Span,
        scope: lang_frontend::source::Span,
    ) -> Option<[usize; 2]> {
        let inputs = self.inputs;
        let ast = inputs.parsed.ast();
        let int = inputs.typed.types().builtin(BuiltinType::Int)?;
        let boolean = inputs.typed.types().builtin(BuiltinType::Boolean)?;
        let Statement::Expression { expression } = ast.statements().get(statement).ok()?.payload()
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
            || projection.field() != field
            || projection.ty() != int
            || receiver.source_unit() != inputs.source_unit
            || !matches!(
                ast.expressions().get(receiver.expression()).ok()?.payload(),
                Expression::Name
            )
            || self.reference(receiver.expression()) != Some(formal)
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
        // The exact singleton then-body continues through its expression
        // child. The frontend publishes no independent Block/ControlBody fact.
        if [statement, *output]
            .into_iter()
            .any(|id| inputs.statement_falls_through(id) != Some(true))
        {
            return None;
        }
        let literal_row = self.exact_literal_output_statement(*output)?;
        // Last scalar field read ends the owner's custody before either branch.
        let named_point = UnitDropPoint::AfterExpression(self.id(*left));
        let drops = inputs.owned.drops();
        let [named_row] = index.emission_rows(named_point, drops) else {
            return None;
        };
        let row = drops.get(*named_row)?;
        if row.point() != named_point
            || row.target() != UnitDropTarget::Named(formal)
            || row.value_origin() != marker
            || row.is_conditional_temporary()
        {
            return None;
        }
        let left_id = self.id(*left);
        if !self.quiet_r05_points(
            &[if_id, condition_id, self.id(*right), receiver],
            &[statement, *then_branch],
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
            UnitDropPoint::AfterExpression(left_id),
            UnitDropPoint::AfterBinaryOperands(left_id),
            UnitDropPoint::CallReturn(left_id),
            UnitDropPoint::ControlTransfer(left_id),
            UnitDropPoint::LambdaEntry(left_id),
            UnitDropPoint::BeforeReplacement(left_id),
            UnitDropPoint::AfterReplacement(left_id),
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
            (if point == named_point {
                index.emission_rows(point, drops) == [*named_row]
            } else {
                index.emission_rows(point, drops).is_empty()
            }) && index
                .first_conditional_emission(point, conditional)
                .is_none()
                && index.direct_call_end_rows(point, ends).is_empty()
                && index.binding_end_rows(point, bindings).is_empty()
        })
        .then_some([*named_row, literal_row])
    }
}
