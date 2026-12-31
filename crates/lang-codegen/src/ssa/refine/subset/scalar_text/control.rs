//! Conservative condition outcomes, short-circuit structure, and loop-destructuring routing.
use std::collections::BTreeSet;

use lang_frontend::{
    ast::{ExpressionId, StatementId},
    name_resolution::UnitSymbolId,
    ownership_checking::UnitShortCircuitRhs,
    parser::{BinaryOperator, Expression, Item, PrefixOperator, Statement},
    source::Span,
    type_checking::{
        BuiltinType, ParameterMode, UnitCallTarget, UnitExpressionId, UnitStatementId, UnitTypeKind,
    },
};

use super::super::{Checker, RefineInputs, accepts_with_loop_route};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::ssa::refine::subset) enum LoopRoute {
    Existing,
    Candidate,
    Verified,
}

pub(in crate::ssa::refine) fn accepts(inputs: &RefineInputs<'_>) -> bool {
    let (accepted, retry) = accepts_with_loop_route(
        inputs,
        LoopRoute::Existing,
        #[cfg(test)]
        None,
    );
    accepted
        || retry
            && has_loop_route_candidate(inputs)
            && accepts_with_loop_route(
                inputs,
                LoopRoute::Candidate,
                #[cfg(test)]
                None,
            )
            .0
}

// Span membership only avoids a retry on unrelated files. The retry itself must
// see the descriptor through this callable's normal reachable-body traversal.
fn has_loop_route_candidate(inputs: &RefineInputs<'_>) -> bool {
    let Some(scope) = inputs.scope_span() else {
        return false;
    };
    let inside = |span: Span| {
        span.source_id() == scope.source_id()
            && scope.start() <= span.start()
            && span.end() <= scope.end()
    };
    inputs.typed.destructurings().iter().any(|descriptor| {
        let statement = descriptor.statement();
        descriptor.is_reachable()
            && statement.source_unit() == inputs.source_unit
            && inputs
                .parsed
                .ast()
                .statements()
                .get(statement.statement())
                .is_ok_and(|node| inside(node.span()))
    }) || inputs
        .parsed
        .ast()
        .expressions()
        .iter()
        .any(|(_, node)| matches!(node.payload(), Expression::When { .. }) && inside(node.span()))
}

impl Checker<'_, '_> {
    /// A narrow linear trigger for a direct Boolean call whose only argument
    /// returns an Int from the current callable. Its ordinary typed/ownership
    /// frontier proves that neither if edge nor a following statement runs.
    /// The normal Checker still validates the evaluated prefix and all drops.
    pub(super) fn linear_scalar_returning_if(&self, expression: ExpressionId) -> bool {
        let ast = self.inputs.parsed.ast();
        let id = self.id(expression);
        let Ok(node) = ast.expressions().get(expression) else {
            return false;
        };
        let Expression::If {
            condition,
            else_branch: None,
            ..
        } = node.payload()
        else {
            return false;
        };
        let condition_id = self.id(*condition);
        let typed = self.inputs.typed;
        let owned = self.inputs.owned;
        if self.inputs.constant_owned.is_some()
            || !self
                .expression_type(expression)
                .is_some_and(|ty| self.unit(ty))
            || typed.expression_falls_through(id) != Some(false)
            || self.condition_outcomes(*condition) != (false, false)
            || typed.expression_falls_through(condition_id) != Some(false)
            || !owned.call_site_was_entered(condition_id)
            || owned.call_may_dispatch(condition_id) != Some(false)
            || self
                .inputs
                .source_plan
                .call_site(self.inputs.source_token, condition_id)
                .is_none_or(|site| site.dispatch_key().is_some())
        {
            return false;
        }
        let Some(call) = typed.call(condition_id) else {
            return false;
        };
        let Ok(condition_node) = ast.expressions().get(*condition) else {
            return false;
        };
        let Expression::Call { arguments, .. } = condition_node.payload() else {
            return false;
        };
        let ([argument], [mapping]) = (arguments.as_slice(), call.arguments()) else {
            return false;
        };
        if !matches!(call.target(), UnitCallTarget::Declaration(_))
            || call.receiver().is_some()
            || call.borrow_return().is_some()
            || call.aborts()
            || !call.instance().type_arguments().is_empty()
            || self.kind(self.c(call.return_type()))
                != Some(&UnitTypeKind::Builtin(BuiltinType::Boolean))
            || mapping.argument_index() != 0
            || mapping.parameter_index() != 0
            || mapping.mode() != ParameterMode::Borrow
            || mapping.crosses_thread()
            || self.kind(self.c(mapping.parameter_type()))
                != Some(&UnitTypeKind::Builtin(BuiltinType::Int))
        {
            return false;
        }
        let argument_id = self.id(argument.value);
        let Ok(argument) = ast.expressions().get(argument.value) else {
            return false;
        };
        let Expression::Return {
            value: Some(value), ..
        } = argument.payload()
        else {
            return false;
        };
        let value_id = self.id(*value);
        typed.expression_falls_through(argument_id) == Some(false)
            && !owned.call_argument_completed(argument_id)
            && typed.expression_falls_through(value_id) == Some(true)
            && self.expression_type(*value) == Some(self.inputs.return_type)
            && self.kind(self.inputs.return_type) == Some(&UnitTypeKind::Builtin(BuiltinType::Int))
            && self.linear_scalar_expression(*condition)
    }

