//! Opt-in census evidence from successful real generated Refine emitters.
use crate::ssa::{
    lowering_support::callable_instances::SourceToken,
    model::{Function, FunctionId, Origin},
    refine::{RefineBody, RefineInputs},
};
use lang_frontend::{
    ast::ItemId,
    name_resolution::SourceUnitId,
    parser::{Expression, FunctionBody, FunctionForm, Item, NameMarker},
    source::Span,
    type_checking::{UnitCallableTarget, UnitExpressionId},
};
use std::cell::RefCell;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::ssa::unit_lower) enum Kind {
    PlannedThunk,
    DirectBorrowedWorker,
    DirectBorrowedInitializer,
    DirectBorrowedThunk,
}
/// The actual lowering body can be the private worker source even when the
/// final generated function has the caller lambda as its authored Origin.
#[derive(Debug)]
pub(super) struct SourceEvidence {
    pub(super) owner: UnitCallableTarget,
    pub(super) owner_root: ItemId,
    pub(super) owner_item: ItemId,
    pub(super) owner_span: Span,
    pub(super) lambda: Option<(UnitExpressionId, Span)>,
}

fn authenticate(inputs: &RefineInputs<'_>) -> Option<SourceEvidence> {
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
    if !within(inputs.span) {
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

#[derive(Debug)]
pub(super) struct Completed {
    pub(super) kind: Kind,
    pub(super) id: FunctionId,
    pub(super) name: String,
    pub(super) origin: Origin,
    pub(super) lowering_span: Span,
    pub(super) source_unit: SourceUnitId,
    pub(super) source_token: SourceToken,
    pub(super) source_evidence: SourceEvidence,
}
thread_local! {
    static EVENTS: RefCell<Option<Vec<Completed>>> = const { RefCell::new(None) };
}
pub(in crate::ssa::unit_lower) fn completed(
    kind: Kind,
    planned: FunctionId,
    function: &Function,
    inputs: &RefineInputs<'_>,
) {
    EVENTS.with(|slot| {
        if let Some(events) = slot.borrow_mut().as_mut() {
            assert_eq!(
                planned,
                function.id(),
                "actual generated planned/physical FunctionId"
            );
            assert_eq!(
                inputs.span.source_id(),
                inputs.parsed.source_id(),
                "actual generated lowering source"
            );
            let Some(source_evidence)=authenticate(inputs) else {
                println!("generated-completion-unresolved id={planned:?} kind={kind:?} lowering-span={:?} source-unit={:?} token={:?} source-target={:?}",inputs.span,inputs.source_unit,inputs.source_token,inputs.source_plan.source(inputs.source_token).map(|source| source.target()));
                return;
            };
            events.push(Completed {
                kind,
                id: function.id(),
                name: function.name.clone(),
                origin: function.origin.clone(),
                lowering_span: inputs.span,
                source_unit: inputs.source_unit,
                source_token: inputs.source_token,
                source_evidence,
            });
        }
    });
}
pub(super) fn observe<T>(lower: impl FnOnce() -> T) -> (T, Vec<Completed>) {
    assert!(EVENTS.with(|slot| slot.replace(Some(Vec::new())).is_none()));
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            EVENTS.with(|slot| {
                let _ = slot.take();
            });
        }
    }
    let _reset = Reset;
    let lowered = lower();
    let events = EVENTS.with(|slot| slot.take().unwrap());
    (lowered, events)
}
