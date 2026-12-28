//! SPEC-1492: source shape shared by subset and emitter, from the sealed plan.
use super::*;
use crate::ssa::lowering_support::callable_instances::{CallableKey, CallableToken};
use lang_frontend::{
    name_resolution::SymbolKind,
    ownership_checking::{
        ClosureCaptureEffect, ClosureCaptureMode, LoanKind, UnitRetainedMapChoiceReceipt,
    },
    parser::{Item, NameMarker, PrefixOperator, Statement, VariableKind},
    type_checking::{BuiltinType, IntrinsicTypeConstructor, UnitCallableTarget, UnitTypeKind},
};

pub(in crate::ssa::refine) fn retained_map_shape(
    inputs: &RefineInputs<'_>,
    scope: UnitStatementId,
    elements: &[StatementId],
    receipt: &UnitRetainedMapChoiceReceipt,
    tokens: [CallableToken; 2],
) -> Option<(ExpressionId, [StatementId; 2])> {
    let unit = inputs.source_unit;
    let (caller, actual_scope) = receipt.scope();
    let ((selector, flag), (split_stmt, split, selected)) = receipt.selection();
    if actual_scope != scope
        || scope.source_unit() != unit
        || inputs.owned.retained_map_choice(scope) != Some(receipt)
        || !inputs.substitutions.is_empty()
        || inputs.constant_owned.is_some()
        || inputs.receiver.is_some()
        || inputs.drop_index.is_none()
        || !receipt.ordered_statements().eq(elements
            .iter()
            .copied()
            .map(|id| UnitStatementId::new(unit, id)))
        || inputs.source_plan.source(inputs.source_token)?.target()
            != UnitCallableTarget::Declaration(caller)
        || !local(inputs, split_stmt, selected, split)
        || name(inputs, selector) != Some(flag)
        || tokens[0] == tokens[1]
    {
        return None;
    }
    let ast = inputs.parsed.ast();
    let typed = inputs.typed;
    let int = typed.types().builtin(BuiltinType::Int)?;
    let text = typed.types().builtin(BuiltinType::String)?;
    let boolean = typed.types().builtin(BuiltinType::Boolean)?;
    if !matches!(typed.types().get(typed.symbol_type(receipt.receiver())?), Some(UnitTypeKind::Intrinsic { constructor: IntrinsicTypeConstructor::Map, arguments }) if arguments.as_slice()==[int,text])
        || typed.symbol_type(flag) != Some(boolean)
        || !inputs.parameters.contains(&receipt.receiver())
    {
        return None;
    }
    let (condition, arms) = alias_if(ast.expressions().get(split.expression()).ok()?.payload())?;
    if selector != UnitExpressionId::new(unit, condition) {
        return None;
    }
    let roots = receipt.roots().each_ref().map(|root| root.identities().0);
    let holders = receipt
        .holders()
        .each_ref()
        .map(|holder| holder.identities().1);
    if roots[0] == roots[1] || holders[0] == holders[1] || holders.contains(&selected) {
        return None;
    }
    for (index, holder) in receipt.holders().iter().enumerate() {
        let (statement, symbol, formation, root, _, arm) = holder.identities();
        let instance = inputs.callables.get(&formation)?;
        if !roots.contains(&root)
            || typed.symbol_type(root) != Some(text)
            || !inputs.parameters.contains(&root)
            || !local(inputs, statement, symbol, formation)
            || arm != UnitExpressionId::new(unit, single_statement_expression(inputs, arms[index])?)
            || name(inputs, arm) != Some(symbol)
            || formation.source_unit() != unit
            || !matches!(
                ast.expressions()
                    .get(formation.expression())
                    .ok()?
                    .payload(),
                Expression::Lambda {
                    move_span: None,
                    ..
                }
            )
            || !matches!(inputs.source_plan.callable(tokens[index]), Some(CallableKey::Lambda { owner, expression }) if *owner == inputs.source_token && *expression == formation)
            || !matches!(instance.captures.as_slice(), [capture] if
                capture.symbol == root && capture.mode == ClosureCaptureMode::Shared &&
                capture.effect == ClosureCaptureEffect::Borrow &&
                capture.borrow_kind == Some(LoanKind::Shared) && capture.captured_view.is_none())
        {
            return None;
        }
    }
    if receipt.holders()[0].identities().3 == receipt.holders()[1].identities().3 {
        return None;
    }
    for (index, site) in receipt.sites().iter().enumerate() {
        let (statement, call) = site.call();
        let [receiver, key, action] = site.operands();
        let (result, (guard, decision, negated), output) = site.continuation();
        let descriptor = typed.map_with_value(call)?;
        if inputs.owned.retained_map_choice_at(call) != Some(receipt)
            || descriptor.expression() != call
            || [descriptor.receiver(), descriptor.key(), descriptor.action()] != site.operands()
            || descriptor.key_type() != int
            || descriptor.value_type() != text
            || typed.symbol_type(result) != Some(boolean)
            || typed.expression_type(call) != Some(boolean)
            || typed.expression_falls_through(call) != Some(true)
            || site
                .operands()
                .iter()
                .any(|id| typed.expression_falls_through(*id) != Some(true))
            || !local(inputs, statement, result, call)
            || name(inputs, receiver) != Some(receipt.receiver())
            || name(inputs, action) != Some(selected)
            || key.source_unit() != unit
            || inputs
                .sources
                .slice(ast.expressions().get(key.expression()).ok()?.span())
                .ok()
                != Some(["0", "1", "2"][index])
            || negated != (index == 1)
            || guard.source_unit() != unit
            || decision.source_unit() != unit
            || output.source_unit() != unit
        {
            return None;
        }
        let outer = statement_expression(inputs, guard.statement())?;
        let Expression::If {
            condition,
            then_branch,
            else_branch: None,
            ..
        } = ast.expressions().get(outer).ok()?.payload()
        else {
            return None;
        };
        if decision != UnitExpressionId::new(unit, *condition)
            || output
                != UnitExpressionId::new(unit, single_statement_expression(inputs, *then_branch)?)
        {
            return None;
        }
        let operand = if negated {
            let Expression::Prefix {
                operator: PrefixOperator::Not,
                operand,
                ..
            } = ast.expressions().get(*condition).ok()?.payload()
            else {
                return None;
            };
            *operand
        } else {
            *condition
        };
        if name(inputs, UnitExpressionId::new(unit, operand)) != Some(result) {
            return None;
        }
        let print_arg = print_operand(inputs, output)?;
        if inputs
            .sources
            .slice(ast.expressions().get(print_arg).ok()?.span())
            .ok()
            != Some(["\"hit\"", "\"miss\"", "\"last\""][index])
        {
            return None;
        }
    }
    for root in receipt.roots() {
        let (symbol, statement, call, read) = root.identities();
        if statement.source_unit() != unit
            || call.source_unit() != unit
            || call
                != UnitExpressionId::new(unit, statement_expression(inputs, statement.statement())?)
            || read != UnitExpressionId::new(unit, print_operand(inputs, call)?)
            || name(inputs, read) != Some(symbol)
        {
            return None;
        }
    }
    Some((condition, arms))
}

