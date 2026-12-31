//! Narrow ordinary no-arg Resource Array provider with a read-only element guard.
//! The checker authenticates existing typed dispatch and all five existing exit
//! plans. No new owner transfer, provider representation, or builder operation.
use super::*;
use lang_frontend::{
    ast::ExpressionId,
    name_resolution::{SymbolKind, UnitReferenceTarget, UnitSymbolId},
    parser::{BinaryOperator, NameMarker, VariableKind},
    type_checking::{UnitAggregateProjectionKind, UnitAggregateProjectionReceiver},
};

impl Checker<'_, '_> {
    pub(super) fn standalone_resource_array_factory(
        &self,
        statement: StatementId,
        plan: &UnitIterationOwnershipPlan,
        element: UnitTypeId,
    ) -> bool {
        self.resource_array_factory_proof(statement, plan, element)
            .is_some()
    }

    fn resource_array_factory_proof(
        &self,
        statement: StatementId,
        plan: &UnitIterationOwnershipPlan,
        element: UnitTypeId,
    ) -> Option<()> {
        let inputs = self.inputs;
        let ast = inputs.parsed.ast();
        let scope = inputs.source_plan.source(inputs.source_token)?;
        let UnitCallableTarget::Declaration(owner) = scope.target() else {
            return None;
        };
        let names = inputs.names.names();
        let record = names.index().declarations().get(owner.index())?;
        let [formal] = inputs.parameters.as_slice() else {
            return None;
        };
        let int = inputs.typed.types().builtin(BuiltinType::Int)?;
        if scope.is_specialized()
            || !self.relay_top_level(owner)?
            || super::super::super::source_function_identity::source_function_item(
                inputs.parsed,
                record.root(),
                record.name_span(),
                inputs.function_item?,
                &inputs.body,
            ) != Some(false)
            || inputs.receiver.is_some()
            || inputs.function_owner.is_some()
            || inputs.static_self.is_some()
            || inputs.constant_owned.is_some()
            || !inputs.substitutions.is_empty()
            || !inputs.callables.is_empty()
            || inputs.modes != [ParameterMode::Borrow]
            || self.symbol_type(*formal) != Some(int)
            || self.c(inputs.return_type) != int
            || inputs.typed.is_resource_type(element) != Some(true)
        {
            return None;
        }
        let field = self.resource_array_guard_field(element, int)?;
        let source = plan.descriptor().source();
        let UnitSequentialIterationBinding::Name(binding) = plan.descriptor().binding() else {
            return None;
        };
        if *binding == *formal || self.symbol_type(*binding) != Some(element) {
            return None;
        }
        let Expression::Call {
            callee,
            arguments,
            type_arguments,
            ..
        } = ast.expressions().get(source.expression()).ok()?.payload()
        else {
            return None;
        };
        let callee_node = ast.expressions().get(*callee).ok()?;
        let UnitCallTarget::Declaration(factory) = inputs.typed.call(source)?.target() else {
            return None;
        };
        if !arguments.is_empty()
            || !type_arguments.is_empty()
            || factory == owner
            || !self.relay_top_level(factory)?
            || !matches!(callee_node.payload(), Expression::Name)
            || !matches!(names.references_at(inputs.source_unit, callee_node.span()), [reference]
                if reference.target() == &UnitReferenceTarget::Declaration(factory))
            || !self.standalone_array_owned_call(source, plan.descriptor().source_type(), 0)
        {
            return None;
        }
        // Same single loop and three authored transfers as the Int provider,
        // not a broader admission of arbitrary resource-consuming loop bodies.
        let Statement::For {
            body, source: at, ..
        } = ast.statements().get(statement).ok()?.payload()
        else {
            return None;
        };
        if self.id(*at) != source {
            return None;
        }
        let Statement::Block { elements } = ast.statements().get(*body).ok()?.payload() else {
            return None;
        };
        let [skip, early, output, stop] = elements.as_slice() else {
            return None;
        };
        let (element_operand, continuing) = self.resource_array_guard(*skip, int)?;
        let (mode_early, returning) = self.resource_array_guard(*early, int)?;
        let (mode_stop, breaking) = self.resource_array_guard(*stop, int)?;
        let Expression::Member {
            receiver: base,
            safe: false,
            ..
        } = ast.expressions().get(element_operand).ok()?.payload()
        else {
            return None;
        };
        let projection = inputs
            .drop_index?
            .r06_projection(inputs.typed, self.id(element_operand))?;
        if projection.kind() != UnitAggregateProjectionKind::Field
            || projection.expression() != self.id(element_operand)
            || projection.receiver() != UnitAggregateProjectionReceiver::Expression(self.id(*base))
            || projection.field() != field
            || self.c(projection.ty()) != int
            || self.expression_type_of(self.id(*base)) != Some(element)
            || !matches!(
                ast.expressions().get(*base).ok()?.payload(),
                Expression::Name
            )
            || self.reference(*base) != Some(*binding)
            || !matches!(
                ast.expressions().get(continuing).ok()?.payload(),
                Expression::Continue { .. }
            )
            || !matches!(
                ast.expressions().get(breaking).ok()?.payload(),
                Expression::Break { .. }
            )
        {
            return None;
        }
        let Expression::Return {
            value: Some(returned),
            ..
        } = ast.expressions().get(returning).ok()?.payload()
        else {
            return None;
        };
        for value in [mode_early, mode_stop, *returned] {
            if !matches!(
                ast.expressions().get(value).ok()?.payload(),
                Expression::Name
            ) || self.reference(value) != Some(*formal)
                || !self.exact_array_borrow_int_formal(*formal, self.id(value))
            {
                return None;
            }
        }
        let Statement::Expression { expression } = ast.statements().get(*output).ok()?.payload()
        else {
            return None;
        };
        crate::ssa::refine::nullable_when::static_output(
            inputs,
            *expression,
            Some(UnitStatementId::new(inputs.source_unit, *output)),
        )?;
        if !self.standalone_temporary_array_edges(
            statement,
            plan,
            TemporaryArrayEdges::ContinueBreakAndIntReturn,
        ) {
            return None;
        }
        let expected = [
            Continue(self.id(continuing)),
            Return(self.id(returning)),
            Break(self.id(breaking)),
            Exhaustion,
            Fallthrough,
        ];
        if plan.exits().len() != expected.len() {
            return None;
        }
        let source_span = ast.expressions().get(source.expression()).ok()?.span();
        let index = inputs.drop_index?;
        let drops = inputs.owned.drops();
        for kind in expected {
            let mut exits = plan.exits().iter().filter(|exit| exit.kind() == kind);
            let exit = exits.next()?;
            if exits.next().is_some()
                || inputs.owned.iteration_cleanup_at(exit.point()) != Some(exit.actions())
            {
                return None;
            }
            match kind {
                Return(_) | Break(_) | Exhaustion => {
                    let Some(Action::Drop(drop)) = exit.actions().last() else {
                        return None;
                    };
                    let [row] = index.emission_rows(exit.point(), drops) else {
                        return None;
                    };
                    if drop.value_origin() != source_span || drops.get(*row) != Some(drop) {
                        return None;
                    }
                }
                Continue(_) | Fallthrough => {
                    if !index.emission_rows(exit.point(), drops).is_empty() {
                        return None;
                    }
                }
            }
        }
        Some(())
    }

