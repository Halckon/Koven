//! Body-local ownership 控制流状态与保守合并。

use std::collections::{BTreeMap, BTreeSet};

use crate::{
    name_resolution::UnitSymbolId,
    source::Span,
    type_checking::{UnitExpressionId, UnitStatementId},
};

use super::{LoanKind, UnitOwnershipPlace};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ActiveLoan {
    pub(super) owner: ActiveLoanOwner,
    pub(super) target: ActiveLoanTarget,
    pub(super) kind: LoanKind,
    pub(super) reserved: bool,
    pub(super) origin: Span,
}

impl ActiveLoan {
    pub(super) fn conflicts_with(&self, access: AccessKind) -> bool {
        use crate::ownership_checking::loan_conflict_kernel::{
            LoanAccessKind, access_conflicts_with_loan,
        };
        let access = match access {
            AccessKind::Read => LoanAccessKind::Read,
            AccessKind::Move => LoanAccessKind::Move,
            AccessKind::Mutation => LoanAccessKind::Mutation,
            AccessKind::SharedLoan => LoanAccessKind::SharedLoan,
            AccessKind::ExclusiveLoan => LoanAccessKind::ExclusiveLoan,
        };
        access_conflicts_with_loan(access, self.kind, self.reserved)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ActiveLoanOwner {
    Call(UnitExpressionId),
    /// 比较或拼接的操作数，保持到运算完成；插值借用的元素保持到整个字符串完成。
    BinaryRead(UnitExpressionId),
    /// `when` 主体，保持到每个候选表达式求值结束。
    WhenSubject(UnitExpressionId),
    BorrowBinding(UnitSymbolId),
    Closure(UnitExpressionId),
    IterationSource(UnitStatementId),
    IterationElement(UnitStatementId),
    MapIterationBinding {
        statement: UnitStatementId,
        source: UnitExpressionId,
        component: crate::ownership_checking::MapIterationComponent,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum ActiveLoanTarget {
    Place(UnitOwnershipPlace),
    This,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct CaptureRestriction {
    pub(super) origin: Span,
    pub(super) exclusive_assignment: Option<Span>,
    pub(super) write_allowed: bool,
    pub(super) owned_environment: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct State {
    pub(super) loop_escape_shadow: super::escape_witness::LoopEscapeShadow,
    pub(super) escape_witnesses: super::escape_witness::EscapeWitnessSlot,
    pub(super) origins: crate::ownership_checking::callable_provenance::graph::OriginState<
        UnitSymbolId,
        crate::ownership_checking::UnitCallableOrigin,
    >,
    pub(super) moved: BTreeMap<UnitSymbolId, Span>,
    pub(super) this_moved: Option<Span>,
    pub(super) loans: Vec<ActiveLoan>,
    /// 由外到内，正在求值下标的投影接收者。
    pub(super) index_receivers: Vec<super::index_receiver::IndexReceiver>,
    pub(super) selected_range_transport:
        Option<super::inline_range_custody::nested_range_binding::Transport>,
    pub(super) closures: BTreeMap<UnitSymbolId, BTreeSet<UnitExpressionId>>,
    pub(super) closure_results: BTreeMap<UnitExpressionId, BTreeSet<UnitExpressionId>>,
    /// Freeze captured environments at formation; later source rebinding cannot change them.
    pub(super) closure_captures: BTreeMap<UnitExpressionId, BTreeSet<UnitExpressionId>>,
    /// Keep the old closure environment alive until the whole replacement RHS completes.
    pub(super) replacements: Vec<UnitSymbolId>,
    /// 最后一次按名使用时仍被借用结果指向的闭包绑定；借用结束后才释放其环境。
    pub(super) borrowed_closures: BTreeSet<UnitSymbolId>,
    /// Evaluated callees and arguments retain their environments until the call finishes.
    pub(super) pending_closure_calls: BTreeMap<UnitExpressionId, BTreeSet<UnitExpressionId>>,
    pub(super) non_owning: BTreeMap<UnitSymbolId, Span>,
    pub(super) borrow_bindings: BTreeMap<UnitSymbolId, UnitOwnershipPlace>,
    pub(super) immutable_captures: BTreeMap<UnitSymbolId, CaptureRestriction>,
}

impl State {
    pub(super) fn immutable_capture_origin(&self, symbol: UnitSymbolId) -> Option<Span> {
        self.immutable_captures
            .get(&symbol)
            .map(|capture| capture.origin)
    }

    pub(super) fn closure_tree(
        &self,
        roots: impl IntoIterator<Item = UnitExpressionId>,
    ) -> BTreeSet<UnitExpressionId> {
        let mut pending = roots.into_iter().collect::<Vec<_>>();
        let mut seen = BTreeSet::new();
        while let Some(closure) = pending.pop() {
            if seen.insert(closure)
                && let Some(captured) = self.closure_captures.get(&closure)
            {
                pending.extend(captured);
            }
        }
        seen
    }
}

#[derive(Default)]
pub(super) struct Flows {
    pub(super) next: Option<State>,
    // Most expressions only fall through. Store actual abrupt states out of
    // line so every recursive frame does not reserve two unused full states.
    pub(super) breaks: Option<Box<State>>,
    pub(super) continues: Option<Box<State>>,
}

impl Flows {
    pub(super) fn next(state: State) -> Self {
        Self {
            next: Some(state),
            ..Self::default()
        }
    }

    pub(super) fn merge(&mut self, other: Self) {
        merge_optional_state(&mut self.next, other.next);
        merge_jump_state(&mut self.breaks, other.breaks);
        merge_jump_state(&mut self.continues, other.continues);
    }

    pub(super) fn tagged_states_mut(&mut self) -> [(Option<&mut State>, bool); 3] {
        [
            (self.next.as_mut(), true),
            (self.breaks.as_deref_mut(), false),
            (self.continues.as_deref_mut(), false),
        ]
    }

    pub(super) fn states_mut(&mut self) -> impl Iterator<Item = &mut State> {
        self.tagged_states_mut()
            .into_iter()
            .filter_map(|(state, _)| state)
    }
}

fn merge_jump_state(target: &mut Option<Box<State>>, source: Option<Box<State>>) {
    let Some(source) = source else { return };
    if let Some(target) = target {
        merge_state(target, *source);
    } else {
        *target = Some(source);
    }
}

pub(super) fn merge_optional_state(target: &mut Option<State>, source: Option<State>) {
    let Some(source) = source else {
        return;
    };
    if let Some(target) = target {
        merge_state(target, source);
    } else {
        *target = Some(source);
    }
}

pub(super) fn merge_state(target: &mut State, source: State) {
    if target.selected_range_transport != source.selected_range_transport {
        target.selected_range_transport = None;
    }
    target.origins.merge(&source.origins);
    target.escape_witnesses.merge(source.escape_witnesses);
    target.loop_escape_shadow.merge(source.loop_escape_shadow);
    target.publish_loop_escape_shadow();
    for (closure, captured) in source.closure_captures {
        target
            .closure_captures
            .entry(closure)
            .or_default()
            .extend(captured);
    }
    for (call, origins) in source.pending_closure_calls {
        target
            .pending_closure_calls
            .entry(call)
            .or_default()
            .extend(origins);
    }
    // A loan live on any reachable incoming edge must still constrain later access.
    // In particular, a branch-selected closure may retain a shared loan until activation.
    for loan in source.loans {
        if !target.loans.contains(&loan) {
            target.loans.push(loan);
        }
    }
    target.merge_index_receivers(source.index_receivers);
    for (symbol, origins) in source.closures {
        target.closures.entry(symbol).or_default().extend(origins);
    }
    target.borrowed_closures.extend(source.borrowed_closures);
    for (expression, origins) in source.closure_results {
        target
            .closure_results
            .entry(expression)
            .or_default()
            .extend(origins);
    }
    target
        .borrow_bindings
        .retain(|symbol, origin| source.borrow_bindings.get(symbol) == Some(origin));
    target
        .non_owning
        .retain(|symbol, origin| source.non_owning.get(symbol) == Some(origin));
    target
        .immutable_captures
        .retain(|symbol, origin| source.immutable_captures.get(symbol) == Some(origin));
    for (symbol, origin) in source.moved {
        target
            .moved
            .entry(symbol)
            .and_modify(|current| {
                if origin.start() < current.start() {
                    *current = origin;
                }
            })
            .or_insert(origin);
    }
    target.this_moved = match (target.this_moved, source.this_moved) {
        (Some(left), Some(right)) => Some(if left.start() <= right.start() {
            left
        } else {
            right
        }),
        (Some(origin), None) | (None, Some(origin)) => Some(origin),
        (None, None) => None,
    };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ExpressionUse {
    Read,
    Consume { parameter_span: Option<Span> },
    Place { parameter_span: Option<Span> },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum AccessKind {
    Read,
    Move,
    Mutation,
    SharedLoan,
    ExclusiveLoan,
}

#[derive(Default)]
pub(super) struct CheckerTestState {
    pub(super) named_direct_requested: bool,
    pub(super) direct_plan: Option<(
        Box<super::drop_planner::direct_replacement::Receipt>,
        super::Diagnostic,
    )>,
    pub(super) rotation: Option<Box<super::rotation_candidate::Retention>>,
    #[cfg(test)]
    pub(super) last_use_binding_visits: std::cell::Cell<usize>,
    pub(super) conditional_break_requested: bool,
    pub(super) conditional_break_pending: Option<Box<super::conditional_break::Pending>>,
    pub(super) finite_mode: Option<super::finite_mode::CheckerMode>,
    pub(super) selected_owned_loop:
        Option<Box<super::drop_planner::finite_selected_loop_plan::Collector>>,
}
