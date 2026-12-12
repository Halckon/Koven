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
    let [first, sentinel, second] = incoming.values.as_slice() else {
        return None;
    };
    if ![incoming, then, otherwise].into_iter().all(settled)
        || first.symbol == second.symbol
        || first.symbol == sentinel.symbol
        || second.symbol == sentinel.symbol
    {
        return None;
    }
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
        }),
    })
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
                propagation_drop: None,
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
        });
        prior.frontier = facts_written;
        self.pending = Some(prior);
    }
}
