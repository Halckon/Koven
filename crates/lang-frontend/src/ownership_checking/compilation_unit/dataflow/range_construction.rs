//! source-qualified 新范围 metadata 的稳定根交付；不把签名当作 callee 返回证明。
use super::*;
use crate::ownership_checking::BorrowBindingStorage;
use crate::type_checking::{CallableResultSource, IntrinsicTypeConstructor, UnitTypeKind};

/// The active loans established during this evaluation, not older rows for the same syntax.
pub(super) struct RangeSourceHandoff {
    call: UnitExpressionId,
    begin: Span,
    upstream_begin: Option<Span>,
}

impl RangeSourceHandoff {
    // A prefix jump has no descriptor to transfer; only continue the actual loans on next.
    pub(super) fn continue_to(self, owner: ActiveLoanOwner, flows: &mut Flows) {
        if let Some(state) = flows.next.as_mut() {
            for loan in &mut state.loans {
                if loan.owner == ActiveLoanOwner::Call(self.call)
                    && (loan.origin == self.begin || Some(loan.origin) == self.upstream_begin)
                {
                    loan.owner = owner;
                }
            }
        }
    }
}

impl Checker<'_> {
    pub(super) fn record_range_use(
        &mut self,
        expression: ExpressionId,
        site: crate::ownership_checking::RangeUseSite<UnitExpressionId>,
        loan_start: usize,
    ) -> Option<RangeSourceHandoff> {
        let argument = self.borrowed_call_source(expression)?;
        let call = self.unit_expression(expression);
        let argument = self.unit_expression(argument);
        let loan = self.loans.get(loan_start..)?.iter().find(|loan| {
            loan.call() == call
                && loan.argument() == argument
                && loan.kind() == crate::ownership_checking::LoanKind::Shared
        })?;
        let upstream = self.inline_range.as_ref().and_then(|scope| {
            use super::inline_range_custody::Destination;
            use crate::ownership_checking::RangeUseSite;
            let matches_destination = match (scope.destination, site) {
                (Destination::Call(consumer), RangeUseSite::Call(actual)) => {
                    self.unit_expression(consumer) == actual
                }
                (Destination::Iteration, RangeUseSite::Iteration) => true,
                _ => false,
            };
            if scope.carrier != expression || !matches_destination {
                return None;
            }
            scope.loan.as_ref()
        });
        self.range_use_slots
            .entry(call)
            .or_insert(self.borrow_results.range_uses.len());
        self.borrow_results
            .range_uses
            .push(crate::ownership_checking::RangeUseFact {
                expression: call,
                source_loan: crate::ownership_checking::BorrowSourceLoan { call, argument },
                upstream_source: upstream.map(|loan| loan.source),
                origin: loan.target().clone(),
                site,
            });
        Some(RangeSourceHandoff {
            call,
            begin: loan.begin_span(),
            upstream_begin: upstream.map(|loan| loan.begin),
        })
    }

    pub(super) fn range_use(
        &self,
        expression: ExpressionId,
    ) -> Option<
        &crate::ownership_checking::RangeUseFact<
            crate::type_checking::UnitExpressionId,
            crate::ownership_checking::UnitLoanTarget,
        >,
    > {
        let expression = self.unit_expression(expression);
        let slot = *self.range_use_slots.get(&expression)?;
        self.borrow_results
            .range_uses
            .get(slot)
            .filter(|fact| fact.expression() == expression)
    }

    pub(super) fn rollback_range_uses(&mut self, len: usize) {
        let uses = &mut self.borrow_results.range_uses;
        // The index names the first occurrence. Removing a later duplicate
        // must not revoke an earlier fact kept by the transaction.
        for (offset, fact) in uses[len..].iter().enumerate() {
            let key = fact.expression();
            if self.range_use_slots.get(&key) == Some(&(len + offset)) {
                self.range_use_slots.remove(&key);
            }
        }
        uses.truncate(len);
    }
    pub(super) fn is_range_return_expression(&self, expression: ExpressionId) -> bool {
        self.borrow_results
            .range_returns
            .iter()
            .any(|fact| fact.expression() == self.unit_expression(expression))
    }
    pub(super) fn range_call_is_proven(
        &self,
        call: &crate::type_checking::UnitCallDescriptor,
    ) -> bool {
        if self
            .typed
            .diagnostic_range_construction(call.expression())
            .is_some()
        {
            return true;
        }
        if !matches!(call.result_source(), CallableResultSource::Carrier(_)) {
            return false;
        }
        let Some(signature) =
            crate::ownership_checking::compilation_unit::contracts::source_callable_signature(
                self.typed,
                call.target(),
            )
        else {
            return false;
        };
        self.range_producers.contains(&signature.name_span())
    }
    pub(super) fn range_expression_is_proven(&self, expression: ExpressionId) -> bool {
        self.typed
            .call(self.unit_expression(expression))
            .is_some_and(|call| self.range_call_is_proven(call))
    }

    pub(super) fn range_binding_storage(
        &self,
        initializer: ExpressionId,
        call: Option<ExpressionId>,
    ) -> BorrowBindingStorage {
        if call
            .and_then(|id| self.typed.call(self.unit_expression(id)))
            .is_some_and(|c| self.range_call_is_proven(c))
        {
            return BorrowBindingStorage::NewRangeDescriptor;
        }
        if self
            .typed
            .expression_type(self.unit_expression(initializer))
            .is_some_and(|ty| {
                matches!(
                    self.typed.types().get(ty),
                    Some(UnitTypeKind::Intrinsic {
                        constructor: IntrinsicTypeConstructor::View,
                        ..
                    })
                )
            })
        {
            return BorrowBindingStorage::BorrowedCarrierMetadata;
        }
        BorrowBindingStorage::BorrowedStorage
    }

    pub(super) fn check_range_call_use(
        &mut self,
        expression: ExpressionId,
        owned: bool,
    ) -> Result<bool, OwnershipCheckingError> {
        let Some(call) = self.typed.call(self.unit_expression(expression)) else {
            return Ok(false);
        };
        let CallableResultSource::Carrier(contract) = call.result_source() else {
            return Ok(false);
        };
        if self.range_call_is_proven(call) && !owned && self.allowed_borrow_call == Some(expression)
        {
            return Ok(true);
        }
        let mut diagnostic = Diagnostic::new(
            self.sources,
            Severity::Error,
            codes::catalog()?.resolve(codes::UNSUPPORTED_BORROW_FLOW)?,
            "range delivery requires a proven producer and a stable binding or return continuation",
            self.parsed.ast().expressions().get(expression)?.span(),
        )?;
        diagnostic.add_label(
            self.sources,
            contract.marker_span(),
            "range delivery source contract",
        )?;
        self.diagnostics.push(diagnostic);
        Ok(true)
    }
}
