//! Retire only the builder state of an already-ended branch-local lexical loan.
//! This is not a cleanup producer. Ordinary inherited bindings remain held in
//! the builder after ControlTransfer for sibling/fall-through paths (SPEC-0393).
use super::*;
use lang_frontend::{
    name_resolution::{SymbolKind, UnitSymbolId},
    ownership_checking::{BorrowBindingStorage, OwnershipBindingKind, UnitLoanTarget},
    parser::{Item, NameMarker, VariableKind},
    type_checking::{ParameterMode, UnitAggregateProjectionReceiver},
};

pub(super) struct TerminalLexicalBorrow {
    symbol: UnitSymbolId,
    root: UnitSymbolId,
    root_loan: Slot,
    field: usize,
    block: BlockRef,
    statement_start: usize,
    new_slots: usize,
    marker: Span,
    declaration: Span,
    returned: Span,
}

impl Builder<'_, '_> {
    /// The bounded original shape: one ordinary direct heap-field borrow of the
    /// incoming shared formal, followed by an explicit value return in this
    /// lexical arm. An inherited/hoisted borrow cannot satisfy this source shape.
    pub(super) fn terminal_lexical_borrow(
        &self,
        branch: StatementId,
        block: BlockRef,
    ) -> Option<TerminalLexicalBorrow> {
        if self.inputs.function_item.is_none()
            || self.inputs.function_owner.is_some()
            || self.inputs.receiver.is_some()
            || !self.inputs.substitutions.is_empty()
            || self.inputs.borrow_return.is_some()
            || self.inputs.carrier_return.is_some()
            || !self.loops.is_empty()
        {
            return None;
        }
        let [root] = self.inputs.parameters.as_slice() else {
            return None;
        };
        let root = *root;
        if self.inputs.modes.as_slice() != [ParameterMode::Borrow]
            || self.inputs.owned.binding_kind(root) != Some(OwnershipBindingKind::Shared)
            || self.current(self.inputs.span).ok()? != block
        {
            return None;
        }
        let root_loan = *self.borrowed.get(&root)?;
        let ast = self.inputs.parsed.ast();
        let arm = ast.statements().get(branch).ok()?;
        let (Statement::ControlBody { elements } | Statement::Block { elements }) = arm.payload()
        else {
            return None;
        };
        let [binding, returning] = elements.as_slice() else {
            return None;
        };
        let declaration = ast.statements().get(*binding).ok()?;
        let source = self.inputs.span.source_id();
        if declaration.span().source_id() != source || arm.span().source_id() != source {
            return None;
        }
        let Statement::LocalVariable { declaration: item } = declaration.payload() else {
            return None;
        };
        let item = ast.items().get(*item).ok()?;
        let Item::Variable {
            kind: VariableKind::BorrowVal(marker),
            name: NameMarker::Present(name),
            initializer,
            ..
        } = item.payload()
        else {
            return None;
        };
        let initializer = *initializer;
        let fact = self.borrow_binding_initializer(initializer, None)?;
        let symbol = fact.binding();
        // The actual source-indexed named declaration is not inferred from
        // matching text, and no nullable, cursor, returned, or parent binding is admitted.
        let row = self
            .inputs
            .names
            .names()
            .source_units()
            .get(symbol.source_unit().index())?;
        let declared = row.resolution().symbols().get(symbol.symbol().index())?;
        if row.source_unit() != self.inputs.source_unit
            || symbol.source_unit() != self.inputs.source_unit
            || declared.id() != symbol.symbol()
            || declared.kind() != SymbolKind::Variable
            || declared.span() != *name
            || name.source_id() != source
            || marker.source_id() != source
            || fact.initializer() != self.unit(initializer)
            || fact.marker_span() != *marker
            || fact.storage() != BorrowBindingStorage::BorrowedStorage
            || fact.parent().is_some()
            || fact.source_loan().is_some()
            || fact.upstream_range_source().is_some()
            || fact.is_cursor()
            || self.borrowed.contains_key(&symbol)
            || self.result_source_loans.contains_key(&symbol)
            || self.range_views.contains_key(&symbol)
        {
            return None;
        }
        let UnitLoanTarget::Place(place) = fact.origin() else {
            return None;
        };
        let [field] = place.fields() else { return None };
        if place.root() != root || !place.elements().is_empty() {
            return None;
        }
        let (
            Expression::Member {
                receiver,
                safe: false,
                ..
            },
            initializer_span,
        ) = self.node(initializer).ok()?
        else {
            return None;
        };
        let (Expression::Name, receiver_span) = self.node(receiver).ok()? else {
            return None;
        };
        let index = self.inputs.drop_index?;
        let typed = index.r06_projection(self.inputs.typed, self.unit(initializer))?;
        if self.reference(receiver_span).ok()? != root
            || initializer_span.source_id() != source
            || receiver_span.source_id() != source
            || typed.receiver() != UnitAggregateProjectionReceiver::Expression(self.unit(receiver))
            || typed.field() != *field
        {
            return None;
        }
        let owner_type = self.expression_type(receiver).ok()?;
        if self.is_value_class(owner_type) {
            return None;
        }
        let field = *self.types.field_indices.get(&(owner_type, *field))?;
        let returning = ast.statements().get(*returning).ok()?;
        let Statement::Expression { expression } = returning.payload() else {
            return None;
        };
        let (Expression::Return { value: Some(_), .. }, returned) = self.node(*expression).ok()?
        else {
            return None;
        };
        if returned.source_id() != source {
            return None;
        }
        let point = UnitDropPoint::ControlTransfer(self.unit(*expression));
        let ends = self.inputs.owned.borrow_results().ends();
        let count = index
            .binding_end_rows(point, ends)
            .iter()
            .filter_map(|&row| ends.get(row))
            .filter(|end| end.point() == point && end.binding() == symbol)
            .count();
        if count != 1 {
            return None;
        }
        Some(TerminalLexicalBorrow {
            symbol,
            root,
            root_loan,
            field,
            block,
            statement_start: self.body.blocks[block.0].statements.len(),
            new_slots: self.body.slots.len(),
            marker: *marker,
            declaration: declaration.span(),
            returned,
        })
    }

