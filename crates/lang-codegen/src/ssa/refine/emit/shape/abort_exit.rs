//! Actual block-local generations used only for the extra abort transport.
//! Ordinary upward-exposed uses and definitions remain unchanged.
use super::*;
use crate::ssa::model::{EntityType, LoanKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Generation {
    Incoming(Slot),
    Defined(usize, usize),
}

#[derive(Default)]
pub(super) struct AbortExit {
    current: BTreeMap<Slot, Generation>,
    members: BTreeMap<Generation, Vec<Slot>>,
    retired: BTreeSet<Generation>,
    // Only the closed, locally formed String literal backing a Shared root
    // loan. Never carry an arbitrary Value or a Place because a loan exists.
    backing: BTreeMap<Generation, (Generation, Slot)>,
}

impl AbortExit {
    fn generation(&self, slot: Slot) -> Generation {
        self.current
            .get(&slot)
            .copied()
            .unwrap_or(Generation::Incoming(slot))
    }

    pub(super) fn new(body: &RefinedBody, block: BlockRef) -> Self {
        let mut state = Self::default();
        let mut strings = BTreeMap::new();
        let mut roots = BTreeMap::new();
        for (ordinal, stmt) in body.blocks[block.0].statements.iter().enumerate() {
            for slot in stmt.op.retired_slots(&body.slots) {
                state.retired.insert(state.generation(slot));
            }
            // Alias is an instructionless SSA rename, not a new physical
            // owner. Follow its actual Value identity in this block only;
            // never unify branch-local definitions across predecessor paths.
            if let (ROp::Alias { source }, [result]) = (&stmt.op, stmt.results.as_slice())
                && matches!(body.slots.get(source.0), Some(EntityType::Value(_)))
                && body.slots.get(source.0) == body.slots.get(result.0)
            {
                let generation = state.generation(*source);
                state.current.entry(*source).or_insert(generation);
                state.current.insert(*result, generation);
                continue;
            }

            // Read operand identities before redefining any result slot.
            // These three exact operations establish the only extra backing
            // Value proof; a loan of a named/incoming owner, a nested field,
            // a Copyable literal, or an unrelated String is not this proof.
            if let [result] = stmt.results.as_slice() {
                let generation = Generation::Defined(ordinal, 0);
                match stmt.op {
                    ROp::StringLiteral { string, .. }
                        if body.slots.get(result.0) == Some(&EntityType::Value(string)) =>
                    {
                        strings.insert(generation, *result);
                    }
                    ROp::RootPlace { owner } => {
                        let owner_generation = state.generation(owner);
                        if strings.get(&owner_generation) == Some(&owner)
                            && !state.retired.contains(&owner_generation)
                            && let Some(EntityType::Value(ty)) = body.slots.get(owner.0)
                            && body.slots.get(result.0) == Some(&EntityType::Place(*ty))
                        {
                            roots.insert(generation, (owner_generation, owner, *ty));
                        }
                    }
                    ROp::BorrowBegin {
                        place,
                        kind: LoanKind::Shared,
                    } => {
                        if let Some(&(owner_generation, owner, ty)) =
                            roots.get(&state.generation(place))
                            && !state.retired.contains(&owner_generation)
                            && body.slots.get(place.0) == Some(&EntityType::Place(ty))
                            && body.slots.get(result.0)
                                == Some(&EntityType::Loan {
                                    kind: LoanKind::Shared,
                                    target: ty,
                                })
                        {
                            state.backing.insert(generation, (owner_generation, owner));
                        }
                    }
                    _ => {}
                }
            }
            for (position, &result) in stmt.results.iter().enumerate() {
                state
                    .current
                    .insert(result, Generation::Defined(ordinal, position));
            }
        }

        // Only current names participate. A redefined alias destination
        // belongs to its new physical generation, not the prior identity.
        for (&slot, &generation) in &state.current {
            state.members.entry(generation).or_default().push(slot);
        }
        state
    }

    /// The preexisting live-in/defined-loan candidate roster, with the
    /// one proven new case of a locally formed literal loan's actual owner.
    /// Do not expand this to branch-local Alias destinations: a shared name
    /// may denote different owners on different incoming edges.
    fn available_candidates(
        &self,
        candidates: impl Iterator<Item = Slot>,
        excluded: &BTreeSet<Slot>,
    ) -> BTreeSet<Slot> {
        let excluded_generations: BTreeSet<_> =
            excluded.iter().map(|&slot| self.generation(slot)).collect();
        let valid = |generation: Generation| {
            !self.retired.contains(&generation) && !excluded_generations.contains(&generation)
        };
        let mut names = BTreeSet::new();
        for slot in candidates {
            let generation = self.generation(slot);
            if valid(generation) {
                names.insert(slot);
                if let Some(&(owner_generation, owner)) = self.backing.get(&generation)
                    && valid(owner_generation)
                    && self.generation(owner) == owner_generation
                {
                    names.insert(owner);
                }
            }
        }
        names
    }

    /// Extra exit slots from an already-aborting predecessor. Existing
    /// ordinary demand wins over a second logical name of the same entity.
    /// Any actual normal use of a retired slot remains in ordinary liveness
    /// and is still rejected by the SSA verifier.
    pub(super) fn transport(
        &self,
        candidates: impl Iterator<Item = Slot>,
        wanted: &BTreeSet<Slot>,
        excluded: &BTreeSet<Slot>,
    ) -> BTreeSet<Slot> {
        self.transport_inner(
            candidates,
            wanted,
            excluded,
            #[cfg(test)]
            || {},
        )
    }

    fn transport_inner(
        &self,
        candidates: impl Iterator<Item = Slot>,
        wanted: &BTreeSet<Slot>,
        excluded: &BTreeSet<Slot>,
        #[cfg(test)] mut visit_member: impl FnMut(),
    ) -> BTreeSet<Slot> {
        // Choose a real original candidate for each currently available
        // physical generation. Prefer the actual ordinary demanded alias,
        // but otherwise preserve the original name all the way through an
        // intermediate single-predecessor block to a later common join.
        // Substituting an optional local alias can lose that shared name
        // even though its physical owner remains live on every path.
        let mut originals = BTreeMap::new();
        for slot in self.available_candidates(candidates, excluded) {
            originals.entry(self.generation(slot)).or_insert(slot);
        }
        // Each candidate generation has one member search, not a scan of
        // all successor demands or one alias-group scan per candidate name.
        originals
            .into_iter()
            .map(|(generation, original)| {
                self.members
                    .get(&generation)
                    .into_iter()
                    .flatten()
                    .copied()
                    .find(|slot| {
                        #[cfg(test)]
                        visit_member();
                        wanted.contains(slot)
                    })
                    .unwrap_or(original)
            })
            .collect()
    }
}

/// Preserve common original candidate names across actual predecessors
/// before choosing any extra columns. Each selected candidate must be a
/// distinct physical generation on *every* edge; equality on only one edge
/// must not create a duplicate owner transfer. No optional branch-only alias
/// fallback is attempted here. Ordinary demanded columns are left untouched.
#[derive(Default)]
pub(super) struct CommonAbortTransport<'a> {
    columns: Option<BTreeSet<Slot>>,
    paths: Vec<&'a AbortExit>,
}

