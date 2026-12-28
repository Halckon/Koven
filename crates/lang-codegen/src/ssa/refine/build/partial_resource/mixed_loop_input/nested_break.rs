//! Independent typed/source intake of the actual inner Break receipt.
use super::*;
use lang_frontend::{
    ownership_checking::{MixedLoopNestedBreak, MixedLoopPlan},
    parser::{BinaryOperator, LiteralKind, StringPart},
};

#[derive(Clone, Copy)]
pub(in super::super) struct NestedBreak {
    pub(in super::super) statement: UnitStatementId,
    pub(in super::super) condition: UnitExpressionId,
    pub(in super::super) body: UnitStatementId,
    pub(in super::super) jump: UnitExpressionId,
    pub(in super::super) counter: UnitSymbolId,
    pub(in super::super) condition_span: Span,
    pub(in super::super) bound_span: Span,
    pub(in super::super) bound: i128,
    pub(in super::super) output_span: Span,
    pub(in super::super) output_arg: UnitExpressionId,
    pub(in super::super) jump_span: Span,
}

impl NestedBreak {
    pub(super) fn checked(
        input: &RefineInputs<'_>,
        plan: &MixedLoopPlan,
        site: MixedLoopNestedBreak,
    ) -> Option<Self> {
        let (statement, condition, body) = site.loop_scope();
        let (output, jump) = site.body_sites();
        let counter = site.counter();
        let source = input.source_unit;
        if plan.transfer != MixedLoopTransfer::Continue
            || plan.invariant_outers().len() != 2
            || plan.retained_callback.is_some()
            || plan.ordered_peer.is_some()
            || plan.same_round_peers().is_some()
            || plan
                .invariant_outers()
                .iter()
                .any(|outer| outer.common_borrow().is_some())
            || ![statement, body]
                .into_iter()
                .all(|id| id.source_unit() == source)
            || ![condition, output, jump]
                .into_iter()
                .all(|id| id.source_unit() == source)
            || counter.source_unit() != source
        {
            return None;
        }
        let ast = input.parsed.ast();
        let outer_body = ast.statements().get(plan.loop_scope.2.statement()).ok()?;
        let Statement::Block { elements } = outer_body.payload() else {
            return None;
        };
        let position = elements
            .iter()
            .position(|&row| row == statement.statement())?;
        let next = ast.statements().get(*elements.get(position + 1)?).ok()?;
        if !matches!(next.payload(),Statement::Expression{expression} if *expression==plan.guard.0.expression())
        {
            return None;
        }
        let Statement::While {
            condition: actual_condition,
            body: actual_body,
            ..
        } = ast.statements().get(statement.statement()).ok()?.payload()
        else {
            return None;
        };
        if *actual_condition != condition.expression() || *actual_body != body.statement() {
            return None;
        }
        let Statement::Block { elements } = ast.statements().get(body.statement()).ok()?.payload()
        else {
            return None;
        };
        let [actual_output, actual_jump] = elements.as_slice() else {
            return None;
        };
        for (stmt, expression) in [(*actual_output, output), (*actual_jump, jump)] {
            if !matches!(ast.statements().get(stmt).ok()?.payload(),Statement::Expression{expression:actual} if *actual==expression.expression())
            {
                return None;
            }
        }
        let jump_node = ast.expressions().get(jump.expression()).ok()?;
        if !matches!(jump_node.payload(), Expression::Break { .. })
            || input.typed.expression_falls_through(jump) != Some(false)
        {
            return None;
        }
        let output_node = ast.expressions().get(output.expression()).ok()?;
        let Expression::Call { arguments, .. } = output_node.payload() else {
            return None;
        };
        let [argument] = arguments.as_slice() else {
            return None;
        };
        let descriptor = input.typed.call(output)?;
        if !descriptor.prints_line()
            || descriptor.aborts()
            || descriptor.receiver().is_some()
            || argument.named_prefix.is_some()
            || argument.mode_marker.is_some()
            || !matches!(ast.expressions().get(argument.value).ok()?.payload(),Expression::String{parts} if parts.iter().all(|part|matches!(part,StringPart::Text(_))))
        {
            return None;
        }
        let int = input.typed.types().builtin(BuiltinType::Int)?;
        let boolean = input.typed.types().builtin(BuiltinType::Boolean)?;
        let mut inner_bound = None;
        for (id, operator) in [
            (plan.loop_scope.1, BinaryOperator::Less),
            (condition, BinaryOperator::Less),
            (plan.guard.1, BinaryOperator::Equal),
        ] {
            let node = ast.expressions().get(id.expression()).ok()?;
            let Expression::Binary {
                operator: actual,
                left,
                right,
                ..
            } = node.payload()
            else {
                return None;
            };
            let left_node = ast.expressions().get(*left).ok()?;
            let right_node = ast.expressions().get(*right).ok()?;
            let left_id = UnitExpressionId::new(source, *left);
            let right_id = UnitExpressionId::new(source, *right);
            let Expression::Literal(LiteralKind::Integer(kind)) = right_node.payload() else {
                return None;
            };
            if *actual != operator
                || !matches!(left_node.payload(), Expression::Name)
                || input
                    .references
                    .get(&(left_node.span().start(), left_node.span().end()))
                    != Some(&counter)
                || input.typed.expression_type(id) != Some(boolean)
                || input.typed.expression_type(left_id) != Some(int)
                || input.typed.expression_type(right_id) != Some(int)
                || ![id, left_id, right_id]
                    .into_iter()
                    .all(|id| input.typed.expression_falls_through(id) == Some(true))
            {
                return None;
            }
            if id == condition {
                let text = input.sources.slice(right_node.span()).ok()?;
                let bound = lang_frontend::type_checking::integer_literal_magnitude(text, *kind)
                    .and_then(|n| i128::try_from(n).ok())?;
                inner_bound = Some((node.span(), right_node.span(), bound));
            }
        }
        let (condition_span, bound_span, bound) = inner_bound?;
        Some(Self {
            statement,
            condition,
            body,
            jump,
            counter,
            condition_span,
            bound_span,
            bound,
            output_span: output_node.span(),
            output_arg: UnitExpressionId::new(source, argument.value),
            jump_span: jump_node.span(),
        })
    }
}
