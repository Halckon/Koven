//! Evidence for two distinct resource columns on one actual conditional split.
use super::*;
use crate::type_checking::UnitTypeId;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct AdditionalEdge {
    pub(super) retained: OwnedValue,
    pub(super) rank: usize,
    pub(super) transfer: NormalResourceMove,
    pub(super) resource: UnitTypeId,
    pub(super) split: Option<(UnitExpressionId, usize)>,
    pub(super) opposite: bool,
    pub(super) error_drop: Option<PlannerDropFact>,
}

pub(super) fn paired_columns(
    checker: &Checker<'_>,
    control: UnitExpressionId,
    arms: [StatementId; 2],
    incoming: &ValueState,
    continuations: &[ValueState],
) -> Option<PartialResourceEdges> {
    let [then, otherwise] = continuations else {
        return None;
    };
    let [first, middle @ .., second] = incoming.values.as_slice() else {
        return None;
    };
    if !matches!(middle.len(), 1..=3)
        || ![incoming, then, otherwise].into_iter().all(settled)
        || incoming.values.iter().enumerate().any(|(index, owner)| {
            incoming.values[..index]
                .iter()
                .any(|older| older.symbol == owner.symbol)
        })
    {
        return None;
    }
    if let Some((absent_arm, transferred, second_transfer)) =
        complementary_moves(checker, control, arms, &incoming.values, [then, otherwise])
    {
        return Some(PartialResourceEdges {
            control,
            transferred,
            absent_arm,
            retained: first.clone(),
            original_rank: 0,
            unaffected: middle.to_vec(),
            reinit: None,
            additional: Some(AdditionalEdge {
                retained: second.clone(),
                rank: incoming.values.len() - 1,
                transfer: second_transfer,
                resource: checker.typed.symbol_type(second.symbol)?,
                split: None,
                opposite: true,
                error_drop: None,
            }),
        });
    }
    // The same-arm pair is still the original three-owner slice only.
    let [sentinel] = middle else { return None };
    let absent_arm = match (then.values.as_slice(), otherwise.values.as_slice()) {
        ([only], retained) if only == sentinel && retained == incoming.values.as_slice() => 0,
        (retained, [only]) if only == sentinel && retained == incoming.values.as_slice() => 1,
        _ => return None,
    };
    let [first_call, second_call] = two_arm_statements(checker, arms[absent_arm])?;
    let retained = arm_expression(checker, arms[1 - absent_arm])?;
    static_output(checker, retained.expression())?;
    let transferred = observe_normal_resource_move(checker, first_call, first.symbol)?;
    let second_transfer = observe_normal_resource_move(checker, second_call, second.symbol)?;
    if transferred.call == second_transfer.call || transferred.argument == second_transfer.argument
    {
        return None;
    }
    Some(PartialResourceEdges {
        control,
        transferred,
        absent_arm,
        retained: first.clone(),
        original_rank: 0,
        unaffected: vec![sentinel.clone()],
        reinit: None,
        additional: Some(AdditionalEdge {
            retained: second.clone(),
            rank: 2,
            transfer: second_transfer,
            resource: checker.typed.symbol_type(second.symbol)?,
            split: None,
            opposite: false,
            error_drop: None,
        }),
    })
}