impl<'a> CommonAbortTransport<'a> {
    pub(super) fn intersect(
        &mut self,
        exit: &'a AbortExit,
        candidates: impl Iterator<Item = Slot>,
        excluded: &BTreeSet<Slot>,
    ) {
        let available = exit.available_candidates(candidates, excluded);
        self.paths.push(exit);
        if let Some(columns) = &mut self.columns {
            columns.retain(|slot| available.contains(slot));
        } else {
            self.columns = Some(available);
        }
    }

    pub(super) fn finish(self, wanted: &BTreeSet<Slot>) -> BTreeSet<Slot> {
        // Memoize demand for each actual generation on each path. The
        // successor's entire wanted set is never scanned, and a generation's
        // aliases are queried at most once on an incoming edge.
        let mut paths = self
            .paths
            .into_iter()
            .map(|exit| {
                (
                    exit,
                    BTreeSet::<Generation>::new(),
                    BTreeMap::<Generation, bool>::new(),
                )
            })
            .collect::<Vec<_>>();
        let mut selected = BTreeSet::new();
        for slot in self.columns.into_iter().flatten() {
            if wanted.contains(&slot) {
                continue; // ordinary liveness already carries it.
            }
            let distinct = paths.iter_mut().all(|(exit, used, demanded)| {
                let generation = exit.generation(slot);
                if used.contains(&generation) {
                    return false;
                }
                !*demanded.entry(generation).or_insert_with(|| {
                    exit.members
                        .get(&generation)
                        .is_some_and(|members| members.iter().any(|name| wanted.contains(name)))
                })
            });
            if distinct {
                for (exit, used, _) in &mut paths {
                    used.insert(exit.generation(slot));
                }
                selected.insert(slot);
            }
        }
        selected
    }
}

#[cfg(test)]
mod tests;
