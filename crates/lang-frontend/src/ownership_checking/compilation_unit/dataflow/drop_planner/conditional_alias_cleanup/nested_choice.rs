//! Rebase only the selected, actually formed leaf's backing drop onto the terminal call.
use super::*;
use crate::ownership_checking::{
    UnitDropTarget, compilation_unit::dataflow::conditional_alias::NestedWitness,
};
use crate::source::Span;

#[derive(Debug, PartialEq, Eq)]
pub(in crate::ownership_checking::compilation_unit) struct Receipt {
    pub(in crate::ownership_checking::compilation_unit) witness: NestedWitness,
    pub(in crate::ownership_checking::compilation_unit) branch_exits: [[UnitDropFact; 3]; 3],
    pub(in crate::ownership_checking::compilation_unit) flat_binding: UnitDropFact,
    pub(in crate::ownership_checking::compilation_unit) leaves: [[Action; 3]; 3],
}

pub(in super::super) struct Plans<'a> {
    sites: super::super::PlannerIndex<BTreeMap<usize, &'a NestedWitness>>,
    current: Option<Box<Current<'a>>>,
    pub(in super::super) complete: BTreeMap<UnitExpressionId, Option<Receipt>>,
}

struct Current<'a> {
    witness: &'a NestedWitness,
    outer_true: Option<usize>,
    outer_true_done: bool,
    leaf: Option<(usize, usize)>,
    formations: [Option<[Span; 3]>; 3],
    rows: [Option<[UnitDropFact; 3]>; 3],
    binding: Option<OwnedValue>,
    invalid: bool,
}

impl<'a> Plans<'a> {
    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn fork_empty(
        &mut self,
    ) -> Self {
        Self {
            sites: self.sites.share(),
            current: None,
            complete: BTreeMap::new(),
        }
    }

    pub(super) fn new(checker: &'a Checker<'_>) -> Self {
        Self {
            sites: checker
                .nested_choices()
                .map(|w| (w.site.statements[0].index(), w))
                .collect::<BTreeMap<_, _>>()
                .into(),
            current: None,
            complete: BTreeMap::new(),
        }
    }

    pub(super) fn begin(&mut self, statement: StatementId) {
        let Some(witness) = self.sites.get(&statement.index()).copied() else {
            return;
        };
        let duplicate = self.complete.insert(witness.site.call, None).is_some();
        if let Some(current) = self.current.as_mut() {
            current.invalid = true;
        } else if !duplicate {
            self.current = Some(Box::new(Current {
                witness,
                outer_true: None,
                outer_true_done: false,
                leaf: None,
                formations: [None; 3],
                rows: [None; 3],
                binding: None,
                invalid: false,
            }));
        }
    }

    pub(super) fn arm_begin(&mut self, split: UnitExpressionId, index: usize, base: usize) {
        let Some(current) = self.current.as_mut() else {
            return;
        };
        let site = &current.witness.site;
        if split == site.outer && index == 0 {
            current.invalid |= current.outer_true.replace(base).is_some()
                || current.outer_true_done
                || current.leaf.is_some();
        } else if let Some(leaf) = current.leaf_index(split, index) {
            current.invalid |= current.outer_true.is_some() != (leaf != 2)
                || current.outer_true_done != (leaf == 2)
                || current.leaf.replace((leaf, base)).is_some();
        }
    }

    pub(super) fn formation(&mut self, id: UnitExpressionId, state: &ValueState) {
        let Some(current) = self.current.as_mut() else {
            return;
        };
        let Some((active, _)) = current.leaf else {
            return;
        };
        let leaves = &current.witness.site.leaves;
        let Some(index) = leaves.iter().position(|leaf| leaf.formation == id) else {
            return;
        };
        if active != index {
            current.invalid = true;
            return;
        }
        let [Some(a), Some(b), Some(c)] = leaves.each_ref().map(|leaf| {
            state
                .position(leaf.source)
                .map(|slot| state.values[slot].origin)
        }) else {
            current.invalid = true;
            return;
        };
        current.invalid |= current.formations[index].replace([a, b, c]).is_some();
    }

