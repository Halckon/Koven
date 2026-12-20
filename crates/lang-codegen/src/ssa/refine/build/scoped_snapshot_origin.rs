//! The snapshot comes from an independently authenticated, lowered val initializer.
use super::*;
use crate::ssa::model::FunctionId;
use crate::ssa::{
    refine::emit::scoped_snapshot_origin::Planned, unit_plan::scoped_owned::ScalarSnapshotSelection,
};
use lang_frontend::parser::VariableKind;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct SourceDelivery {
    snapshot: ScalarSnapshotSelection,
    call_span: Span,
    relay: FunctionId,
    terminal: FunctionId,
}

struct Initializer {
    expression: UnitExpressionId,
    target: crate::ssa::model::FunctionId,
    span: Span,
    binding: Option<(Slot, Slot)>,
}

pub(super) struct Plans {
    roots: BTreeMap<UnitSymbolId, Initializer>,
    formations: BTreeMap<UnitExpressionId, SourceDelivery>,
}

impl Plans {
    pub(super) fn new(inputs: &RefineInputs<'_>) -> Result<Self, LoweringError> {
        let mut this = Self {
            roots: BTreeMap::new(),
            formations: BTreeMap::new(),
        };
        for (formation, call, selection, terminal_key) in inputs
            .source_plan
            .scoped_snapshot_selections(inputs.source_token)
        {
            let fail = || error(LoweringErrorKind::MissingFact, inputs.span);
            let initializer = selection.initializer;
            if call.source_unit() != inputs.source_unit
                || formation.source_unit() != inputs.source_unit
                || selection.root.source_unit() != inputs.source_unit
                || initializer.source_unit() != inputs.source_unit
            {
                return Err(fail());
            }
            let target = inputs
                .source_plan
                .call_site(inputs.source_token, initializer)
                .and_then(|route| route.dispatch_key())
                .and_then(|key| inputs.function_ids.get(key))
                .copied()
                .ok_or_else(fail)?;
            let span = inputs
                .parsed
                .ast()
                .expressions()
                .get(initializer.expression())
                .map_err(|_| fail())?
                .span();
            let relay = inputs
                .source_plan
                .call_site(inputs.source_token, call)
                .and_then(|route| route.dispatch_key())
                .and_then(|key| inputs.function_ids.get(key))
                .copied()
                .ok_or_else(fail)?;
            let terminal = inputs
                .function_ids
                .get(&terminal_key)
                .copied()
                .ok_or_else(fail)?;
            let call_span = inputs
                .parsed
                .ast()
                .expressions()
                .get(call.expression())
                .map_err(|_| fail())?
                .span();
            let delivery = SourceDelivery {
                snapshot: selection,
                call_span,
                relay,
                terminal,
            };
            let origin = this.roots.entry(selection.root).or_insert(Initializer {
                expression: initializer,
                target,
                span,
                binding: None,
            });
            if origin.expression != initializer
                || origin.target != target
                || origin.span != span
                || this.formations.insert(formation, delivery).is_some()
            {
                return Err(fail());
            }
        }
        Ok(this)
    }

    pub(super) fn bind(
        &mut self,
        root: UnitSymbolId,
        initializer: UnitExpressionId,
        kind: VariableKind,
        value: Slot,
        binding: Slot,
        span: Span,
    ) -> Result<(), LoweringError> {
        let Some(origin) = self.roots.get_mut(&root) else {
            return Ok(());
        };
        if origin.expression != initializer
            || kind != VariableKind::Val
            || origin.binding.replace((value, binding)).is_some()
        {
            return Err(error(LoweringErrorKind::MissingFact, span));
        }
        Ok(())
    }

    pub(super) fn formation(
        &self,
        expression: UnitExpressionId,
        span: Span,
        thunk: FunctionId,
    ) -> Result<Option<Planned>, LoweringError> {
        let Some(delivery) = self.formations.get(&expression) else {
            return Ok(None);
        };
        let selection = delivery.snapshot;
        let origin = self
            .roots
            .get(&selection.root)
            .filter(|origin| origin.expression == selection.initializer)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let (initializer, binding) = origin
            .binding
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        Ok(Some(Planned {
            initializer,
            binding,
            callee: origin.target,
            span: origin.span,
            call_span: delivery.call_span,
            relay: delivery.relay,
            terminal: delivery.terminal,
            thunk,
        }))
    }
}