    pub(in crate::ssa::refine::subset) fn check_while(
        &mut self,
        condition: ExpressionId,
        body: StatementId,
        span: Span,
    ) -> bool {
        let invalidated = self.strip_reassigned_loop_views(span, true);
        let saved = self.view_symbols.clone();
        let ok = self.condition(condition, true)
            && (!self.condition_outcomes(condition).0 || self.loop_body(body));
        self.view_symbols = saved;
        if ok && invalidated {
            self.loop_route = LoopRoute::Verified;
        }
        ok
    }

    /// Mirrors the builder: `!`, groups, `&&`, `||` and null comparisons are branch form
    /// (their own drop points are never emitted); other conditions are plain values.
    /// `views`: a MoveOnly null comparison may open a proof view only directly in an
    /// `if`/`while` condition (through groups and `&&`), on its true edge.
    pub(in crate::ssa::refine::subset) fn condition(
        &mut self,
        expression: ExpressionId,
        views: bool,
    ) -> bool {
        let Some([_, when_true]) = self.condition_proofs(expression, [false, views]) else {
            return false;
        };
        if views {
            self.view_symbols.extend(when_true);
        }
        true
    }

    pub(in crate::ssa::refine::subset) fn if_condition_proofs(
        &mut self,
        condition: ExpressionId,
    ) -> Option<[BTreeSet<UnitSymbolId>; 2]> {
        // 直接写 `s == null` 时假边由 `note_else_view` 按用途登记；`||` 链在此登记。
        let root = self.ungrouped(condition);
        let chain = self
            .inputs
            .parsed
            .ast()
            .expressions()
            .get(root)
            .is_ok_and(|node| {
                matches!(
                    node.payload(),
                    Expression::Binary {
                        operator: BinaryOperator::LogicalOr,
                        ..
                    }
                )
            });
        let mut proofs = self.condition_proofs(condition, [chain, true])?;
        if let Some((symbol, edge)) = self.inputs.negated_rc_null_test(condition)
            && matches!(
                self.parameter_mode(symbol),
                None | Some(ParameterMode::Value)
            )
        {
            proofs[usize::from(edge)].insert(symbol);
        }
        Some(proofs)
    }