// Only the two complementary normal edges from a bounded three-to-five-local site.
fn complementary_moves(
    checker: &Checker<'_>,
    control: UnitExpressionId,
    arms: [StatementId; 2],
    incoming: &[OwnedValue],
    [then, otherwise]: [&ValueState; 2],
) -> Option<(usize, NormalResourceMove, NormalResourceMove)> {
    let [first, middle @ .., second] = incoming else {
        return None;
    };
    if !matches!(middle.len(), 1..=3) {
        return None;
    }
    let ast = checker.parsed.ast().expressions();
    let Expression::If { condition, .. } = ast.get(control.expression()).ok()?.payload() else {
        return None;
    };
    let selector = checker.place(*condition).ok()??;
    if !selector.is_root()
        || checker.symbol_kind(selector.root())
            != Some(crate::name_resolution::SymbolKind::ValueParameter)
        || !incoming.iter().all(|row| {
            row.scope_depth == first.scope_depth
                && row.symbol.source_unit() == checker.source_unit
                && checker
                    .typed
                    .symbol_type(row.symbol)
                    .and_then(|ty| checker.typed.is_resource_type(ty))
                    == Some(true)
        })
    {
        return None;
    }
    // Preserve the exact real generation and original lexical order of every
    // surviving owner on each arm, including all untouched peers.
    let same_survivors = |state: &ValueState, absent: UnitSymbolId| {
        state.values.len() + 1 == incoming.len()
            && state
                .values
                .iter()
                .zip(incoming.iter().filter(|row| row.symbol != absent))
                .all(|(actual, expected)| super::peer_exit::same_generation(actual, expected))
    };
    let first_arm =
        if same_survivors(then, first.symbol) && same_survivors(otherwise, second.symbol) {
            0
        } else if same_survivors(then, second.symbol) && same_survivors(otherwise, first.symbol) {
            1
        } else {
            return None;
        };
    let first = observe_normal_resource_move(
        checker,
        arm_expression(checker, arms[first_arm])?,
        first.symbol,
    )?;
    let second = observe_normal_resource_move(
        checker,
        arm_expression(checker, arms[1 - first_arm])?,
        second.symbol,
    )?;
    if middle.len() >= 2 {
        // The four/five-local slice is confined to the existing split-sibling
        // contract; the host separately authenticates its exact root triple.
        let declared_source = |movement: NormalResourceMove| {
            let target = movement.free_declaration()?;
            let row = checker.names.index().declarations().get(target.index())?;
            (row.id() == target).then_some(row.source_unit())
        };
        let a = declared_source(first)?;
        let b = declared_source(second)?;
        if a == checker.source_unit || b == checker.source_unit || a == b {
            return None;
        }
    }
    (first.call != second.call && first.argument != second.argument)
        .then_some((first_arm, first, second))
}

impl Preparation {
    pub(super) fn observe_sequential_columns(
        &mut self,
        checker: &Checker<'_>,
        control: UnitExpressionId,
        [first, second]: [UnitExpressionId; 2],
        site: Site,
        (arms, incoming, states): ([StatementId; 2], &ValueState, &[ValueState]),
        facts_written: usize,
    ) {
        if checker.constant_control || !checker.diagnostics.is_empty() {
            return;
        }
        let Some(sites) = self.sites.as_mut() else {
            return;
        };
        if sites.remove(&control).is_none() {
            return;
        }
        let previous = self.pending.take();
        let root = match (control == first, incoming.values.as_slice()) {
            (true, [first, sentinel, second])
                if first.symbol != sentinel.symbol
                    && first.symbol != second.symbol
                    && second.symbol != sentinel.symbol =>
            {
                first.symbol
            }
            (false, [_, second]) => second.symbol,
            _ => return,
        };
        let [then, otherwise] = states else {
            return;
        };
        let absent = match (
            then.position(root).is_none(),
            otherwise.position(root).is_none(),
        ) {
            (true, false) => 0,
            (false, true) => 1,
            _ => return,
        };
        let Some(call) = arm_expression(checker, arms[absent]) else {
            return;
        };
        if arm_expression(checker, arms[1 - absent])
            .and_then(|expr| static_output(checker, expr.expression()))
            .is_none()
        {
            return;
        }
        let Some(edge) =
            partial_edges(checker, control, (arms, incoming, states), call, root, None)
        else {
            return;
        };
        if control == first && previous.is_none() {
            self.pending = Some(ReturnCandidate {
                site,
                edge,
                frontier: facts_written,
                early_drop: None,
                propagation_drops: Vec::new(),
            });
            return;
        }
        let Some(mut prior) = previous else {
            return;
        };
        if control != second
            || prior.edge.control != first
            || prior.site.callable != site.callable
            || prior.edge.original_rank != 0
            || prior.edge.reinit.is_some()
            || prior.edge.additional.is_some()
            || edge.original_rank != 1
            || prior.edge.unaffected != incoming.values
            || prior.edge.retained.symbol == root
            || prior.edge.transferred.call == edge.transferred.call
            || prior.edge.transferred.argument == edge.transferred.argument
        {
            return;
        }
        let Some(resource) = checker.typed.symbol_type(root) else {
            return;
        };
        // Translate the actual retained generation's reduced lexical rank:
        // prior.unaffected is exactly the first split's entry minus its sole
        // original at rank zero, and equals the second split's real entry.
        let original_rank = edge.original_rank + 1;
        prior.edge.unaffected = edge.unaffected;
        prior.edge.additional = Some(AdditionalEdge {
            retained: edge.retained,
            rank: original_rank,
            transfer: edge.transferred,
            resource,
            split: Some((control, edge.absent_arm)),
            opposite: false,
            error_drop: None,
        });
        prior.frontier = facts_written;
        self.pending = Some(prior);
    }
}