    pub(super) fn arm_finish(
        &mut self,
        split: UnitExpressionId,
        index: usize,
        facts: &[PlannerDropFact],
    ) {
        let Some(current) = self.current.as_mut() else {
            return;
        };
        let point = PlannerDropPoint::BranchExit {
            control: split.expression(),
            branch: index,
        };
        if split == current.witness.site.outer && index == 0 {
            let Some(base) = current.outer_true.take() else {
                current.invalid = true;
                return;
            };
            current.invalid |= current.outer_true_done
                || current.leaf.is_some()
                || current.rows[..2].iter().any(Option::is_none)
                || facts.len().checked_sub(base) != Some(6);
            current.outer_true_done = true;
        } else if let Some(leaf) = current.leaf_index(split, index) {
            let Some((active, base)) = current.leaf.take() else {
                current.invalid = true;
                return;
            };
            let Some(origins) = current.formations[leaf] else {
                current.invalid = true;
                return;
            };
            let [a, b, c] = &facts[base..] else {
                current.invalid = true;
                return;
            };
            let rows = [a, b, c].map(|row| row.into_unit(split.source_unit()));
            let expected = current
                .witness
                .site
                .leaves
                .each_ref()
                .map(|leaf| UnitDropTarget::Named(leaf.source));
            current.invalid |= active != leaf
                || [a, b, c].iter().any(|row| row.point() != point)
                || !expected.into_iter().zip(origins).all(|(target, origin)| {
                    rows.iter()
                        .filter(|row| row.target() == target && row.value_origin() == origin)
                        .count()
                        == 1
                })
                || current.rows[leaf].replace(rows).is_some();
        }
    }

    pub(super) fn insert(
        &mut self,
        statement: StatementId,
        symbol: UnitSymbolId,
        state: &ValueState,
    ) {
        let Some(current) = self.current.as_mut() else {
            return;
        };
        let site = &current.witness.site;
        if statement == site.statements[0] && symbol == site.binding {
            current.binding = state
                .position(symbol)
                .map(|slot| state.values[slot].clone());
        }
    }

    pub(super) fn call_drop(
        &mut self,
        point: PlannerDropPoint,
        value: &OwnedValue,
        facts: &[PlannerDropFact],
    ) {
        let Some(current) = self.current.as_ref() else {
            return;
        };
        let site = &current.witness.site;
        if point != PlannerDropPoint::CallReturn(site.call.expression())
            || value.symbol != site.binding
        {
            return;
        }
        let Some(current) = self.current.take() else {
            return;
        };
        let site = &current.witness.site;
        if current.invalid
            || !current.outer_true_done
            || current.outer_true.is_some()
            || current.leaf.is_some()
            || current.binding.as_ref() != Some(value)
        {
            return;
        }
        let [row] = facts else {
            return;
        };
        let flat_binding = row.into_unit(site.call.source_unit());
        if row.point() != point
            || row.target() != PlannerDropTarget::Named(value.symbol)
            || flat_binding.value_origin() != value.origin
        {
            return;
        }
        let [Some(a), Some(b), Some(c)] = current.rows else {
            return;
        };
        let branch_exits = [a, b, c];
        let leaf = |i: usize| {
            let source = &site.leaves[i];
            let backing = branch_exits[i]
                .iter()
                .find(|row| row.target() == UnitDropTarget::Named(source.source))?;
            let row = PlannerDropFact::new(
                point,
                PlannerDropTarget::Named(source.source),
                backing.value_origin(),
            )
            .into_unit(site.call.source_unit());
            Some([
                super::super::owner_transport::capture::shared_capture_end_action(
                    source.formation,
                    UnitClosureCaptureSource::Symbol(source.source),
                ),
                Action::Drop(flat_binding),
                Action::Drop(row),
            ])
        };
        let (Some(a), Some(b), Some(c)) = (leaf(0), leaf(1), leaf(2)) else {
            return;
        };
        self.complete.insert(
            site.call,
            Some(Receipt {
                witness: current.witness.clone(),
                branch_exits,
                flat_binding,
                leaves: [a, b, c],
            }),
        );
    }
}

impl Current<'_> {
    fn leaf_index(&self, split: UnitExpressionId, index: usize) -> Option<usize> {
        let site = &self.witness.site;
        if split == site.inner && index < 2 {
            Some(index)
        } else if split == site.outer && index == 1 {
            Some(2)
        } else {
            None
        }
    }
}
