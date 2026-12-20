//! Borrowed-call and field index cleanup at actual branch entry.
use super::*;

impl Builder<'_, '_> {
    pub(super) fn branch_statement(
        &mut self,
        branch: StatementId,
        body: &Statement,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        if self.index_receiver_loans.is_empty() || !self.branch_exits(branch, body) {
            return self.statement(branch);
        }
        self.lower_exiting_index_arm(span, |builder| builder.statement(branch))?;
        Ok(Lowered::Diverged)
    }

    /// A proven non-completing arm can transfer a field's parent before its jump.
    /// Keep the incoming loans for the sibling arm, never for that transfer.
    pub(in super::super) fn lower_exiting_index_arm(
        &mut self,
        span: Span,
        lower: impl FnOnce(&mut Self) -> Result<Lowered, LoweringError>,
    ) -> Result<(), LoweringError> {
        let mut first = self.index_receiver_loans.len();
        // A jump in a loop nested inside the index can still reach the read.
        // Stop at that loop's entry or at a different kind of receiver.
        let boundary = self.loops.last().map_or(0, |frame| frame.index_loans);
        for receiver in self.index_receivers.iter().rev() {
            let super::super::IndexReceiver::ElementRead { first_loan } = *receiver else {
                break;
            };
            if !(boundary..=first).contains(&first_loan) {
                break;
            }
            first = first_loan;
        }
        let loans = self.index_receiver_loans.split_off(first);
        self.end_index_receiver_loans(&loans, span)?;
        let result = lower(self);
        self.index_receiver_loans.extend(loans);
        if result? != Lowered::Diverged {
            return Err(error(LoweringErrorKind::InvalidModel, span));
        }
        Ok(())
    }

    /// Only sequential blocks inherit an exit from their statements. Use a
    /// loop's own exit fact and never inspect a nested callable's body.
    fn branch_exits(&self, id: StatementId, body: &Statement) -> bool {
        match body {
            Statement::Block { elements } | Statement::ControlBody { elements } => {
                let statements = self.inputs.parsed.ast().statements();
                elements.iter().any(|&child| {
                    statements
                        .get(child)
                        .is_ok_and(|node| self.branch_exits(child, node.payload()))
                })
            }
            _ => self.inputs.statement_falls_through(id) == Some(false),
        }
    }
}

pub(in super::super) fn index_if_entry_drops(
    inputs: &super::super::RefineInputs<'_>,
) -> BTreeMap<(UnitExpressionId, usize), Vec<usize>> {
    if !inputs.callables.values().any(|callable| {
        callable.captures.iter().any(|capture| {
            capture.mode == lang_frontend::ownership_checking::ClosureCaptureMode::Shared
        })
    }) {
        return BTreeMap::new();
    }
    let drops = inputs.owned.drops();
    let candidates = inputs.drop_index.and_then(|index| {
        index.candidates(
            inputs.names,
            inputs.source_unit,
            inputs.scope_span()?,
            drops,
        )
    });
    let mut points = BTreeMap::<_, Vec<_>>::new();
    let mut index = |ordinal: usize| {
        if let UnitDropPoint::BranchEntry { control, branch } = drops[ordinal].point()
            && control.source_unit() == inputs.source_unit
        {
            points.entry((control, branch)).or_default().push(ordinal);
        }
    };
    if let Some(candidates) = candidates {
        candidates.into_iter().for_each(&mut index);
    } else {
        (0..drops.len()).for_each(index);
    }
    points
}