fn local(
    inputs: &RefineInputs<'_>,
    statement: UnitStatementId,
    symbol: UnitSymbolId,
    expression: UnitExpressionId,
) -> bool {
    let unit = inputs.source_unit;
    if [
        statement.source_unit(),
        symbol.source_unit(),
        expression.source_unit(),
    ] != [unit; 3]
    {
        return false;
    }
    let ast = inputs.parsed.ast();
    let Ok(node) = ast.statements().get(statement.statement()) else {
        return false;
    };
    let Statement::LocalVariable { declaration } = node.payload() else {
        return false;
    };
    let Ok(node) = ast.items().get(*declaration) else {
        return false;
    };
    let Item::Variable {
        kind: VariableKind::Val,
        initializer,
        name: NameMarker::Present(name),
        ..
    } = node.payload()
    else {
        return false;
    };
    if *initializer != expression.expression() {
        return false;
    }
    inputs
        .names
        .names()
        .source_units()
        .get(unit.index())
        .and_then(|source| source.resolution().symbols().get(symbol.symbol().index()))
        .is_some_and(|symbol| symbol.kind() == SymbolKind::Variable && symbol.span() == *name)
}

fn name(inputs: &RefineInputs<'_>, id: UnitExpressionId) -> Option<UnitSymbolId> {
    if id.source_unit() != inputs.source_unit {
        return None;
    }
    let node = inputs
        .parsed
        .ast()
        .expressions()
        .get(id.expression())
        .ok()?;
    if !matches!(node.payload(), Expression::Name) {
        return None;
    }
    inputs
        .references
        .get(&(node.span().start(), node.span().end()))
        .copied()
}

fn statement_expression(inputs: &RefineInputs<'_>, statement: StatementId) -> Option<ExpressionId> {
    let node = inputs.parsed.ast().statements().get(statement).ok()?;
    let Statement::Expression { expression } = node.payload() else {
        return None;
    };
    Some(*expression)
}

fn single_statement_expression(
    inputs: &RefineInputs<'_>,
    mut statement: StatementId,
) -> Option<ExpressionId> {
    loop {
        match inputs
            .parsed
            .ast()
            .statements()
            .get(statement)
            .ok()?
            .payload()
        {
            Statement::Expression { expression } => return Some(*expression),
            Statement::Block { elements } | Statement::ControlBody { elements } => {
                let [single] = elements.as_slice() else {
                    return None;
                };
                statement = *single;
            }
            _ => return None,
        }
    }
}

fn print_operand(inputs: &RefineInputs<'_>, call: UnitExpressionId) -> Option<ExpressionId> {
    let node = inputs
        .parsed
        .ast()
        .expressions()
        .get(call.expression())
        .ok()?;
    let Expression::Call { arguments, .. } = node.payload() else {
        return None;
    };
    let [argument] = arguments.as_slice() else {
        return None;
    };
    if argument.mode_marker.is_some() || argument.named_prefix.is_some() {
        return None;
    }
    Some(argument.value)
}