    pub(in crate::ssa::refine::subset) fn condition_proofs(
        &mut self,
        expression: ExpressionId,
        views: [bool; 2],
    ) -> Option<[BTreeSet<UnitSymbolId>; 2]> {
        let node = self
            .inputs
            .parsed
            .ast()
            .expressions()
            .get(expression)
            .ok()?;
        let id = self.id(expression);
        let boolean = self.expression_type(expression).is_some_and(|ty| {
            matches!(
                self.kind(ty),
                Some(UnitTypeKind::Builtin(BuiltinType::Boolean))
            )
        });
        let mut result = [BTreeSet::new(), BTreeSet::new()];
        if let Some((fact, statement)) = self.inputs.typed.map_value_presence(id) {
            use lang_frontend::ownership_checking::MapIterationComponent;
            let descriptor = self.inputs.typed.map_iteration(statement)?;
            let plan = self.inputs.owned.map_iteration(statement)?;
            let value = plan.loan(MapIterationComponent::Value);
            if !boolean
                || !self.known.contains(&fact.symbol())
                || !self.for_borrowed.contains(&fact.symbol())
                || plan.descriptor() != descriptor
                || descriptor.value_binding() != fact.symbol()
                || descriptor.value_type() != fact.nullable_type()
                || value.statement() != statement
                || value.source() != descriptor.source()
                || value.binding() != fact.symbol()
                || Some(value.origin()) != plan.source()
            {
                return None;
            }
            self.branch_form.insert(id);
            self.note_nullable(self.c(fact.nullable_type()));
            return Some(result);
        }
        if let Some(fact) = self.inputs.typed.null_comparison(id) {
            self.branch_form.insert(id);
            if !boolean || !self.known.contains(&fact.symbol()) {
                return None;
            }
            let nullable = self.c(fact.nullable_type());
            self.note_nullable(nullable);
            if let Some(UnitTypeKind::Nullable(inner)) = self.kind(nullable)
                && self.for_borrowed.contains(&fact.symbol())
                && self
                    .inputs
                    .lexical_recursive_null_test(id, fact.symbol(), *inner)
            {
                result[1].insert(fact.symbol());
                return Some(result);
            }
            if let Some(supported) = self.borrowed_nullable_presence(fact.symbol(), nullable) {
                if matches!(self.kind(nullable), Some(UnitTypeKind::Nullable(inner))
                    if self.string(*inner) || self.rc_payload(*inner).is_some()
                        || self.inputs.borrowed_nullable_class_inner(fact.symbol()) == Some(*inner)
                        || self.inputs.borrowed_nullable_inline_inner(fact.symbol()) == Some(*inner))
                {
                    result[usize::from(fact.non_null_when_true())].insert(fact.symbol());
                }
                return supported.then_some(result);
            }
            let inner_ok = match self.kind(nullable) {
                Some(UnitTypeKind::Nullable(inner))
                    if self.nothing(*inner)
                        || self.unit(*inner)
                        || self.nullable_scalar_inner(*inner)
                        || self.enum_type(*inner)
                        || self.range_type(*inner)
                        || self.value_class(*inner) =>
                {
                    true
                }
                Some(UnitTypeKind::Nullable(inner)) if self.view_inner(*inner) => {
                    let edge = usize::from(fact.non_null_when_true());
                    if views[edge] {
                        result[edge].insert(fact.symbol());
                    }
                    true
                }
                _ => false,
            };
            return inner_ok.then_some(result);
        }
        match node.payload().clone() {
            Expression::Group { expression: inner } => {
                self.branch_form.insert(id);
                (boolean && self.plain(expression)).then_some(())?;
                self.condition_proofs(inner, views)
            }
            Expression::Prefix {
                operator: PrefixOperator::Not,
                operand: inner,
                ..
            } => {
                self.branch_form.insert(id);
                (boolean && self.plain(expression)).then_some(())?;
                let [when_false, when_true] = self.condition_proofs(inner, [false; 2])?;
                Some([when_true, when_false])
            }
            Expression::Binary {
                left,
                operator: operator @ (BinaryOperator::LogicalAnd | BinaryOperator::LogicalOr),
                right,
                ..
            } => {
                self.branch_form.insert(id);
                (boolean && self.plain(expression)).then_some(())?;
                let and = operator == BinaryOperator::LogicalAnd;
                let gate = usize::from(and);
                // 自有所有者的非空证明只沿进入右侧的那条边成立；右侧总能使用它，
                // 是否带出整个条件由外层决定。
                let mut left_views = [false; 2];
                left_views[gate] = true;
                let mut right_views = [false; 2];
                right_views[gate] = views[gate];
                let saved = self.view_symbols.clone();
                let mut left_proofs = self.condition_proofs(left, left_views)?;
                let (left_true, left_false) = self.condition_outcomes(left);
                let bypass_possible = if and { left_false } else { left_true };
                let bypass = usize::from(!and);
                if self.logical_reaches_rhs(id, left, operator) {
                    let added = left_proofs[gate]
                        .difference(&self.view_symbols)
                        .copied()
                        .collect::<Vec<_>>();
                    self.view_symbols.extend(added.iter().copied());
                    let mut right_proofs = self.condition_proofs(right, right_views)?;
                    let (right_true, right_false) = self.condition_outcomes(right);
                    // 右侧移走或改写所有者后证明失效；外层不接收时在右侧结束处归还。
                    left_proofs[gate].retain(|&symbol| {
                        !self.owned_proof(symbol)
                            || views[gate] && self.view_symbols.contains(&symbol)
                    });
                    for (outcome, reachable) in [right_false, right_true].into_iter().enumerate() {
                        if reachable {
                            right_proofs[outcome].extend(left_proofs[gate].iter().copied());
                            if outcome == bypass && bypass_possible {
                                right_proofs[outcome]
                                    .retain(|symbol| left_proofs[bypass].contains(symbol));
                            }
                        } else if outcome == bypass && bypass_possible {
                            right_proofs[outcome].clone_from(&left_proofs[bypass]);
                        }
                    }
                    result = right_proofs;
                    for symbol in added {
                        self.view_symbols.remove(&symbol);
                    }
                } else {
                    result[bypass].clone_from(&left_proofs[bypass]);
                }
                if !(and && views[gate]) {
                    self.view_symbols = saved;
                }
                Some(result)
            }
            _ => self.expression(expression).then_some(result),
        }
    }

