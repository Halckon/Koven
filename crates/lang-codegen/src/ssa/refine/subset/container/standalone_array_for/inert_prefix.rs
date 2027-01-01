//! Exact ordinary Unit prefix + existing terminal-Break projection provider.
//! The ordinary CFG is still emitted; this is a route certificate, not folding.
use super::*;
use lang_frontend::{
    ast::ExpressionId,
    name_resolution::{SymbolKind, UnitReferenceTarget},
    parser::{BinaryOperator, NameMarker},
    type_checking::{UnitAggregateProjectionReceiver, UnitItemId},
};
use std::collections::HashMap;

impl Checker<'_, '_> {
    pub(in crate::ssa::refine::subset::container) fn inert_prefix_projection_array(
        &self,
        statement: StatementId,
        plan: &UnitIterationOwnershipPlan,
    ) -> bool {
        self.inert_prefix_projection_array_proof(statement, plan)
            .is_some()
    }

    fn inert_prefix_projection_array_proof(
        &self,
        statement: StatementId,
        plan: &UnitIterationOwnershipPlan,
    ) -> Option<()> {
        let inputs = self.inputs;
        let RefineBody::Block(block) = inputs.body else {
            return None;
        };
        let item = inputs.function_item?;
        if inputs.receiver.is_some()
            || inputs.function_owner.is_some()
            || inputs.static_self.is_some()
            || inputs.constant_owned.is_some()
            || !inputs.substitutions.is_empty()
            || !inputs.callables.is_empty()
            || !inputs.parameters.is_empty()
            || !inputs.modes.is_empty()
            || !self.unit(inputs.return_type)
        {
            return None;
        }
        let ast = inputs.parsed.ast();
        let key = inputs.source_plan.source(inputs.source_token)?;
        let UnitCallableTarget::Declaration(owner) = key.target() else {
            return None;
        };
        let names = inputs.names.names();
        let record = names.index().declarations().get(owner.index())?;
        let source = names
            .index()
            .source_units()
            .get(inputs.source_unit.index())?;
        if key.is_specialized()
            || !self.relay_top_level(owner)?
            || record.id() != owner
            || record.kind() != SymbolKind::Function
            || record.source_unit() != inputs.source_unit
            || source.id() != inputs.source_unit
            || source.source_id() != inputs.parsed.source_id()
            || super::super::super::source_function_identity::source_function_item(
                inputs.parsed,
                record.root(),
                record.name_span(),
                item,
                &inputs.body,
            )?
        {
            return None;
        }
        let scope = ast.items().get(item).ok()?;
        let Item::Function {
            name: NameMarker::Present(_),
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
        } = scope.payload()
        else {
            return None;
        };
        if !type_parameters.is_empty() || !parameters.is_empty() || *actual != block {
            return None;
        }
        let Statement::Block { elements } = ast.statements().get(block).ok()?.payload() else {
            return None;
        };
        let [prefix, provider] = elements.as_slice() else {
            return None;
        };
        if *provider != statement {
            return None;
        }
        let prefix_node = ast.statements().get(*prefix).ok()?;
        let Statement::While {
            condition,
            body: prefix_body,
            ..
        } = prefix_node.payload()
        else {
            return None;
        };
        if !matches!(
            ast.expressions().get(*condition).ok()?.payload(),
            Expression::Literal(LiteralKind::Boolean(false))
        ) || self.expression_type_of(self.id(*condition))
            != inputs.typed.types().builtin(BuiltinType::Boolean)
            || inputs.typed.expression_falls_through(self.id(*condition)) != Some(true)
        {
            return None;
        }
        // The ordinary literal-false CFG retains an unreachable structural
        // true arm. Each independent literal output in its finite flat block
        // must own a distinct source-qualified call-return drop. Index those
        // actual points once, without an arbitrary output-count limit.
        let Statement::Block { elements: outputs } =
            ast.statements().get(*prefix_body).ok()?.payload()
        else {
            return None;
        };
        let drops = inputs.owned.drops();
        let mut expected_by_point = HashMap::new();
        let mut prefix_drops = Vec::with_capacity(outputs.len());
        for output in outputs {
            let row = self.exact_prefix_literal_output(*output)?;
            let point = drops.get(row)?.point();
            // An immutable row belongs to exactly one execution point. A
            // repeated ordinal (or a second row at the same point) is invalid.
            if expected_by_point.insert(point, row).is_some() {
                return None;
            }
            prefix_drops.push(row);
        }
        let descriptor = plan.descriptor();
        let for_id = UnitStatementId::new(inputs.source_unit, statement);
        let source_id = descriptor.source();
        let UnitSequentialIterationBinding::Name(binding) = descriptor.binding() else {
            return None;
        };
        if descriptor.statement() != for_id
            || inputs.typed.sequential_iteration(for_id) != Some(descriptor)
            || descriptor.provider()
                != IterationProvider::Sequential(SequentialContainerKind::Array)
            || !self.string(self.c(descriptor.element_type()))
            || plan.source_access() != UnitIterationSourceAccess::Temporary
            || plan.source() != Some(&UnitLoanTarget::Temporary(source_id))
            || source_id.source_unit() != inputs.source_unit
        {
            return None;
        }
        let Statement::For { source, body, .. } = ast.statements().get(statement).ok()?.payload()
        else {
            return None;
        };
        if self.id(*source) != source_id {
            return None;
        }
        let typed_index = inputs.drop_index?;
        let constructor = typed_index.r06_container(inputs.typed, source_id)?;
        let Expression::Call { arguments, .. } = ast.expressions().get(*source).ok()?.payload()
        else {
            return None;
        };
        let [argument] = arguments.as_slice() else {
            return None;
        };
        if constructor.kind() != ContainerConstructionKind::ListForm
            || constructor.container() != SequentialContainerKind::Array
            || constructor.parameter_modes() != [ParameterMode::Value]
            || !matches!(ast.expressions().get(argument.value).ok()?.payload(), Expression::String { parts } if parts.iter().all(|part| matches!(part, StringPart::Text(_))))
        {
            return None;
        }
        let Statement::Block { elements } = ast.statements().get(*body).ok()?.payload() else {
            return None;
        };
        let [conditional, breaking] = elements.as_slice() else {
            return None;
        };
        let Statement::Expression {
            expression: control,
        } = ast.statements().get(*conditional).ok()?.payload()
        else {
            return None;
        };
        let Expression::If {
            condition: comparison,
            then_branch,
            else_branch: None,
            ..
        } = ast.expressions().get(*control).ok()?.payload()
        else {
            return None;
        };
        let Expression::Binary {
            left,
            operator: BinaryOperator::Equal,
            right,
            ..
        } = ast.expressions().get(*comparison).ok()?.payload()
        else {
            return None;
        };
        let (Statement::Block { elements } | Statement::ControlBody { elements }) =
            ast.statements().get(*then_branch).ok()?.payload()
        else {
            return None;
        };
        let [output] = elements.as_slice() else {
            return None;
        };
        let Statement::Expression { expression: print } =
            ast.statements().get(*output).ok()?.payload()
        else {
            return None;
        };
        let Expression::Call { arguments, .. } = ast.expressions().get(*print).ok()?.payload()
        else {
            return None;
        };
        let [printed] = arguments.as_slice() else {
            return None;
        };
        if self.reference(printed.value) != Some(*binding)
            || !inputs.typed.call(self.id(*print))?.prints_line()
        {
            return None;
        }
        let Statement::Expression { expression: jump } =
            ast.statements().get(*breaking).ok()?.payload()
        else {
            return None;
        };
        if self.direct_terminal_array_break(statement) != Some(self.id(*jump))
            || !self.standalone_temporary_array_edges(
                statement,
                plan,
                TemporaryArrayEdges::TerminalBreak(self.id(*jump)),
            )
        {
            return None;
        }
        let mut receiver = *left;
        let mut fields = Vec::with_capacity(3);
        let string = inputs.typed.types().builtin(BuiltinType::String)?;
        if !matches!(self.kind(self.expression_type_of(self.id(receiver))?), Some(UnitTypeKind::Nullable(inner)) if *inner == string)
        {
            return None;
        }
        for _ in 0..3 {
            let node = ast.expressions().get(receiver).ok()?;
            let Expression::Member {
                receiver: base,
                safe: false,
                ..
            } = node.payload()
            else {
                return None;
            };
            let field = typed_index.r06_projection(inputs.typed, self.id(receiver))?;
            if field.receiver() != UnitAggregateProjectionReceiver::Expression(self.id(*base))
                || field.expression() != self.id(receiver)
                || self.expression_type_of(self.id(receiver)) != Some(self.c(field.ty()))
            {
                return None;
            }
            fields.push(field.field());
            receiver = *base;
        }
        if fields[0] == fields[1]
            || fields[0] == fields[2]
            || fields[1] == fields[2]
            || !self.class(self.expression_type_of(self.id(receiver))?)
        {
            return None;
        }
        for call in [receiver, *right] {
            let node = ast.expressions().get(call).ok()?;
            let Expression::Call {
                callee,
                arguments,
                type_arguments,
                ..
            } = node.payload()
            else {
                return None;
            };
            let callee = ast.expressions().get(*callee).ok()?;
            let id = self.id(call);
            let UnitCallTarget::Declaration(target) = inputs.typed.call(id)?.target() else {
                return None;
            };
            let record = names.index().declarations().get(target.index())?;
            if !arguments.is_empty()
                || !type_arguments.is_empty()
                || !matches!(callee.payload(), Expression::Name)
                || !matches!(names.references_at(inputs.source_unit,callee.span()),[reference] if reference.target()==&UnitReferenceTarget::Declaration(target))
                || !self.relay_top_level(target)?
                || record.id() != target
                || record.source_unit() != inputs.source_unit
                || !self.standalone_array_owned_call(id, self.expression_type_of(id)?, 0)
            {
                return None;
            }
        }
        let expected = [
            (
                UnitDropPoint::AfterBinaryOperands(self.id(*comparison)),
                self.id(receiver),
            ),
            (UnitDropPoint::ControlTransfer(self.id(*jump)), source_id),
            (UnitDropPoint::LoopExit(for_id), source_id),
        ];
        let index = inputs.drop_index?;
        let mut rows = index.candidates(inputs.names, inputs.source_unit, scope.span(), drops)?;
        let mut exact = Vec::new();
        let mut provider_rows = Vec::with_capacity(expected.len());
        for (point, target) in expected {
            let [row] = index.emission_rows(point, drops) else {
                return None;
            };
            let drop = drops.get(*row)?;
            if drop.point() != point
                || drop.target() != UnitDropTarget::Temporary(target)
                || drop.value_origin() != ast.expressions().get(target.expression()).ok()?.span()
                || drop.is_conditional_temporary()
            {
                return None;
            }
            exact.push(*row);
            provider_rows.push((point, *row));
        }
        exact.extend(prefix_drops.iter().copied());
        rows.sort_unstable();
        exact.sort_unstable();
        if rows != exact
            || !index
                .conditional_candidates(
                    inputs.names,
                    inputs.source_unit,
                    scope.span(),
                    inputs.owned.conditional_receiver_drops(),
                )?
                .is_empty()
        {
            return None;
        }
        // Only the authenticated output temporary may have a prefix drop. Check execution
        // points as well as origin-indexed rows (wrong-origin facts fail).
        let condition_id = self.id(*condition);
        let mut points = vec![
            UnitDropPoint::FunctionEntry(UnitItemId::new(inputs.source_unit, item)),
            UnitDropPoint::AfterStatement(UnitStatementId::new(inputs.source_unit, block)),
            UnitDropPoint::AfterStatement(UnitStatementId::new(inputs.source_unit, *prefix)),
            UnitDropPoint::AfterStatement(UnitStatementId::new(inputs.source_unit, *prefix_body)),
            UnitDropPoint::LoopExit(UnitStatementId::new(inputs.source_unit, *prefix)),
        ];
        self.inert_expression_points(condition_id.expression(), &mut points);
        self.inert_statement_points(*prefix_body, &mut points)?;
        for point in points {
            let expected_prefix = expected_by_point
                .get(&point)
                .map_or(&[][..], std::slice::from_ref);
            if index.emission_rows(point, drops) != expected_prefix
                || index
                    .first_conditional_emission(point, inputs.owned.conditional_receiver_drops())
                    .is_some()
                || !index
                    .direct_call_end_rows(point, inputs.owned.direct_call_loan_ends())
                    .is_empty()
                || !index
                    .binding_end_rows(point, inputs.owned.borrow_results().ends())
                    .is_empty()
            {
                return None;
            }
        }
        // The prefix and provider points cannot share a drop ordinal.
        // Extend the same index only after checking the complete prefix.
        for (point, row) in provider_rows {
            if expected_by_point.insert(point, row).is_some() {
                return None;
            }
        }
        // Inspect execution points of the finite admitted syntax, not only
        // the origin range. No other ordinary or conditional cleanup may
        // attach to this driver.
        let mut all = vec![UnitDropPoint::FunctionEntry(UnitItemId::new(
            inputs.source_unit,
            item,
        ))];
        self.inert_statement_points(block, &mut all)?;
        for point in all {
            let actual = index.emission_rows(point, drops);
            let wanted = expected_by_point
                .get(&point)
                .map_or(&[][..], std::slice::from_ref);
            if actual != wanted
                || index
                    .first_conditional_emission(point, inputs.owned.conditional_receiver_drops())
                    .is_some()
            {
                return None;
            }
        }
        Some(())
    }

