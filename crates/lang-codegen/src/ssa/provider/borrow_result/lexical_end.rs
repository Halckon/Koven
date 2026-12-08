//! Lexical admission needs one exact end, never the first of several exits.
use super::*;
use lang_frontend::ownership_checking::BorrowBindingEndFact;
use std::collections::{HashMap, hash_map::Entry};

type End = BorrowBindingEndFact<UnitSymbolId, UnitDropPoint>;

#[derive(Default)]
pub(super) struct LexicalEnds(HashMap<UnitSymbolId, Option<UnitDropPoint>>);

impl LexicalEnds {
    pub(super) fn build(rows: &[End]) -> Self {
        let mut index = Self::default();
        for end in rows {
            #[cfg(test)]
            super::lexical_end_work::visit(1);
            match index.0.entry(end.binding()) {
                Entry::Vacant(entry) => {
                    entry.insert(Some(end.point()));
                }
                Entry::Occupied(mut entry) => {
                    entry.insert(None);
                }
            }
        }
        index
    }

    pub(super) fn point(&self, binding: UnitSymbolId) -> Option<UnitDropPoint> {
        self.0.get(&binding).copied().flatten()
    }

    pub(super) fn ends_at(&self, binding: UnitSymbolId, point: UnitDropPoint) -> bool {
        self.point(binding) == Some(point)
    }
}

pub(super) fn walk_ends_at(rows: &[End], binding: UnitSymbolId, point: UnitDropPoint) -> bool {
    let mut matching = rows
        .iter()
        .inspect(|_| {
            #[cfg(test)]
            super::lexical_end_work::visit(1);
        })
        .filter(|end| end.binding() == binding);
    matching.next().is_some_and(|end| end.point() == point) && matching.next().is_none()
}