    /// A source-local candidate is only a retrospective permission to forget
    /// state. Actual formation and retirement must already have been appended
    /// in the divergent arm's own physical slot block; never synthesize an End.
    pub(super) fn forget_terminal_lexical_borrow(
        &mut self,
        candidate: Option<TerminalLexicalBorrow>,
    ) {
        let Some(candidate) = candidate else { return };
        let Some(&loan) = self.borrowed.get(&candidate.symbol) else {
            return;
        };
        if self.block.is_some()
            || loan.0 < candidate.new_slots
            || self.borrowed.get(&candidate.root) != Some(&candidate.root_loan)
            || self
                .result_source_loans
                .get(&candidate.symbol)
                .is_none_or(|sources| !sources.is_empty())
            || self.range_views.contains_key(&candidate.symbol)
            || !matches!(
                self.body.slots.get(loan.0),
                Some(EntityType::Loan {
                    kind: LoanKind::Shared,
                    ..
                })
            )
        {
            return;
        }
        let actual = &self.body.blocks[candidate.block.0];
        if !matches!(actual.terminator, Some((RTerm::Return(Some(_)), span)) if span == candidate.returned)
        {
            return;
        }
        let Some(statements) = actual.statements.get(candidate.statement_start..) else {
            return;
        };
        let mut formed = false;
        let mut ended = false;
        for stmt in statements {
            if stmt.results.contains(&loan) {
                if formed
                    || ended
                    || stmt.results.as_slice() != [loan]
                    || stmt.span != candidate.declaration
                    || !matches!(stmt.op, ROp::SharedHeapFieldLoan { base, field }
                        if base == candidate.root_loan && field == candidate.field)
                {
                    return;
                }
                formed = true;
            }
            if let ROp::BorrowEnd { loan: retired } = stmt.op {
                if retired == candidate.root_loan {
                    return; // never forget a caller's incoming Loan.
                }
                if retired == loan {
                    if !formed || ended || stmt.span != candidate.marker || !stmt.results.is_empty()
                    {
                        return;
                    }
                    ended = true;
                }
            } else if ended && stmt.op.operands().contains(&loan) {
                return; // no later actual use of the ended generation.
            }
        }
        if formed && ended {
            self.borrowed.remove(&candidate.symbol);
            self.result_source_loans.remove(&candidate.symbol);
        }
    }
}
