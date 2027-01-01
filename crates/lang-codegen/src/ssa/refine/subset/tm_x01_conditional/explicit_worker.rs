//! R08 worker only: two ordinary explicit return edges, not a conditional
//! owner join. The existing builder delivers the chosen formal and retires the
//! opposite one at that authored return point (Copyable needs no physical Drop).
use super::*;
use lang_frontend::{
    ast::{ExpressionId, ItemId, StatementId},
    source::Span,
    type_checking::UnitTypeId,
};

impl Checker<'_, '_> {
    /// Called only after the parent proof authenticates the exact function,
    /// generic specialization, concrete type and three distinct formal roots.
    pub(super) fn tm_x01_explicit_worker(
        &self,
        body: StatementId,
        roots: [UnitSymbolId; 3],
        boolean: UnitTypeId,
        generic: UnitTypeId,
    ) -> Option<()> {
        let inputs = self.inputs;
        let expressions = self.tm_x01_explicit_worker_source(
            (inputs.function_item?, inputs.scope_span()?),
            body,
            roots,
            boolean,
            generic,
        )?;
        let unit = inputs.typed.types().builtin(BuiltinType::Unit)?;
        let nothing = inputs.typed.types().builtin(BuiltinType::Nothing)?;
        // Retain the specialization's concrete checks. The shared source proof
        // does not read another function's expressions using caller bindings.
        let concrete = inputs.return_type;
        expressions
            .into_iter()
            .zip([unit, boolean, nothing, concrete, nothing, concrete])
            .all(|(expr, ty)| self.expression_type(expr) == Some(ty))
            .then_some(())
    }