    /// Exact nongeneric resource class, one declared primary-constructor val
    /// Int field. Bind the source marker to the actual nominal/field symbol;
    /// a similarly named, mutable, or foreign field does not qualify.
    fn resource_array_guard_field(
        &self,
        element: UnitTypeId,
        int: UnitTypeId,
    ) -> Option<UnitSymbolId> {
        let inputs = self.inputs;
        let (nominal, arguments) = self.class_signature(element)?;
        let [field] = nominal.fields() else {
            return None;
        };
        if !arguments.is_empty()
            || nominal.deinit().is_none()
            || self.c(field.ty()) != int
            || self.copyability_of(int) != Copyability::Copyable
        {
            return None;
        }
        let names = inputs.names.names();
        let record = names
            .index()
            .declarations()
            .get(nominal.declaration().index())?;
        let source = names.source_units().get(inputs.source_unit.index())?;
        if record.id() != nominal.declaration()
            || record.source_unit() != inputs.source_unit
            || source.source_unit() != inputs.source_unit
            || field.symbol().source_unit() != inputs.source_unit
            || record.name_span().source_id() != inputs.parsed.source_id()
        {
            return None;
        }
        let (_, Item::Classifier(class), _) =
            crate::ssa::unit_lower::unwrap_modified(inputs.parsed, record.root()).ok()?
        else {
            return None;
        };
        let [actual] = class.primary_constructor.as_ref()?.fields.as_slice() else {
            return None;
        };
        let NameMarker::Present(marker) = actual.name else {
            return None;
        };
        let symbol = source
            .resolution()
            .symbols()
            .get(field.symbol().symbol().index())?;
        (actual.kind == VariableKind::Val
            && symbol.id() == field.symbol().symbol()
            && symbol.kind() == SymbolKind::Field
            && symbol.span() == marker
            && marker.source_id() == inputs.parsed.source_id())
        .then_some(field.symbol())
    }

    /// One exact equality with an Int literal and one terminal action on the
    /// true edge. The caller additionally authenticates that left operand.
    fn resource_array_guard(
        &self,
        statement: StatementId,
        int: UnitTypeId,
    ) -> Option<(ExpressionId, ExpressionId)> {
        let ast = self.inputs.parsed.ast();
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
            right,
            operator: BinaryOperator::Equal,
            ..
        } = ast.expressions().get(*condition).ok()?.payload()
        else {
            return None;
        };
        if self.expression_type_of(self.id(*left)) != Some(int)
            || self.expression_type_of(self.id(*right)) != Some(int)
            || !matches!(
                ast.expressions().get(*right).ok()?.payload(),
                Expression::Literal(LiteralKind::Integer(_))
            )
        {
            return None;
        }
        let (Statement::Block { elements } | Statement::ControlBody { elements }) =
            ast.statements().get(*then_branch).ok()?.payload()
        else {
            return None;
        };
        let [action] = elements.as_slice() else {
            return None;
        };
        let Statement::Expression { expression: jump } =
            ast.statements().get(*action).ok()?.payload()
        else {
            return None;
        };
        (self.inputs.typed.expression_falls_through(self.id(*jump)) == Some(false))
            .then_some((*left, *jump))
    }
}
