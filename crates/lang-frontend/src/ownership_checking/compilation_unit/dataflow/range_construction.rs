//! source-qualified 新范围 metadata 的稳定根交付；不把签名当作 callee 返回证明。
use super::*;
use crate::ownership_checking::{BorrowBindingStorage, RangeUseFact, RangeUseSite};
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

/// Describes a use of the actual source loan without publishing a fact or
/// changing the source-qualified lookup. The handoff is separate and local.
pub(super) type StagedRangeUse = RangeUseFact<UnitExpressionId, UnitLoanTarget>;

/// Both currently qualified Range uses are committed under one guard.
pub(super) struct StagedSameBackingPair {
    pub(super) outer: UnitExpressionId,
    pub(super) control: UnitExpressionId,
    pub(super) guard: UnitExpressionId,
    pub(super) members: [StagedRangeUse; 2],
}

impl StagedSameBackingPair {
    pub(super) fn publish(
        self,
        checker: &mut Checker<'_>,
        proof: super::neutral_guard::NeutralGuard,
    ) -> bool {
        let [first, second] = &self.members;
        let [a, b] = [first.expression(), second.expression()];
        let root = match (first.origin(), second.origin()) {
            (UnitLoanTarget::Place(left), UnitLoanTarget::Place(right))
                if left == right && left.is_root() =>
            {
                left.root()
            }
            _ => return false,
        };
        let source = self.outer.source_unit();
        if source != checker.source_unit
            || root.source_unit() != source
            || a == b
            || !proof.proves(self.guard)
            || [self.control, self.guard, a, b]
                .iter()
                .any(|id| id.source_unit() != source)
            || first.site() != RangeUseSite::Call(self.outer)
            || second.site() != RangeUseSite::Call(self.outer)
            || checker.range_use_slots.contains_key(&a)
            || checker.range_use_slots.contains_key(&b)
        {
            return false;
        }
        let ast = checker.parsed.ast().expressions();
        let Ok(outer) = ast.get(self.outer.expression()) else {
            return false;
        };
        let crate::parser::Expression::Call { arguments, .. } = outer.payload() else {
            return false;
        };
        let [left, right, control] = arguments.as_slice() else {
            return false;
        };
        if [left.value, right.value, control.value]
            != [a.expression(), b.expression(), self.control.expression()]
        {
            return false;
        }
        let Ok(control) = ast.get(self.control.expression()) else {
            return false;
        };
        if !matches!(control.payload(), crate::parser::Expression::If { condition, .. } if *condition == self.guard.expression())
        {
            return false;
        }
        let upstream = |row: &StagedRangeUse| {
            let edge = row.upstream_source_loan()?;
            let local = row.source_loan();
            (local.call() == row.expression()
                && local.argument() == edge.call()
                && edge.call().source_unit() == source
                && edge.argument().source_unit() == source)
                .then_some(edge.call())
        };
        if upstream(first)
            .zip(upstream(second))
            .is_none_or(|(left, right)| left == right)
        {
            return false;
        }
        // No mutable state was touched until both rows and the single owned
        // proof checked. Publish in authored argument order.
        for row in self.members {
            checker.publish_range_use(row);
        }
        true
    }
}

/// Local only: the two already-checked operands await their one guard.
pub(super) struct PendingDirectRangePair {
    outer: UnitExpressionId,
    control: UnitExpressionId,
    guard: UnitExpressionId,
    loan_start: usize,
    delivery_start: usize,
    rows: [Option<StagedRangeUse>; 2],
    pub(super) proof: Option<super::neutral_guard::NeutralGuard>,
}

impl PendingDirectRangePair {
    pub(super) fn begin(checker: &Checker<'_>, outer: UnitExpressionId) -> Option<Self> {
        let (control, guard) = checker.paired_direct_guard(outer)?;
        Some(Self {
            outer,
            control,
            guard,
            loan_start: checker.loans.len(),
            delivery_start: checker.value_deliveries.len(),
            rows: [None, None],
            proof: None,
        })
    }