    /// 证明来自自有局部或 `own` 形参，而不是调用方保活的借用。
    /// 可以整体移走的自有绑定；根槽绑定（ADR-0036）移走时归还槽。
    pub(in crate::ssa::refine::subset) fn owned_proof(&self, symbol: UnitSymbolId) -> bool {
        !self.for_borrowed.contains(&symbol)
            && (matches!(
                self.parameter_mode(symbol),
                None | Some(ParameterMode::Value)
            ) || self.inputs.lives_in_slot(symbol))
    }

    /// 判空后可以取出载荷就地改写再放回：自有绑定，或经独占借用访问的 `inout` 形参。
    pub(in crate::ssa::refine::subset) fn writable_proof(&self, symbol: UnitSymbolId) -> bool {
        self.owned_proof(symbol) || self.inputs.lends_exclusive_storage(symbol)
    }

    pub(in crate::ssa::refine::subset) fn note_else_view(&mut self, condition: ExpressionId) {
        let root = self.ungrouped(condition);
        let id = self.id(root);
        if let Some(fact) = self.inputs.typed.null_comparison(id)
            && !fact.non_null_when_true()
            && self.known.contains(&fact.symbol())
            && let Some(UnitTypeKind::Nullable(inner)) = self.kind(self.c(fact.nullable_type()))
            && (self.parameter_mode(fact.symbol()) != Some(ParameterMode::Borrow)
                || self.string(*inner)
                || self.rc_payload(*inner).is_some()
                || self.inputs.borrowed_nullable_class_inner(fact.symbol()) == Some(*inner)
                || self.inputs.borrowed_nullable_inline_inner(fact.symbol()) == Some(*inner))
            && self.view_inner(*inner)
            && (self.scope_requires_refine()
                || self.map_kv(*inner).is_some()
                || self.is_map_remove_symbol(fact.symbol())
                || self
                    .inputs
                    .typed
                    .non_null_uses()
                    .iter()
                    .any(|use_fact| use_fact.symbol() == fact.symbol())
                || self.inputs.owned.loans().iter().any(|loan| {
                    matches!(
                        loan.target(),
                        lang_frontend::ownership_checking::UnitLoanTarget::Place(place)
                            if place.is_root() && place.root() == fact.symbol()
                    )
                }))
        {
            self.view_symbols.insert(fact.symbol());
        }
    }