    /// Reuse the existing concrete literal output receipt, not a second
    /// ownership model. The enclosing proof checks the complete scoped and
    /// per-point inventory, including the otherwise inert prefix's AST.
    fn exact_prefix_literal_output(&self, statement: StatementId) -> Option<usize> {
        let inputs = self.inputs;
        let ast = inputs.parsed.ast();
        let Statement::Expression { expression } = ast.statements().get(statement).ok()?.payload()
        else {
            return None;
        };
        let Expression::Call {
            callee,
            type_arguments_span: None,
            ..
        } = ast.expressions().get(*expression).ok()?.payload()
        else {
            return None;
        };
        let callee = ast.expressions().get(*callee).ok()?;
        let call = inputs.typed.call(self.id(*expression))?;
        let UnitCallTarget::External(target) = call.target() else {
            return None;
        };
        let [reference] = inputs
            .names
            .names()
            .references_at(inputs.source_unit, callee.span())
        else {
            return None;
        };
        let exact_reference = match reference.target() {
            UnitReferenceTarget::External(actual) => *actual == target,
            UnitReferenceTarget::ExternalOverloadSet(actual) => {
                actual.iter().filter(|&&id| id == target).count() == 1
            }
            _ => false,
        };
        if call.expression() != self.id(*expression) || !exact_reference {
            return None;
        }
        self.exact_literal_output_statement(statement)
    }

