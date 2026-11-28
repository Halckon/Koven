//! Resolve the exact diagnosed source function; no fixture or probe policy.
use super::*;
use crate::{
    ownership_checking::ClosureCaptureMode,
    parser::{FunctionForm, VariableKind},
    type_checking::{UnitItemId, UnitStatementId},
};
pub(in crate::ownership_checking::compilation_unit::dataflow) fn recognize(
    checker: &Checker<'_>,
    site: UnitItemId,
) -> Option<Watch> {
    let [diagnostic] = checker.diagnostics.as_slice() else {
        return None;
    };
    if diagnostic.code().to_string() != "L0164"
        || !checker.checker_deferred.is_empty()
        || !checker.typed.has_valid_type_facts()
    {
        return None;
    }
    let source = checker.source_unit;
    let ast = checker.parsed.ast();
    let stmt = |id| ast.statements().get(id).ok().map(|node| node.payload());
    let expr = |id| ast.expressions().get(id).ok().map(|node| node.payload());
    let unit = |id| UnitExpressionId::new(source, id);
    let block = |id| match stmt(id)? {
        Statement::Block { elements } | Statement::ControlBody { elements } => {
            Some(elements.as_slice())
        }
        _ => None,
    };
    let variable = |id, expect| {
        let Statement::LocalVariable { declaration } = stmt(id)? else {
            return None;
        };
        let Item::Variable {
            name,
            kind,
            initializer,
            ..
        } = ast.items().get(*declaration).ok()?.payload()
        else {
            return None;
        };
        (*kind == expect).then_some((*checker.marker_symbol(*name)?, *initializer))
    };
    let Item::Function {
        form: FunctionForm::ImplicitUnitBlock(scope),
        ..
    } = ast.items().get(site.item()).ok()?.payload()
    else {
        return None;
    };
    let [initial, provider, tail] = block(*scope)? else {
        return None;
    };
    let (holder, initial) = variable(*initial, VariableKind::Var)?;
    let (_, terminal) = variable(*tail, VariableKind::Val)?;
    let provider = *provider;
    let (provider, outer) = if let Statement::Expression {
        expression: control,
    } = stmt(provider)?
    {
        let Expression::If {
            condition,
            then_branch,
            else_branch: None,
            ..
        } = expr(*control)?
        else {
            return None;
        };
        let [entered] = block(*then_branch)? else {
            return None;
        };
        let condition_node = ast.expressions().get(*condition).ok()?;
        if !matches!(condition_node.payload(), Expression::Name)
            || checker.ordinary_condition_outcomes(*condition) != (true, true)
            || checker.typed.expression_type(unit(*condition))
                != checker
                    .typed
                    .types()
                    .builtin(crate::type_checking::BuiltinType::Boolean)
        {
            return None;
        }
        let flag = checker.reference_symbol(condition_node.span())?;
        (
            *entered,
            Some(super::super::skipped_direct::Outer {
                statement: provider,
                control: unit(*control),
                condition: unit(*condition),
                flag,
            }),
        )
    } else {
        (provider, None)
    };
    let Statement::For { body, .. } = stmt(provider)? else {
        return None;
    };
    let (update, completion) = match block(*body)? {
        [update] => (*update, Completion::Fallthrough),
        [update, jump_stmt] if outer.is_none() => {
            let Statement::Expression { expression: jump } = stmt(*jump_stmt)? else {
                return None;
            };
            let completion = match expr(*jump)? {
                Expression::Continue { .. } => Completion::Continue(unit(*jump)),
                Expression::Break { .. } => Completion::Break(unit(*jump)),
                _ => return None,
            };
            (*update, completion)
        }
        _ => return None,
    };
    let Statement::Expression { expression: assign } = stmt(update)? else {
        return None;
    };
    let Expression::Assignment { value, .. } = expr(*assign)? else {
        return None;
    };
    let Expression::Group { expression: fresh } = expr(*value)? else {
        return None;
    };
    let capture = |formation| {
        let mut rows = checker.captures_of(formation);
        let row = rows.next()?;
        (rows.next().is_none() && row.mode() == ClosureCaptureMode::Shared).then_some(row)
    };
    let [first, next] = [capture(initial)?, capture(*fresh)?];
    let [
        UnitClosureCaptureSource::Symbol(xs),
        UnitClosureCaptureSource::Symbol(ys),
    ] = [first.source(), next.source()]
    else {
        return None;
    };
    if xs == ys || next.reference_span() != diagnostic.primary_span() {
        return None;
    }
    Some(Watch {
        outer,
        completion,
        site,
        obstruction: diagnostic.primary_span(),
        provider: UnitStatementId::new(source, provider),
        tail: *tail,
        terminal: unit(terminal),
        assignment: unit(*assign),
        holder,
        roots: [xs, ys],
        formations: [unit(initial), unit(*fresh)],
        commits: Vec::new(),
        result: None,
    })
}