    pub(in crate::ssa::refine::subset) fn note_continuing_if_views(
        &mut self,
        span: Span,
        [(then_continues, then_views), (else_continues, else_views)]: [(bool, &BTreeSet<UnitSymbolId>);
            2],
    ) {
        let candidates = if then_continues {
            then_views
        } else {
            else_views
        };
        for &symbol in candidates {
            if (then_continues || else_continues)
                && (!else_continues || else_views.contains(&symbol))
                && (match self.parameter_mode(symbol) {
                    Some(ParameterMode::Borrow | ParameterMode::Inout) => self
                        .inputs
                        .nullable_handle_narrowing_used_after(symbol, span),
                    None | Some(ParameterMode::Value) if then_continues != else_continues => {
                        self.inputs.owned_narrowing_used_after(symbol, span)
                    }
                    _ => false,
                })
            {
                self.view_symbols.insert(symbol);
            }
        }
    }

    fn expression_may_continue(&self, expression: ExpressionId) -> bool {
        if self
            .inputs
            .typed
            .constructor_return_operand(self.id(expression))
            .is_some()
        {
            return false;
        }
        self.inputs
            .typed
            .expression_falls_through(self.id(expression))
            != Some(false)
    }

    /// A Boolean leaf may take either normal edge unless the frontend proved it exits.
    pub(in crate::ssa::refine::subset) fn condition_outcomes(
        &self,
        expression: ExpressionId,
    ) -> (bool, bool) {
        let expression = self.id(expression);
        if self.inputs.constant_owned.is_some() {
            self.inputs.typed.structural_boolean_outcomes(expression)
        } else {
            self.inputs.typed.ordinary_boolean_outcomes(expression)
        }
    }

    pub(in crate::ssa::refine::subset) fn logical_reaches_rhs(
        &self,
        control: UnitExpressionId,
        left: ExpressionId,
        operator: BinaryOperator,
    ) -> bool {
        if self
            .inputs
            .constant_owned
            .and_then(|owned| owned.short_circuit_at(control))
            .is_some_and(|plan| plan.rhs() == UnitShortCircuitRhs::Never)
        {
            return false;
        }
        if self.inputs.constant_owned.is_none() && self.inputs.typed.ordinary_rhs_bypassed(control)
        {
            return false;
        }
        let (yes, no) = self.condition_outcomes(left);
        if operator == BinaryOperator::LogicalAnd {
            yes
        } else {
            no
        }
    }

    pub(in crate::ssa::refine::subset) fn statement_may_continue(
        &self,
        statement: StatementId,
    ) -> bool {
        if self.inputs.statement_falls_through(statement) == Some(false) {
            return false;
        }
        let Ok(node) = self.inputs.parsed.ast().statements().get(statement) else {
            return true;
        };
        match node.payload() {
            Statement::Block { elements }
            | Statement::ControlBody { elements }
            | Statement::LambdaBody { elements } => elements
                .iter()
                .all(|&element| self.statement_may_continue(element)),
            Statement::While {
                condition, body, ..
            } if self.inputs.typed.constructor_while_returns(
                UnitStatementId::new(self.inputs.source_unit, statement),
                self.id(*condition),
                UnitStatementId::new(self.inputs.source_unit, *body),
                self.inputs.scope_span(),
            ) =>
            {
                false
            }
            Statement::Loop { .. } | Statement::While { .. } => {
                self.inputs
                    .typed
                    .loop_falls_through(UnitStatementId::new(self.inputs.source_unit, statement))
                    != Some(false)
            }
            Statement::LocalVariable { declaration } => {
                let Ok(item) = self.inputs.parsed.ast().items().get(*declaration) else {
                    return true;
                };
                match item.payload() {
                    Item::Variable { initializer, .. } => {
                        self.expression_may_continue(*initializer)
                    }
                    _ => true,
                }
            }
            Statement::Expression { expression } => {
                if self
                    .expression_type(*expression)
                    .is_some_and(|ty| self.nothing(ty))
                {
                    return false;
                }
                if let Ok(node) = self.inputs.parsed.ast().expressions().get(*expression)
                    && let Expression::If {
                        condition,
                        then_branch,
                        else_branch,
                        ..
                    } = node.payload()
                {
                    let (yes, no) = self.condition_outcomes(*condition);
                    return (yes && self.statement_may_continue(*then_branch))
                        || (no
                            && else_branch
                                .is_none_or(|branch| self.statement_may_continue(branch)));
                }
                self.expression_may_continue(*expression)
            }
            _ => true,
        }
    }
}