    pub(super) fn guard_for(
        &self,
        argument: ExpressionId,
    ) -> Option<(UnitExpressionId, UnitExpressionId)> {
        (self.control.expression() == argument).then_some((self.control, self.guard))
    }

    pub(super) fn stage(&mut self, index: usize, member: PendingRangeMember) {
        if let Some(slot) = self.rows.get_mut(index) {
            *slot = Some(member.into_staged_row());
        }
    }

    pub(super) fn settle(
        self,
        checker: &mut Checker<'_>,
        arguments: &[crate::parser::CallArgument],
        completed: bool,
        diagnostic_count: usize,
    ) -> Result<bool, OwnershipCheckingError> {
        if checker.diagnostics.len() == diagnostic_count
            && completed
            && let ([Some(first), Some(second)], Some(proof)) = (self.rows, self.proof)
            && (StagedSameBackingPair {
                outer: self.outer,
                control: self.control,
                guard: self.guard,
                members: [first, second],
            })
            .publish(checker, proof)
        {
            if checker
                .exact_true_comparison_guard(self.guard.expression())
                .is_some()
            {
                checker.paired_guard_receipts.insert(self.outer, self.guard);
            }
            return Ok(true);
        }
        checker.rollback_paired_direct_guard(
            self.outer,
            arguments,
            self.loan_start,
            self.delivery_start,
        )?;
        if checker.diagnostics.len() == diagnostic_count {
            let first = checker
                .borrowed_call_source(arguments[0].value)
                .unwrap_or(arguments[0].value);
            let span = checker.parsed.ast().expressions().get(first)?.span();
            checker.emit_borrow_binding_diagnostic(
                codes::UNSUPPORTED_BORROW_FLOW,
                "paired Range guard custody is not proven on both exits",
                span,
            )?;
        }
        Ok(false)
    }
}

/// Heterogeneous custody is kept separate: the left List produces a direct
/// BorrowCallUse while the right carrier produces a RangeUse.
pub(super) struct PendingMixedRangePair {
    outer: UnitExpressionId,
    control: UnitExpressionId,
    guard: UnitExpressionId,
    loan_start: usize,
    delivery_start: usize,
    pub(super) right: Option<StagedRangeUse>,
    pub(super) proof: Option<super::neutral_guard::NeutralGuard>,
}

impl PendingMixedRangePair {
    pub(super) fn begin(checker: &Checker<'_>, outer: UnitExpressionId) -> Option<Self> {
        let site = checker.mixed_site(outer)?;
        let same_backing = site.moves.is_none();
        if same_backing
            && !checker
                .active_same_backing_scope()
                .is_some_and(|scope| scope.consumer() == outer && scope.mixed())
        {
            return None;
        }
        let control = checker
            .parsed
            .ast()
            .expressions()
            .get(site.control.expression())
            .ok()?;
        let crate::parser::Expression::If { condition, .. } = control.payload() else {
            return None;
        };
        if !same_backing
            && !matches!(
                checker
                    .parsed
                    .ast()
                    .expressions()
                    .get(*condition)
                    .ok()?
                    .payload(),
                crate::parser::Expression::Name
            )
        {
            return None;
        }
        Some(Self {
            outer,
            control: site.control,
            guard: checker.neutral_guard_candidate(*condition)?.guard,
            loan_start: checker.loans.len(),
            delivery_start: checker.value_deliveries.len(),
            right: None,
            proof: None,
        })
    }

    pub(super) fn guard_for(
        &self,
        argument: ExpressionId,
    ) -> Option<(UnitExpressionId, UnitExpressionId)> {
        (self.control.expression() == argument).then_some((self.control, self.guard))
    }

    pub(super) fn stage_right(
        &self,
        checker: &Checker<'_>,
        index: usize,
        actual: ExpressionId,
    ) -> bool {
        index == 1
            && checker
                .mixed_site(self.outer)
                .is_some_and(|site| site.carrier == checker.unit_expression(actual))
    }

