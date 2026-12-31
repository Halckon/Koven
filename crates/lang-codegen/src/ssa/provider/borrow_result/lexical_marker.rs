//! Resolve exact binding marker spans in original publication order.
use super::*;
use std::collections::HashMap;

type Binding = BorrowBindingFact<UnitExpressionId, UnitSymbolId, UnitLoanTarget>;

#[derive(Default)]
pub(super) struct LexicalMarkers(HashMap<Span, usize>);

impl LexicalMarkers {
    pub(super) fn build(rows: &[Binding]) -> Self {
        let mut index = Self::default();
        for (ordinal, row) in rows.iter().enumerate() {
            #[cfg(test)]
            super::marker_scope_work::visit(1);
            // Unlike the unique lexical end, this lookup historically took
            // the first full-span match even if subsequent rows duplicated it.
            index.0.entry(row.marker_span()).or_insert(ordinal);
        }
        index
    }

    pub(super) fn ordinal(&self, marker: Span) -> Option<usize> {
        self.0.get(&marker).copied()
    }
}

pub(super) fn walk_matching(rows: &[Binding], marker: Span) -> Option<&Binding> {
    rows.iter()
        .inspect(|_| {
            #[cfg(test)]
            super::marker_scope_work::visit(1);
        })
        .find(|row| row.marker_span() == marker)
}

pub(super) fn scope_has_binding(file: &ParsedFile, scope: StatementId, marker: Span) -> bool {
    file.ast().statements().get(scope).is_ok_and(|node| {
        matches!(node.payload(), Statement::Block { elements } | Statement::ControlBody { elements } if elements.iter().any(|statement| {
            local_if::binding_marker(file, *statement) == Some(marker)
        }))
    })
}
