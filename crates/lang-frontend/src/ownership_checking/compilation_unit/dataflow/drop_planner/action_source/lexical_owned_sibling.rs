//! Observe one actual lexical replacement, without changing Planner execution.
use super::super::{DropPlanner, OwnedValue, ValueState};
use super::normal_direct_sibling::{NormalDirectSibling, expression, name};
use super::*;
use crate::ownership_checking::{
    BorrowBindingStorage, LoanKind, UnitDropTarget, UnitLoanTarget,
    borrow_result::LexicalAliasReplacement,
};
use crate::parser::{AssignmentOperator, Expression, Statement};
use crate::type_checking::{
    BuiltinType, CallableResultSource, IntrinsicTypeConstructor, ParameterMode, UnitCallTarget,
    UnitExpressionId, UnitStatementId, UnitTypeKind,
};
use crate::{
    ast::{ExpressionId, StatementId},
    name_resolution::SymbolKind,
};

type Receipt = LexicalAliasReplacement<UnitExpressionId, UnitSymbolId>;

#[derive(Default)]
pub(in super::super) struct Tracker {
    frame: Option<(UnitStatementId, UnitStatementId)>,
    child: Option<(UnitStatementId, UnitStatementId)>,
    split: Option<Box<Split>>,
    resume: Option<Resume>,
    pub(in super::super) complete: Vec<Receipt>,
}

#[derive(Clone, Copy)]
struct Arm {
    assignment: UnitExpressionId,
    rhs: UnitExpressionId,
    read_old: UnitExpressionId,
    target: crate::name_resolution::DeclarationId,
}

struct Split {
    control: UnitExpressionId,
    bindings: [UnitSymbolId; 2],
    old: OwnedValue,
    backing: OwnedValue,
    arms: [Arm; 2],
    observing: Option<(usize, ActionHandle)>,
    installed: [Option<OwnedValue>; 2],
}

struct Resume {
    normal: NormalDirectSibling,
    control: UnitExpressionId,
    bindings: [UnitSymbolId; 2],
}

fn value(state: &ValueState, root: UnitSymbolId) -> Option<&OwnedValue> {
    state.position(root).map(|position| &state.values[position])
}

fn arm(
    planner: &DropPlanner<'_, '_>,
    body: StatementId,
    child: UnitSymbolId,
    backing: UnitSymbolId,
) -> Option<(UnitSymbolId, Arm)> {
    let checker = planner.checker;
    let ast = checker.parsed.ast();
    let Statement::ControlBody { elements } = ast.statements().get(body).ok()?.payload() else {
        return None;
    };
    let [only] = elements.as_slice() else {
        return None;
    };
    let assignment = checker.unit_expression(expression(planner, *only)?);
    let typed = checker.typed.assignment(assignment)?;
    if typed.operator() != AssignmentOperator::Assign || !typed.falls_through() {
        return None;
    }
    let root = name(planner, typed.target().expression())?;
    let UnitTypeKind::Intrinsic {
        constructor: IntrinsicTypeConstructor::List,
        arguments: members,
    } = checker.typed.types().get(typed.target_type())?
    else {
        return None;
    };
    let [member] = members.as_slice() else {
        return None;
    };
    if root == backing
        || checker.typed.types().get(*member) != Some(&UnitTypeKind::Builtin(BuiltinType::String))
        || checker.typed.symbol_type(backing) != Some(typed.target_type())
        || checker.symbol_kind(root) != Some(SymbolKind::Variable)
        || !planner.is_observable_owned_loan_root(root)
    {
        return None;
    }
    let rhs = typed.value();
    let Expression::Call { arguments, .. } =
        ast.expressions().get(rhs.expression()).ok()?.payload()
    else {
        return None;
    };
    let [alias, spare, label] = arguments.as_slice() else {
        return None;
    };
    if name(planner, alias.value)? != child
        || name(planner, spare.value)? != root
        || arguments
            .iter()
            .any(|arg| arg.mode_marker.is_some() || arg.named_prefix.is_some())
        || !matches!(ast.expressions().get(label.value).ok()?.payload(),
            Expression::String { parts } if !parts.is_empty() && parts.iter().all(|part| matches!(part, crate::parser::StringPart::Text(_))))
    {
        return None;
    }
    let call = checker.typed.call(rhs)?;
    let UnitCallTarget::Declaration(target) = call.target() else {
        return None;
    };
    if call.receiver().is_some()
        || call.aborts()
        || !call.instance().type_arguments().is_empty()
        || call.result_source() != CallableResultSource::Owned
        || call.return_type() != typed.target_type()
        || call.arguments().len() != 3
        || call.arguments().iter().enumerate().any(|(index, arg)| {
            arg.mode() != ParameterMode::Borrow
                || arg.argument_index() != index
                || arg.parameter_index() != index
                || arg.crosses_thread()
        })
    {
        return None;
    }
    Some((
        root,
        Arm {
            assignment,
            rhs,
            read_old: checker.unit_expression(spare.value),
            target,
        },
    ))
}

