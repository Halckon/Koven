//! 循环体只按入口状态检查一次；这里补查上一轮形成、经回边存活的共享捕获。
//!
//! 体内新建并存入外层绑定的闭包，其环境 loan 在入口状态中不存在，因此单次检查看不到
//! 下一轮对被捕获存储的写入，也看不到经 `break` 离开后的写入。
use std::collections::BTreeSet;

use super::{
    AccessKind, ActiveLoan, ActiveLoanOwner, ActiveLoanTarget, Checker, Flows, LoanKind,
    OwnershipCheckingError, State,
};
use crate::{
    ast::StatementId,
    diagnostic::{Diagnostic, Severity},
    name_resolution::{SymbolKind, UnitSymbolId},
    ownership_checking::UnitClosureCaptureSource,
    parser::{Expression, Statement},
    source::Span,
};

/// 循环内一次与共享 loan 冲突的访问，以及当时仍被持有的闭包环境。
pub(super) struct LoopAccess {
    target: ActiveLoanTarget,
    access: AccessKind,
    span: Span,
    state: State,
}

/// 下一轮入口处由 `holder` 持有的一条新捕获 loan。
struct Carried {
    holder: UnitSymbolId,
    loan: ActiveLoan,
}

impl Checker<'_> {
    /// 每次获准的访问都经过这里：先登记对下标接收者的改写，再记录循环内、
    /// 可能与某个闭包的共享捕获冲突的访问；其余访问没有额外成本。
    pub(super) fn record_loop_access(
        &mut self,
        target: ActiveLoanTarget,
        access: AccessKind,
        span: Span,
        state: &mut State,
    ) {
        self.note_index_receiver_write(&target, access, span, state);
        if self.capture_index.is_empty()
            || !matches!(
                access,
                AccessKind::Move | AccessKind::Mutation | AccessKind::ExclusiveLoan
            )
            || matches!(&target, ActiveLoanTarget::Place(place)
                if self.symbol_kind(place.root()) != Some(SymbolKind::Field)
                    && !self.capture_index.captures_symbol(place.root()))
            || !self.loop_spans.contains(self.parsed, span)
        {
            return;
        }
        self.loop_accesses.push(LoopAccess {
            target,
            access,
            span,
            state: state.clone(),
        });
    }

    /// 用回边上的新捕获重放循环内的访问，并让 `break` 出口看到仍被持有的新环境。
    pub(super) fn check_loop_carried_captures(
        &mut self,
        statement: StatementId,
        body: StatementId,
        entry: &State,
        flows: &mut Flows,
    ) -> Result<(), OwnershipCheckingError> {
        if self.capture_index.is_empty() {
            return Ok(());
        }
        let body_span = self.parsed.ast().statements().get(body)?.span();
        let mut carried: Vec<Carried> = Vec::new();
        for state in [flows.next.as_ref(), flows.continues.as_deref()]
            .into_iter()
            .flatten()
        {
            for (&holder, origins) in &state.closures {
                if self.symbol_span(holder)?.start() >= body_span.start()
                    || !self.statement_live_after[body.index()].contains(&holder)
                {
                    continue;
                }
                let prior =
                    entry.closure_tree(entry.closures.get(&holder).into_iter().flatten().copied());
                let current = state.closure_tree(origins.iter().copied());
                carried.extend(
                    state
                        .loans
                        .iter()
                        .filter(|loan| {
                            loan.kind == LoanKind::Shared
                                && matches!(loan.owner, ActiveLoanOwner::Closure(lambda)
                                    if current.contains(&lambda) && !prior.contains(&lambda))
                        })
                        .map(|loan| Carried {
                            holder,
                            loan: loan.clone(),
                        }),
                );
            }
        }
        if carried.is_empty() {
            return Ok(());
        }
        // while 条件每轮重新求值；for 的来源只求值一次，不属于重复区域。
        let repeated = match self.parsed.ast().statements().get(statement)?.payload() {
            Statement::While { .. } => self.parsed.ast().statements().get(statement)?.span(),
            _ => body_span,
        };
        let mut conflicts: Vec<(Span, Span, bool)> = Vec::new();
        for event in &self.loop_accesses {
            if event.span.source_id() != repeated.source_id()
                || event.span.start() < repeated.start()
                || event.span.end() > repeated.end()
                || conflicts.iter().any(|(span, _, _)| *span == event.span)
            {
                continue;
            }
            let live = self.live_at_loop_access(event.span)?;
            if let Some(conflict) = carried.iter().find(|carried| {
                self.targets_overlap(&event.target, &carried.loan.target)
                    && carried.loan.conflicts_with(event.access)
                    && self.may_hold_incoming(carried.holder, entry, &event.state, &live)
            }) {
                conflicts.push((
                    event.span,
                    conflict.loan.origin,
                    entry.closures.contains_key(&conflict.holder),
                ));
            }
        }
        for (span, origin, exact) in conflicts {
            // 入口闭包来源未知时，无法区分“仍是入口值”和“本轮已改写”，只作保守拒绝。
            let (code, message) = if exact {
                (
                    self.codes.loan_conflict,
                    "access conflicts with a closure capture from the previous loop iteration",
                )
            } else {
                (
                    crate::diagnostic::codes::catalog()?
                        .resolve(crate::diagnostic::codes::UNSUPPORTED_BORROW_FLOW)?,
                    "closure capture carried across a loop iteration is not proven to end before this access",
                )
            };
            let mut diagnostic =
                Diagnostic::new(self.sources, Severity::Error, code, message, span)?;
            diagnostic.add_label(self.sources, origin, "conflicting loan starts here")?;
            self.diagnostics.push(diagnostic);
        }
        self.carry_captures_into_breaks(statement, entry, flows, &carried);
        Ok(())
    }

    /// 后续轮次的 `break` 可能仍持有上一轮的新环境；把它并入仍引用入口值的绑定。
    fn carry_captures_into_breaks(
        &self,
        statement: StatementId,
        entry: &State,
        flows: &mut Flows,
        carried: &[Carried],
    ) {
        let Some(exit) = flows.breaks.as_deref_mut() else {
            return;
        };
        let live = &self.statement_live_after[statement.index()];
        for state in [flows.next.as_ref(), flows.continues.as_deref()]
            .into_iter()
            .flatten()
        {
            for Carried { holder, loan } in carried {
                let Some(origins) = state.closures.get(holder) else {
                    continue;
                };
                if !state.loans.contains(loan)
                    || !self.may_hold_incoming(*holder, entry, exit, live)
                {
                    continue;
                }
                match entry.closures.get(holder) {
                    Some(incoming) => {
                        for held in exit
                            .closures
                            .values_mut()
                            .chain(exit.closure_captures.values_mut())
                        {
                            if !held.is_disjoint(incoming) {
                                held.extend(origins);
                            }
                        }
                    }
                    None => exit.closures.entry(*holder).or_default().extend(origins),
                }
                for lambda in state.closure_tree(origins.iter().copied()) {
                    if let Some(captured) = state.closure_captures.get(&lambda) {
                        exit.closure_captures
                            .entry(lambda)
                            .or_default()
                            .extend(captured);
                    }
                }
                if !exit.loans.contains(loan) {
                    exit.loans.push(loan.clone());
                }
            }
        }
    }

    /// `state` 处是否还有活跃绑定或未完成的调用持有 `holder` 进入本轮时的闭包值。
    fn may_hold_incoming(
        &self,
        holder: UnitSymbolId,
        entry: &State,
        state: &State,
        live: &BTreeSet<UnitSymbolId>,
    ) -> bool {
        let held = state.closure_tree(
            state
                .closures
                .iter()
                .filter(|(symbol, _)| live.contains(symbol))
                .flat_map(|(_, origins)| origins)
                .chain(state.pending_closure_calls.values().flatten())
                .copied(),
        );
        match entry.closures.get(&holder) {
            Some(incoming) => !held.is_disjoint(incoming),
            None => {
                live.contains(&holder)
                    || held.iter().any(|lambda| {
                        self.capture_index.for_lambda(*lambda).any(|(_, capture)| {
                            capture.source() == UnitClosureCaptureSource::Symbol(holder)
                        })
                    })
            }
        }
    }

    fn targets_overlap(&self, access: &ActiveLoanTarget, loan: &ActiveLoanTarget) -> bool {
        let is_field = |target: &ActiveLoanTarget| match target {
            ActiveLoanTarget::This => true,
            ActiveLoanTarget::Place(place) => {
                self.symbol_kind(place.root()) == Some(SymbolKind::Field)
            }
        };
        match (access, loan) {
            (ActiveLoanTarget::Place(access), ActiveLoanTarget::Place(loan)) => {
                loan.overlaps(access)
            }
            _ => is_field(access) && is_field(loan),
        }
    }

    /// 访问生效时仍会被读取的绑定。赋值在右值之后提交；实参 loan 还要跨过同一调用的后续操作数。
    fn live_at_loop_access(
        &self,
        access: Span,
    ) -> Result<BTreeSet<UnitSymbolId>, OwnershipCheckingError> {
        let expressions = self.parsed.ast().expressions();
        let encloses = |outer: Span| {
            outer.source_id() == access.source_id()
                && outer.start() <= access.start()
                && access.end() <= outer.end()
        };
        // 捕获在闭包形成时生效，捕获引用本身位于闭包体内，取最外层闭包的位置。
        let formed = expressions
            .iter()
            .filter(|(_, node)| {
                matches!(node.payload(), Expression::Lambda { .. })
                    && encloses(node.span())
                    && self.loop_spans.contains(self.parsed, node.span())
            })
            .max_by_key(|(_, node)| node.span().end() - node.span().start());
        if let Some((lambda, _)) = formed {
            return Ok(self.expression_live_after[lambda.index()].clone());
        }
        for (assignment, node) in expressions.iter() {
            if let Expression::Assignment { target, .. } = node.payload()
                && expressions.get(*target)?.span() == access
            {
                return Ok(self.expression_live_after[assignment.index()].clone());
            }
        }
        let Some((container, node)) = expressions
            .iter()
            .filter(|(_, node)| encloses(node.span()))
            .min_by_key(|(_, node)| node.span().end() - node.span().start())
        else {
            return Ok(BTreeSet::new());
        };
        let outer = node.span();
        let mut live = self.expression_live_after[container.index()].clone();
        for (operand, node) in expressions.iter() {
            if node.span().start() >= access.start() && node.span().end() <= outer.end() {
                live.extend(self.expression_live_after[operand.index()].iter().copied());
            }
        }
        Ok(live)
    }
}