    fn inert_statement_points(
        &self,
        statement: StatementId,
        points: &mut Vec<UnitDropPoint>,
    ) -> Option<()> {
        let id = UnitStatementId::new(self.inputs.source_unit, statement);
        points.extend([
            UnitDropPoint::AfterStatement(id),
            UnitDropPoint::LoopExit(id),
        ]);
        let ast = self.inputs.parsed.ast();
        match ast.statements().get(statement).ok()?.payload() {
            Statement::Block { elements } | Statement::ControlBody { elements } => {
                for element in elements {
                    self.inert_statement_points(*element, points)?;
                }
            }
            Statement::While {
                condition, body, ..
            } => {
                self.inert_tree_expression_points(*condition, points)?;
                self.inert_statement_points(*body, points)?;
            }
            Statement::For { source, body, .. } => {
                self.inert_tree_expression_points(*source, points)?;
                self.inert_statement_points(*body, points)?;
            }
            Statement::Expression { expression } => {
                self.inert_tree_expression_points(*expression, points)?
            }
            _ => return None,
        }
        Some(())
    }

    fn inert_tree_expression_points(
        &self,
        expression: ExpressionId,
        points: &mut Vec<UnitDropPoint>,
    ) -> Option<()> {
        self.inert_expression_points(expression, points);
        let ast = self.inputs.parsed.ast();
        match ast.expressions().get(expression).ok()?.payload() {
            Expression::If {
                condition,
                then_branch,
                else_branch: None,
                ..
            } => {
                self.inert_tree_expression_points(*condition, points)?;
                self.inert_statement_points(*then_branch, points)?;
            }
            Expression::Binary { left, right, .. } => {
                self.inert_tree_expression_points(*left, points)?;
                self.inert_tree_expression_points(*right, points)?;
            }
            Expression::Call {
                callee, arguments, ..
            } => {
                self.inert_tree_expression_points(*callee, points)?;
                for argument in arguments {
                    self.inert_tree_expression_points(argument.value, points)?;
                }
            }
            Expression::Member {
                receiver,
                safe: false,
                ..
            } => self.inert_tree_expression_points(*receiver, points)?,
            Expression::Literal(_)
            | Expression::Name
            | Expression::String { .. }
            | Expression::Break { .. } => {}
            _ => return None,
        }
        Some(())
    }

    fn inert_expression_points(&self, expression: ExpressionId, points: &mut Vec<UnitDropPoint>) {
        let id = self.id(expression);
        points.extend([
            UnitDropPoint::AfterExpression(id),
            UnitDropPoint::AfterBinaryOperands(id),
            UnitDropPoint::CallReturn(id),
            UnitDropPoint::ControlTransfer(id),
            UnitDropPoint::LambdaEntry(id),
            UnitDropPoint::BeforeReplacement(id),
            UnitDropPoint::AfterReplacement(id),
        ]);
        for branch in 0..2 {
            points.extend([
                UnitDropPoint::BranchEntry {
                    control: id,
                    branch,
                },
                UnitDropPoint::BranchExit {
                    control: id,
                    branch,
                },
            ]);
        }
    }
}