pub(in super::super) fn start_if(
    planner: &mut DropPlanner<'_, '_>,
    control: ExpressionId,
    condition: ExpressionId,
    branches: (StatementId, Option<StatementId>),
    outcomes: (bool, bool),
    state: &ValueState,
) {
    if planner.lexical_replacement.frame.is_none() {
        return;
    }
    let prepare = || {
        let (frame, _) = planner.lexical_replacement.frame?;
        let (statement_parent, statement) = planner.lexical_replacement.child?;
        if statement_parent != frame
            || expression(planner, statement.statement())? != control
            || planner.lexical_replacement.split.is_some()
            || planner.scope_depth != 2
            || planner.owner_branch_depth != 1
            || outcomes != (true, true)
            || name(planner, condition).is_none()
        {
            return None;
        }
        let [parent, child] = state.borrow_bindings.as_slice() else {
            return None;
        };
        let parent_fact = planner.borrow_binding_by_symbol(*parent)?;
        let child_fact = planner.borrow_binding_by_symbol(*child)?;
        if parent_fact.storage() != BorrowBindingStorage::NewRangeDescriptor
            || parent_fact.source_loan().is_none()
            || child_fact.storage() != BorrowBindingStorage::BorrowedCarrierMetadata
            || child_fact.parent() != Some(*parent)
            || child_fact.origin() != parent_fact.origin()
            || [parent, child]
                .into_iter()
                .any(|id| planner.binding_depths.get(id) != Some(&2))
        {
            return None;
        }
        let UnitLoanTarget::Place(root) = parent_fact.origin() else {
            return None;
        };
        if !root.is_root()
            || planner.checker.symbol_kind(root.root()) != Some(SymbolKind::Variable)
            || !planner.is_observable_owned_loan_root(root.root())
        {
            return None;
        }
        let backing = value(state, root.root())?.clone();
        let (spare, left) = arm(planner, branches.0, *child, backing.symbol)?;
        let (other, right) = arm(planner, branches.1?, *child, backing.symbol)?;
        let old = value(state, spare)?.clone();
        if spare != other
            || left.target != right.target
            || left.rhs == right.rhs
            || left.assignment == right.assignment
            || old.scope_depth >= 2
            || backing.scope_depth >= 2
        {
            return None;
        }
        Some(Split {
            control: planner.checker.unit_expression(control),
            bindings: [*child, *parent],
            old,
            backing,
            arms: [left, right],
            observing: None,
            installed: [None, None],
        })
    };
    planner.lexical_replacement.split = prepare().map(Box::new);
    if planner.lexical_replacement.split.is_none() {
        planner.lexical_replacement.frame = None;
    }
}
impl Tracker {
    pub(in super::super) fn open(&mut self, frame: UnitStatementId, eligible: bool) {
        self.split = None;
        self.frame = self
            .child
            .filter(|&(_, child)| eligible && child == frame)
            .map(|(parent, _)| (frame, parent));
    }
    pub(in super::super) fn leave(&mut self, frame: UnitStatementId) {
        if self.frame.is_some_and(|(block, _)| block == frame) {
            self.frame = None;
            self.split = None;
        }
    }
    pub(in super::super) fn start_arm(&mut self, side: usize, actions: &ActionSource) {
        if let Some(active) = &mut self.split {
            if active.observing.is_some() || active.installed[side].is_some() {
                self.frame = None;
                self.split = None;
            } else {
                active.observing = Some((side, actions.finite_cleanup_checkpoint()));
            }
        }
    }
    pub(in super::super) fn commit(
        &mut self,
        assignment: UnitExpressionId,
        old: Option<&OwnedValue>,
        state: &ValueState,
        symbol: UnitSymbolId,
    ) {
        let Some(active) = &mut self.split else {
            return;
        };
        let new = value(state, symbol);
        let valid = active.observing.as_ref().is_some_and(|(side, _)| {
            active.arms[*side].assignment == assignment
                && old == Some(&active.old)
                && new.is_some_and(|new| new != &active.old)
                && active.installed[*side].is_none()
        });
        if !valid {
            self.split = None;
            self.frame = None;
        } else {
            active.installed[active.observing.as_ref().unwrap().0] = new.cloned();
        }
    }
    pub(in super::super) fn end_arm(
        &mut self,
        continues: bool,
        state: &ValueState,
        actions: &ActionSource,
    ) {
        let Some(active) = &mut self.split else {
            return;
        };
        let valid = active.observing.take().is_some_and(|(side, start)| {
            continues
                && value(state, active.backing.symbol) == Some(&active.backing)
                && active
                    .bindings
                    .iter()
                    .all(|binding| state.borrow_bindings.contains(binding))
                && active.installed[side]
                    .as_ref()
                    .is_some_and(|new| value(state, active.old.symbol) == Some(new))
                && !state.pending_loans.iter().any(|pending| {
                    matches!(&pending.0, UnitIterationCleanupAction::EndCallLoan(loan)
                        if matches!(loan.target(), UnitLoanTarget::Place(place) if place.root() == active.old.symbol))
                })
                && ordered_replacement(actions, &start, active.arms[side], &active.old)
        });
        if !valid {
            self.split = None;
            self.frame = None;
        }
    }
    pub(in super::super) fn close_start(
        &self,
        frame: UnitStatementId,
        actions: &ActionSource,
    ) -> Option<ActionHandle> {
        (self.frame.is_some_and(|(block, _)| block == frame) && self.split.is_some())
            .then(|| actions.finite_cleanup_checkpoint())
    }
    pub(in super::super) fn closed(
        &mut self,
        frame: UnitStatementId,
        depth: usize,
        start: Option<ActionHandle>,
        state: &ValueState,
        actions: &ActionSource,
    ) {
        let Some((actual, block_parent)) = self.frame else {
            return;
        };
        if actual != frame {
            return;
        }
        let split = self.split.take();
        self.frame = None;
        let (Some(active), Some(start)) = (split, start) else {
            return;
        };
        let [Some(left), Some(right)] = &active.installed else {
            return;
        };
        if left == right
            || value(state, active.backing.symbol) != Some(&active.backing)
            || active
                .bindings
                .iter()
                .any(|binding| state.borrow_bindings.contains(binding))
        {
            return;
        }
        let mut records = actions
            .records
            .get(start.index..)
            .into_iter()
            .flatten()
            .enumerate()
            .filter_map(|(i, row)| match row {
                Record::BorrowBindingEnd(end) if active.bindings.contains(&end.binding()) => {
                    Some((i, end.binding(), end.point()))
                }
                _ => None,
            });
        let at = UnitDropPoint::AfterStatement(frame);
        let (Some((_, child, child_at)), Some((offset, parent_binding, parent_at))) =
            (records.next(), records.next())
        else {
            return;
        };
        if records.next().is_some()
            || [child, parent_binding] != active.bindings
            || child_at != at
            || parent_at != at
            || !Arc::ptr_eq(&start.identity, &actions.identity)
        {
            return;
        }
        self.resume = Some(Resume {
            normal: NormalDirectSibling::new(
                block_parent,
                depth,
                active.backing,
                ActionHandle {
                    identity: start.identity,
                    index: start.index + offset,
                },
            ),
            control: active.control,
            bindings: active.bindings,
        });
    }
}