    pub(super) fn settle(
        self,
        checker: &mut Checker<'_>,
        left: Option<super::borrow_call_use::StagedBorrowCallUse>,
        arguments: &[crate::parser::CallArgument],
        completed: bool,
        diagnostic_count: usize,
    ) -> Result<bool, OwnershipCheckingError> {
        if checker.diagnostics.len() == diagnostic_count
            && completed
            && let (Some(left), Some(right), Some(proof)) = (left, self.right, self.proof)
            && proof.proves(self.guard)
            && let Some(site) = checker.mixed_site(self.outer)
            && let Some(list) = left.member_child_use(self.outer, site.left)
            && list.source_loan().call() == site.left
            && right.expression() == site.carrier
            && right.site() == RangeUseSite::Call(self.outer)
            && right.source_loan().call() == site.carrier
            && right.source_loan().argument() == site.upstream
            && right
                .upstream_source_loan()
                .is_some_and(|edge| edge.call() == site.upstream)
            && site.left != site.upstream
            && matches!((list.origin(), right.origin()),
                (UnitLoanTarget::Place(left), UnitLoanTarget::Place(right))
                    if left.is_root() && right.is_root()
                    && [left.root(), right.root()] == site.origins
                    && (left == right) == site.moves.is_none()
            )
            && !checker.range_use_slots.contains_key(&site.carrier)
            && !checker
                .return_borrow_candidates
                .contains_key(&(self.outer, site.left))
        {
            let same_backing = site.moves.is_none();
            left.publish(checker);
            checker.publish_range_use(right);
            if same_backing
                && checker
                    .exact_true_comparison_guard(self.guard.expression())
                    .is_some()
            {
                checker.paired_guard_receipts.insert(self.outer, self.guard);
            }
            return Ok(true);
        }
        checker.rollback_paired_direct_guard(
            self.outer,
            arguments,
            self.loan_start,
            self.delivery_start,
        )?;
        if checker.diagnostics.len() == diagnostic_count {
            let span = checker
                .parsed
                .ast()
                .expressions()
                .get(arguments[0].value)?
                .span();
            checker.emit_borrow_binding_diagnostic(
                codes::UNSUPPORTED_BORROW_FLOW,
                "mixed List and Range guard custody is not proven on both exits",
                span,
            )?;
        }
        Ok(false)
    }
}

/// This member's two current loans were transferred into the actual
/// outer invocation. No admissibility comes from the guard or public index.
pub(super) struct PendingRangeMember {
    row: StagedRangeUse,
    loan_start: usize,
}

impl PendingRangeMember {
    pub(super) fn new(row: StagedRangeUse, loan_start: usize) -> Self {
        Self { row, loan_start }
    }

    pub(super) fn live_root(
        &self,
        checker: &Checker<'_>,
        contract: UnitCallArgumentOwnershipContract,
        state: &State,
    ) -> Option<UnitLoanTarget> {
        let call = contract.call();
        let argument = contract.argument();
        let source = self.row.source_loan();
        let upstream = self.row.upstream_source_loan()?;
        let UnitLoanTarget::Place(root) = self.row.origin() else {
            return None;
        };
        if contract.kind() != UnitCallArgumentOwnershipKind::SharedLoan
            || contract.crosses_thread()
            || self.row.site() != RangeUseSite::Call(call)
            || self.row.expression() != argument
            || source.call() != argument
            || source.argument() != upstream.call()
            || !root.is_root()
            || root.root().source_unit() != checker.source_unit
            || [call, argument, upstream.call(), upstream.argument()]
                .iter()
                .any(|id| id.source_unit() != checker.source_unit)
        {
            return None;
        }
        let unique_current =
            |edge: crate::ownership_checking::BorrowSourceLoan<UnitExpressionId>| {
                let mut candidates =
                    checker.loans.get(self.loan_start..)?.iter().filter(|row| {
                        row.call() == edge.call() && row.argument() == edge.argument()
                    });
                let fact = candidates.next()?;
                (candidates.next().is_none()
                    && fact.kind() == LoanKind::Shared
                    && fact.target() == self.row.origin())
                .then_some(fact.begin_span())
            };
        let [carrier, producer] = [unique_current(source)?, unique_current(upstream)?];
        let active =
            |begin| {
                state.loans.iter().filter(|loan| {
            loan.owner == ActiveLoanOwner::Call(call) && loan.kind == LoanKind::Shared
                && !loan.reserved && loan.origin == begin
                && matches!(&loan.target, ActiveLoanTarget::Place(actual) if actual == root)
        }).count() == 1
            };
        (carrier != producer && active(carrier) && active(producer))
            .then(|| self.row.origin().clone())
    }