impl Preparation {
    pub(super) fn observe_second_close(
        &mut self,
        checker: &Checker<'_>,
        control: UnitExpressionId,
        (arms, incoming, states): ([Option<StatementId>; 2], &ValueState, &[ValueState]),
        (frontier, branch_facts, index): (usize, &[PlannerDropFact], &OnceCell<AdmissionIndex>),
    ) {
        let Some(mut prior) = self.pending.take() else {
            return;
        };
        let Some(site) = self.sites.as_mut().and_then(|sites| sites.remove(&control)) else {
            return;
        };
        let Some(row) = site.result else {
            return;
        };
        let (Some(prop), Some((root, _))) = (row.next_close, row.third) else {
            return;
        };
        let Some(desc) = checker.typed.result_propagation(prop) else {
            return;
        };
        if checker.constant_control
            || !checker.diagnostics.is_empty()
            || arms[1].is_some()
            || prior.site.callable != site.callable
            || prior.site.sequential != Some([prior.edge.control, control])
            || prior.site.result.and_then(|first| first.next_close) != Some(prop)
            || prior.edge.original_rank != 1
            || prior.edge.absent_arm != 0
            || prior.edge.additional.is_some()
            || prior.edge.unaffected != incoming.values
            || prior.propagation_drops.len() != 1 + 1
            || incoming.values.len() != 1 + 1
            // No facts may intervene between the two splits. This split may
            // itself append the exact ordinary peer row of the second Err,
            // checked against its actual surviving owners below.
            || prior.frontier.checked_add(branch_facts.len()) != Some(frontier)
        {
            return;
        }
        let Some(edge) = partial_edges_with_implicit(
            checker,
            control,
            (arms, incoming, states),
            desc.operand(),
            root,
            None,
            (Some(index), Some(prop)),
        ) else {
            return;
        };
        if edge.absent_arm != 0
            || edge.original_rank != 1
            || edge.unaffected.len() != 1
            || edge.retained.symbol == prior.edge.retained.symbol
            || edge.transferred.call == prior.edge.transferred.call
            || edge.transferred.argument == prior.edge.transferred.argument
        {
            return;
        }
        if !exit_order::matches_ordinary_rows(
            PlannerDropPoint::ControlTransfer(prop.expression()),
            &edge.unaffected,
            branch_facts.iter().copied(),
        ) {
            return;
        }
        let Some(resource) = checker.typed.symbol_type(root) else {
            return;
        };
        // The reduced input contains only generation B. Restore lexical
        // rank 1 for checked_exit_order. A lives solely in its sealed carrier.
        prior.edge.additional = Some(AdditionalEdge {
            retained: edge.retained,
            rank: 1 + 1,
            transfer: edge.transferred,
            resource,
            split: Some((control, 0)),
            opposite: false,
            error_drop: branch_facts.first().copied(),
        });
        prior.edge.unaffected = edge.unaffected;
        prior.frontier = frontier;
        self.pending = Some(prior);
    }
}
