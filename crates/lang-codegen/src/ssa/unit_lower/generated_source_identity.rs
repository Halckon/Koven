//! Shared existing generated source authentication for route evidence only.
use crate::ssa::refine::{RefineBody, RefineInputs};
use lang_frontend::{
    ast::ItemId,
    parser::{Expression, FunctionBody, FunctionForm, Item, NameMarker},
    source::Span,
    type_checking::{UnitCallableTarget, UnitExpressionId},
};
#[cfg(feature = "project-route-observation-test-support")]
pub(super) mod project;

/// The actual lowering body can be the private worker source even when the
/// final generated function has the caller lambda as its authored Origin.
#[derive(Debug)]
pub(in crate::ssa::unit_lower) struct SourceEvidence {
    pub(in crate::ssa::unit_lower) owner: UnitCallableTarget,
    pub(in crate::ssa::unit_lower) owner_root: ItemId,
    pub(in crate::ssa::unit_lower) owner_item: ItemId,
    pub(in crate::ssa::unit_lower) owner_span: Span,
    pub(in crate::ssa::unit_lower) lambda: Option<(UnitExpressionId, Span)>,
}

pub(in crate::ssa::unit_lower) fn authenticate(
    inputs: &RefineInputs<'_>,
) -> Option<SourceEvidence> {
    let source = inputs.source_plan.source(inputs.source_token)?;
    if source.deinit_owner().is_some() || !inputs.function_ids.contains_key(source) {
        return None;
    }
    let owner = source.target();
    let signature = crate::ssa::unit_plan::unit_callable_signature(inputs.typed, owner)?;
    if signature.target() != owner || signature.name_span().source_id() != inputs.parsed.source_id()
    {
        return None;
    }
    let ast = inputs.parsed.ast();
    let owner_root = match owner {
        UnitCallableTarget::Declaration(id) => {
            let declaration = inputs
                .names
                .names()
                .index()
                .declarations()
                .get(id.index())?;
            if declaration.id() != id
                || declaration.source_unit() != inputs.source_unit
                || declaration.name_span() != signature.name_span()
            {
                return None;
            }
            declaration.root()
        }
        UnitCallableTarget::Symbol(symbol) => {
            if symbol.source_unit() != inputs.source_unit {
                return None;
            }
            let mut matching = ast.items().iter().filter_map(|(item,node)| {
                matches!(node.payload(),Item::Function { name: NameMarker::Present(span), .. } if *span==signature.name_span()).then_some(item)
            });
            let item = matching.next()?;
            if matching.next().is_some() {
                return None;
            }
            item
        }
    };
    // The validated declaration index preserves the authored root, including
    // private/modifier wrappers. Follow that exact AST chain, never a name search.
    let (owner_item, _, owner_span) =
        crate::ssa::unit_lower::unwrap_modified(inputs.parsed, owner_root).ok()?;
    let root_span = ast.items().get(owner_root).ok()?.span();
    if root_span.source_id() != inputs.parsed.source_id()
        || owner_span.source_id() != root_span.source_id()
        || root_span.start() > owner_span.start()
        || owner_span.end() > root_span.end()
    {
        return None;
    }
    let item = ast.items().get(owner_item).ok()?;
    let Item::Function {
        name: NameMarker::Present(name),
        form,
        ..
    } = item.payload()
    else {
        return None;
    };
    if *name != signature.name_span() {
        return None;
    }
    if owner_span != item.span() {
        return None;
    }
    let within = |span: Span| {
        span.source_id() == owner_span.source_id()
            && owner_span.start() <= span.start()
            && span.end() <= owner_span.end()
    };
    // A planned named function uses the exact authored declaration root as
    // its lowering span (including modifiers), while owner_span identifies
    // the unwrapped function. Only that resolved root is allowed outside
    // the owner item, and the actual body identity is still checked below.
    // Lambda lowering spans remain confined to their unwrapped owner.
    if !within(inputs.span)
        && (inputs.function_item != Some(owner_item) || inputs.span != root_span)
    {
        return None;
    }
    let lambda = match (&inputs.body, inputs.function_item) {
        (RefineBody::Expression(expression), Some(id))
            if id == owner_item
                && matches!(form,FunctionForm::Explicit { body:FunctionBody::Expression { expression: actual,.. },.. } if actual==expression) =>
        {
            None
        }
        (RefineBody::Block(body), Some(id))
            if id == owner_item
                && matches!(form, FunctionForm::ImplicitUnitBlock(actual) | FunctionForm::Explicit { body:FunctionBody::Block(actual),.. } if actual==body) =>
        {
            None
        }
        (RefineBody::Lambda(thunk), None) => {
            if thunk.expression.source_unit() != inputs.source_unit {
                return None;
            }
            let node = ast.expressions().get(thunk.expression.expression()).ok()?;
            if !matches!(node.payload(),Expression::Lambda { body,.. } if *body==thunk.body)
                || !within(node.span())
                || node.span() != inputs.span
                || ast.items().iter().any(|(id, item)| {
                    let candidate = item.span();
                    id != owner_item
                        && matches!(item.payload(), Item::Function { .. })
                        && within(candidate)
                        && candidate.start() <= node.span().start()
                        && node.span().end() <= candidate.end()
                })
            {
                return None;
            }
            Some((thunk.expression, node.span()))
        }
        _ => return None,
    };
    Some(SourceEvidence {
        owner,
        owner_root,
        owner_item,
        owner_span,
        lambda,
    })
}