fn ordered_replacement(
    actions: &ActionSource,
    start: &ActionHandle,
    arm: Arm,
    old: &OwnedValue,
) -> bool {
    let stop = actions.finite_cleanup_checkpoint();
    if !start.precedes(&stop) || !Arc::ptr_eq(&start.identity, &actions.identity) {
        return false;
    }
    let mut ended = false;
    let mut dropped = false;
    let Some(records) = actions.records.get(start.index..stop.index) else {
        return false;
    };
    for record in records {
        match record {
            Record::Cleanup((point, UnitIterationCleanupAction::EndCallLoan(loan))) if matches!(loan.target(), UnitLoanTarget::Place(place) if place.root() == old.symbol) =>
            {
                if ended
                    || dropped
                    || loan.call() != arm.rhs
                    || loan.argument() != arm.read_old
                    || loan.kind() != LoanKind::Shared
                    || !matches!(loan.target(), UnitLoanTarget::Place(place) if place.is_root())
                    || point.into_unit(arm.rhs.source_unit()) != UnitDropPoint::CallReturn(arm.rhs)
                {
                    return false;
                }
                ended = true;
            }
            Record::Cleanup((point, UnitIterationCleanupAction::Drop(drop)))
                if drop.target() == UnitDropTarget::Named(old.symbol) =>
            {
                let expected = UnitDropPoint::AfterExpression(arm.rhs);
                if !ended
                    || dropped
                    || drop.point() != expected
                    || point.into_unit(arm.rhs.source_unit()) != expected
                    || drop.value_origin() != old.origin
                    || drop.is_conditional_temporary()
                {
                    return false;
                }
                dropped = true;
            }
            _ => {}
        }
    }
    ended && dropped
}

pub(in super::super) fn begin_sibling(
    planner: &mut DropPlanner<'_, '_>,
    parent: UnitStatementId,
    stmt: StatementId,
) {
    planner.lexical_replacement.child =
        Some((parent, UnitStatementId::new(parent.source_unit(), stmt)));
    let Some(mut resume) = planner.lexical_replacement.resume.take() else {
        return;
    };
    if resume.normal.offer(planner, parent, stmt) {
        planner.lexical_replacement.resume = Some(resume);
    }
}

impl Tracker {
    pub(in super::super) fn taken(
        &mut self,
        operand: UnitExpressionId,
        value: &OwnedValue,
        actions: &ActionSource,
    ) {
        if self
            .resume
            .as_mut()
            .is_some_and(|resume| !resume.normal.observe_take(operand, value, actions))
        {
            self.resume = None;
        }
    }

    pub(in super::super) fn finish_sibling(&mut self, stmt: UnitStatementId, continues: bool) {
        if !self
            .resume
            .as_ref()
            .is_some_and(|resume| resume.normal.running(stmt))
        {
            return;
        }
        let Some(resume) = self.resume.take() else {
            return;
        };
        if let Some((backing, call, operand)) = resume.normal.finish(continues) {
            self.complete.push(Receipt {
                control: resume.control,
                bindings: resume.bindings,
                backing,
                call,
                operand,
            });
        }
    }
}