    /// Shared template proof for the exact same-source worker, independent of
    /// the active callable's scope or substitution map. Its consumer must
    /// separately authenticate the declaration, roots and actual specialization
    /// before granting admission.
    pub(in crate::ssa::refine::subset) fn tm_x01_explicit_worker_source(
        &self,
        (item, scope): (ItemId, Span),
        body: StatementId,
        [flag, left, right]: [UnitSymbolId; 3],
        boolean: UnitTypeId,
        generic: UnitTypeId,
    ) -> Option<[ExpressionId; 6]> {
        let inputs = self.inputs;
        let typed = inputs.typed;
        let ast = inputs.parsed.ast();
        let index = inputs.drop_index?;
        let drops = inputs.owned.drops();
        let conditional = inputs.owned.conditional_owners()?;
        let within = |span: Span| {
            span.source_id() == scope.source_id()
                && span.start() >= scope.start()
                && span.end() <= scope.end()
        };
        let block = ast.statements().get(body).ok()?;
        let Statement::Block { elements } = block.payload() else {
            return None;
        };
        let [guard_stmt, tail_stmt] = elements.as_slice() else {
            return None;
        };
        let statement_expression = |id| {
            let node = ast.statements().get(id).ok()?;
            let Statement::Expression { expression } = node.payload() else {
                return None;
            };
            within(node.span()).then_some(*expression)
        };
        let control = statement_expression(*guard_stmt)?;
        let control_node = ast.expressions().get(control).ok()?;
        let Expression::If {
            condition,
            then_branch,
            else_branch: None,
            ..
        } = control_node.payload()
        else {
            return None;
        };
        let then_node = ast.statements().get(*then_branch).ok()?;
        let Statement::ControlBody { elements } = then_node.payload() else {
            return None;
        };
        let [return_stmt] = elements.as_slice() else {
            return None;
        };
        let early = statement_expression(*return_stmt)?;
        let tail = statement_expression(*tail_stmt)?;
        let returned = |expr| {
            let node = ast.expressions().get(expr).ok()?;
            let Expression::Return {
                value: Some(value), ..
            } = node.payload()
            else {
                return None;
            };
            let nothing = typed.types().builtin(BuiltinType::Nothing)?;
            (within(node.span())
                && typed.expression_type(self.id(expr)) == Some(nothing)
                && typed.expression_category(self.id(expr)) == Some(ExpressionCategory::Temporary))
            .then_some((*value, node.span()))
        };
        let (yes, early_span) = returned(early)?;
        let (no, tail_span) = returned(tail)?;
        let unit = typed.types().builtin(BuiltinType::Unit)?;
        if !within(block.span())
            || !within(control_node.span())
            || !within(then_node.span())
            || early_span.start() < then_node.span().start()
            || early_span.end() > then_node.span().end()
            || control_node.span().end() > tail_span.start()
            || typed.expression_type(self.id(control)) != Some(unit)
            || typed.expression_category(self.id(control)) != Some(ExpressionCategory::Temporary)
            || typed.ordinary_boolean_outcomes(self.id(*condition)) != (true, true)
            || typed.syntactic_if_outcomes(self.id(control)) != (true, true)
        {
            return None;
        }
        let check_root = |expr: ExpressionId, expected: UnitSymbolId, template| {
            let node = ast.expressions().get(expr).ok()?;
            let [reference] = self.references_at(node.span()) else {
                return None;
            };
            (within(node.span())
                && matches!(node.payload(), Expression::Name)
                && reference.source_unit() == inputs.source_unit
                && matches!(reference.target(), UnitReferenceTarget::Symbol(actual) if *actual == expected)
                && typed.expression_type(self.id(expr)) == Some(template)
                && typed.expression_category(self.id(expr)) == Some(ExpressionCategory::Place))
                .then_some(())
        };
        check_root(*condition, flag, boolean)?;
        check_root(yes, left, generic)?;
        check_root(no, right, generic)?;

        let expressions = [
            (control, true),
            (*condition, true),
            (early, false),
            (yes, true),
            (tail, false),
            (no, true),
        ];
        let statements = [body, *guard_stmt, *then_branch, *return_stmt, *tail_stmt];
        if expressions.iter().enumerate().any(|(ordinal, (expr, _))| {
            expressions[..ordinal]
                .iter()
                .any(|(prior, _)| prior == expr)
        }) || statements
            .iter()
            .enumerate()
            .any(|(ordinal, stmt)| statements[..ordinal].contains(stmt))
        {
            return None;
        }
        for statement in statements {
            let id = UnitStatementId::new(inputs.source_unit, statement);
            if [
                UnitConditionalOwnerEdge::LoopEntry(id),
                UnitConditionalOwnerEdge::LoopBackedge(id),
                UnitConditionalOwnerEdge::LoopExit(id),
            ]
            .into_iter()
            .any(|edge| !conditional.edge(edge).is_empty())
            {
                return None;
            }
        }
        // All potential custody edges in this exact closed body are absent.
        // Do not scan conditional.symbols() for each specialization: hidden
        // slots are created from the exact edge/point facts, not that roster.
        for (expr, _) in expressions {
            let id = self.id(expr);
            if index.r06_projection_present(typed, id)
                || !conditional
                    .edge(UnitConditionalOwnerEdge::Jump(id))
                    .is_empty()
                || (0..2).any(|branch| {
                    !conditional
                        .edge(UnitConditionalOwnerEdge::Branch {
                            control: id,
                            branch,
                        })
                        .is_empty()
                })
            {
                return None;
            }
        }
        let rows = index.candidates(inputs.names, inputs.source_unit, scope, drops)?;
        let [_, _] = rows.as_slice() else { return None };
        let points = [
            UnitDropPoint::ControlTransfer(self.id(early)),
            UnitDropPoint::ControlTransfer(self.id(tail)),
        ];
        let local_names = inputs
            .names
            .names()
            .source_units()
            .get(inputs.source_unit.index())?;
        for (point, opposite) in points.into_iter().zip([right, left]) {
            let [row] = index.emission_rows(point, drops) else {
                return None;
            };
            if !rows.contains(row) {
                return None;
            }
            let drop = drops.get(*row)?;
            let origin = local_names
                .resolution()
                .symbols()
                .get(opposite.symbol().index())?
                .span();
            if drop.target() != UnitDropTarget::Named(opposite)
                || drop.point() != point
                || drop.value_origin() != origin
                || drop.is_conditional_temporary()
                || [flag, left, right]
                    .into_iter()
                    .any(|root| conditional.drops_at(point, root))
            {
                return None;
            }
        }
        self.tm_x01_closed_points(scope, item, &statements, &expressions, &points)?;
        Some([control, *condition, early, yes, tail, no])
    }
}
