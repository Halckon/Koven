//! Validate a same-transaction invariant outer's exact authored preheader and post-row.
use super::*;
use lang_frontend::ownership_checking::{MixedLoopInvariantOuter, MixedLoopPlan};

pub(in super::super) struct InvariantOuter {
    pub(in super::super) root: UnitSymbolId,
    pub(in super::super) formation: UnitExpressionId,
    pub(in super::super) marker: Span,
    pub(in super::super) formation_span: Span,
    pub(in super::super) resource: lang_frontend::type_checking::UnitTypeId,
    pub(in super::super) post: UnitDropFact,
    pub(in super::super) ordinal: usize,
}

impl InvariantOuter {
    pub(super) fn checked(
        input: &RefineInputs<'_>,
        plan: &MixedLoopPlan,
        outer: &MixedLoopInvariantOuter,
        function_body: StatementId,
    ) -> Option<Self> {
        let root = outer.symbol();
        let formed = outer.formation();
        let marker = outer.declaration();
        let resource = outer.resource();
        let post = outer.post_drop();
        let source = input.source_unit;
        let (carrier, carrier_birth, _, carrier_type) = plan.generation;
        if outer.function_body() != UnitStatementId::new(source, function_body)
            || root.source_unit() != source
            || formed.source_unit() != source
            || marker.source_id() != input.parsed.source_id()
            || root == carrier
            || formed == carrier_birth
            || resource != carrier_type
            || !match plan.transfer {
                MixedLoopTransfer::Continue => outer.break_exit().is_none(),
                MixedLoopTransfer::Break => {
                    outer.break_exit() == Some((plan.loop_scope.0, plan.loop_scope.1, plan.guard.3))
                }
                MixedLoopTransfer::Return => false,
            }
            || plan.retained_callback.is_some()
            || plan.ordered_peer.is_some()
            || plan.same_round_peers().is_some()
            || plan.actions.iter().any(|actions| !actions.is_empty())
            || post.point() != UnitDropPoint::AfterStatement(outer.function_body())
            || post.target() != UnitDropTarget::Named(root)
            || post.value_origin() != marker
            || input.typed.symbol_type(root) != Some(resource)
            || input.typed.expression_type(formed) != Some(resource)
            || input.typed.is_resource_type(resource) != Some(true)
            || input.typed.construction(formed)?.result_type() != resource
        {
            return None;
        }
        let ast = input.parsed.ast();
        let Statement::Block { elements } = ast.statements().get(function_body).ok()?.payload()
        else {
            return None;
        };
        let loop_row = ast.statements().get(plan.loop_scope.0.statement()).ok()?;
        let loop_index = elements
            .iter()
            .position(|stmt| *stmt == plan.loop_scope.0.statement())?;
        let names = input
            .names
            .names()
            .source_units()
            .iter()
            .find(|row| row.source_unit() == source)?;
        let symbol = names.resolution().symbols().get(root.symbol().index())?;
        if symbol.id() != root.symbol() || symbol.span() != marker
            || symbol.kind() != SymbolKind::Variable || symbol.is_synthetic()
            || input.names.names().references().iter().any(|reference| {
                reference.source_unit() == source && matches!(reference.target(), lang_frontend::name_resolution::UnitReferenceTarget::Symbol(actual) if *actual == root)
                    && contains(loop_row.span(), reference.span())
            })
        {
            return None;
        }
        let mut births = elements[..loop_index].iter().filter_map(|stmt| {
            let Statement::LocalVariable { declaration } =
                ast.statements().get(*stmt).ok()?.payload()
            else {
                return None;
            };
            let Item::Variable {
                kind: VariableKind::Val,
                name: NameMarker::Present(name),
                initializer,
                ..
            } = ast.items().get(*declaration).ok()?.payload()
            else {
                return None;
            };
            (*name == marker && *initializer == formed.expression()).then_some(())
        });
        births.next()?;
        if births.next().is_some() {
            return None;
        }
        let formation_span = ast.expressions().get(formed.expression()).ok()?.span();
        if formation_span.source_id() != marker.source_id()
            || !(marker.end() <= formation_span.start()
                && formation_span.end() <= loop_row.span().start())
        {
            return None;
        }
        let mut rows = input
            .owned
            .drops()
            .iter()
            .enumerate()
            .filter(|(_, row)| row.target() == post.target());
        let (ordinal, row) = rows.next()?;
        if row != &post || rows.next().is_some() {
            return None;
        }
        Some(Self {
            root,
            formation: formed,
            marker,
            formation_span,
            resource,
            post,
            ordinal,
        })
    }
}
