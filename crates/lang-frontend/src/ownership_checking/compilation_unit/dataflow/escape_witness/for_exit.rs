//! Exact 0/1 List iteration selects diagnostic facts only, not loop ownership.
use super::{Checker, EscapeWitnesses, LoopEscapeShadow, State};
use crate::ast::ExpressionId;

pub(in super::super) enum IterationWitness {
    Count(Option<usize>),
    Conditional(Box<MutableForExit>),
}

#[derive(Default)]
pub(in super::super) struct MutableForExit {
    active: EscapeWitnesses,
    shadow: LoopEscapeShadow,
}

impl MutableForExit {
    pub(in super::super) fn merge(&mut self, other: Self) {
        self.active.merge(other.active);
        self.shadow.merge(other.shadow);
    }
}

impl State {
    pub(in super::super) fn has_positive_mutable_escape(&self) -> bool {
        let facts = &self.escape_witnesses;
        facts
            .mutable_locals
            .iter()
            .chain(&facts.opaque_for_positive)
            .any(|symbol| facts.bindings.contains_key(symbol))
    }

    pub(in super::super) fn mutable_for_exit(&self) -> MutableForExit {
        let current = &*self.escape_witnesses;
        let locals = current
            .mutable_locals
            .union(&current.opaque_for_positive)
            .copied()
            .collect::<std::collections::BTreeSet<_>>();
        MutableForExit {
            active: EscapeWitnesses {
                bindings: current
                    .bindings
                    .iter()
                    .filter(|(symbol, _)| locals.contains(symbol))
                    .map(|(symbol, witnesses)| (*symbol, witnesses.clone()))
                    .collect(),
                known_bindings: locals
                    .intersection(&current.known_bindings)
                    .copied()
                    .collect(),
                mutable_locals: current.mutable_locals.clone(),
                opaque_for_positive: current.opaque_for_positive.clone(),
                ..Default::default()
            },
            shadow: self.loop_escape_shadow.clone(),
        }
    }

    pub(in super::super) fn select_mutable_for_exit(&mut self, selected: MutableForExit) {
        let current = &mut *self.escape_witnesses;
        let active = &current.mutable_locals;
        let positive = &current.opaque_for_positive;
        current
            .bindings
            .retain(|symbol, _| !active.contains(symbol) && !positive.contains(symbol));
        current
            .known_bindings
            .retain(|symbol| !active.contains(symbol) && !positive.contains(symbol));
        current.bindings.extend(selected.active.bindings);
        current
            .known_bindings
            .extend(selected.active.known_bindings);
        current.mutable_locals = selected.active.mutable_locals;
        current.opaque_for_positive = selected.active.opaque_for_positive;
        self.loop_escape_shadow = selected.shadow;
        self.publish_loop_escape_shadow();
    }
}

impl Checker<'_> {
    pub(in super::super) fn begin_for_escape_witness(
        &self,
        source: ExpressionId,
        state: &mut State,
    ) -> (Option<usize>, bool) {
        let count = (!state.inside_loop_escape_shadow()
            && (state.has_positive_mutable_escape() || state.has_loop_escape_shadow()))
        .then(|| self.nullable_witness_list_count(source))
        .flatten();
        let opaque = state.has_loop_escape_shadow() && count.is_none();
        if opaque {
            state.begin_opaque_for_escape_shadow();
        }
        (count, opaque)
    }
}