    pub(super) fn into_staged_row(self) -> StagedRangeUse {
        self.row
    }

    pub(super) fn publish(self, checker: &mut Checker<'_>) {
        checker.publish_range_use(self.row);
    }
}

impl Checker<'_> {
    /// The same-backing mixed lane does not have two Range rows. Authenticate
    /// only its real right carrier through the pending Range acquisition path;
    /// the left List continues to use its separate BorrowCallUse contract.
    pub(super) fn requires_private_range_member(
        &self,
        call: UnitExpressionId,
        index: usize,
        carrier: ExpressionId,
    ) -> bool {
        let Some(scope) = self
            .active_same_backing_scope()
            .filter(|scope| scope.consumer() == call)
        else {
            return false;
        };
        if !scope.mixed() {
            return index < 2;
        }
        index == 1
            && self.mixed_site(call).is_some_and(|site| {
                site.moves.is_none() && site.carrier == self.unit_expression(carrier)
            })
    }
}

impl Checker<'_> {
    pub(super) fn acquire_pending_range_member(
        &mut self,
        contract: UnitCallArgumentOwnershipContract,
        copy_to_nullable: bool,
        next: &mut State,
        member: PendingRangeMember,
        (pair, mixed): (
            Option<&mut PendingDirectRangePair>,
            Option<&mut PendingMixedRangePair>,
        ),
        index: usize,
    ) -> Result<(), OwnershipCheckingError> {
        let diagnostics = self.diagnostics.len();
        self.apply_contract_with_range_member(contract, copy_to_nullable, next, &member)?;
        if self.diagnostics.len() == diagnostics {
            if let Some(pair) = pair {
                pair.stage(index, member);
            } else if let Some(mixed) = mixed {
                mixed.right = Some(member.into_staged_row());
            } else {
                member.publish(self);
            }
        }
        Ok(())
    }
}

impl Checker<'_> {
    pub(super) fn record_range_use(
        &mut self,
        expression: ExpressionId,
        site: crate::ownership_checking::RangeUseSite<UnitExpressionId>,
        loan_start: usize,
    ) -> Option<RangeSourceHandoff> {
        let (fact, handoff) = self.stage_range_use(expression, site, loan_start)?;
        self.publish_range_use(fact);
        Some(handoff)
    }

    pub(super) fn stage_range_use(
        &self,
        expression: ExpressionId,
        site: RangeUseSite<UnitExpressionId>,
        loan_start: usize,
    ) -> Option<(StagedRangeUse, RangeSourceHandoff)> {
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
        Some((
            RangeUseFact {
                expression: call,
                source_loan: crate::ownership_checking::BorrowSourceLoan { call, argument },
                upstream_source: upstream.map(|loan| loan.source),
                origin: loan.target().clone(),
                site,
            },
            RangeSourceHandoff {
                call,
                begin: loan.begin_span(),
                upstream_begin: upstream.map(|loan| loan.begin),
            },
        ))
    }

    pub(super) fn publish_range_use(&mut self, fact: StagedRangeUse) {
        self.range_use_slots
            .entry(fact.expression())
            .or_insert(self.borrow_results.range_uses.len());
        self.borrow_results.range_uses.push(fact);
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
