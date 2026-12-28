//! A fresh owner closed on the normal body edge; no executable authority yet.
use super::*;
use crate::{
    parser::{AssignmentOperator, BinaryOperator, LiteralKind, PrefixOperator, VariableKind},
    source::Span,
    type_checking::{UnitStatementId, UnitTypeId},
};

use crate::ownership_checking::PreparedLoopResource;
pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) mod break_staging;
mod composite_outer;
mod guard;
mod nested_break;
pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) mod outer_observation;
mod retained_callback;
use guard::GuardedTransfer;

/// Physical control edges are deliberately independent of visitor order.
/// Different exits can share a loop target but never share an authored point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::ownership_checking::compilation_unit::dataflow) enum TransferExit {
    Continue,
    Break,
    Return,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct SplitIdentity {
    control: UnitExpressionId,
    transferred: NormalResourceMove,
    absent_arm: usize,
    retained: OwnedValue,
}

impl From<&PartialResourceEdges> for SplitIdentity {
    fn from(edge: &PartialResourceEdges) -> Self {
        Self {
            control: edge.control,
            transferred: edge.transferred,
            absent_arm: edge.absent_arm,
            retained: edge.retained.clone(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct TransferObservation {
    guard: GuardedTransfer,
    split: SplitIdentity,
    settled_without_owner: bool,
    ordinary_root_drops: usize,
    post_edge_empty: bool,
    ordinary_at_point: Option<Vec<PlannerDropFact>>,
}

type ResourceBirth = (UnitSymbolId, UnitExpressionId, UnitTypeId, Span);

fn typed_resource_birth(checker: &Checker<'_>, statement: StatementId) -> Option<ResourceBirth> {
    let ast = checker.parsed.ast();
    let Statement::LocalVariable { declaration } = ast.statements().get(statement).ok()?.payload()
    else {
        return None;
    };
    let Item::Variable {
        kind: VariableKind::Val,
        name,
        initializer,
        ..
    } = ast.items().get(*declaration).ok()?.payload()
    else {
        return None;
    };
    let crate::parser::NameMarker::Present(marker) = *name else {
        return None;
    };
    let root = *checker.marker_symbol(*name)?;
    let formed = checker.unit_expression(*initializer);
    let resource = checker.typed.construction(formed)?.result_type();
    (checker.typed.is_resource_type(resource) == Some(true)
        && checker.typed.symbol_type(root) == Some(resource))
    .then_some((root, formed, resource, marker))
}

/// Prove homogeneous, distinct lexical declaration identities in source order.
/// Retirement evidence still comes separately from the actual planner edges.
fn ordered_resource_births<const N: usize>(births: [ResourceBirth; N]) -> bool {
    let Some(first) = births.first() else {
        return false;
    };
    births.iter().enumerate().all(|(index, birth)| {
        birth.2 == first.2
            && birth.3.source_id() == first.3.source_id()
            && births[..index].iter().all(|earlier| {
                earlier.0 != birth.0 && earlier.1 != birth.1 && earlier.3.start() < birth.3.start()
            })
    })
}

struct PeerBirth {
    root: UnitSymbolId,
    formation: UnitExpressionId,
    marker: Span,
    precedes_carrier: bool,
    value: Option<OwnedValue>,
}

// Two distinct same-frame spectators, in declaration order.
struct OrderedLoopPeers<'a>([(&'a PeerBirth, &'a OwnedValue); 2]);

impl OrderedLoopPeers<'_> {
    fn matches_lives(&self, actual: &[OwnedValue]) -> bool {
        let [older, younger] = actual else {
            return false;
        };
        [older, younger]
            .into_iter()
            .zip(self.0)
            .all(|(actual, (_, expected))| retained_callback::same_live_value(actual, expected))
    }

    fn drop_order(&self) -> [mixed_cleanup::PeerRetirementKey; 2] {
        let [older, younger] = self.0;
        [younger, older].map(|(peer, value)| mixed_cleanup::PeerRetirementKey {
            root: peer.root,
            formation: peer.formation,
            origin: value.origin,
        })
    }
}

#[cfg(test)]
#[derive(Debug)]
struct ThreeRootReceipt {
    frame: usize,
    // Older spectator, carrier, younger spectator, in declaration order.
    births: [(UnitSymbolId, UnitExpressionId, usize); 3],
    caller: UnitItemId,
    split: (UnitExpressionId, usize),
    body: UnitStatementId,
    points: [crate::ownership_checking::UnitDropPoint; 2],
    // Source-qualified rows, matching the existing Refine intake vocabulary.
    rows: [[crate::ownership_checking::UnitDropFact; 2]; 2],
    planner_rows: [[PlannerDropFact; 2]; 2],
}

pub(in crate::ownership_checking::compilation_unit::dataflow) struct Watch {
    callable: UnitItemId,
    statement: StatementId,
    body: StatementId,
    condition: UnitExpressionId,
    pub(in crate::ownership_checking::compilation_unit::dataflow) control: UnitExpressionId,
    formed: UnitExpressionId,
    root: UnitSymbolId,
    resource: UnitTypeId,
    frame: usize,
    peer: Option<PeerBirth>,
    outer: Option<Box<outer_observation::Probe>>,
    composite_outer: Option<Box<composite_outer::Probe>>,
    second_peer: Option<PeerBirth>,
    second_peer_exit: Option<[PlannerDropFact; 2]>,
    tail: Vec<ExpressionId>,
    edge: Option<PartialResourceEdges>,
    callback_site: Option<retained_callback::Site>,
    callback: Option<retained_callback::Observation>,
    callback_birth: Option<OwnedValue>,
    saw_callback: bool,
    callback_ambiguous: bool,
    callback_retained: bool,
    expected: Option<GuardedTransfer>,
    observed: Option<TransferObservation>,
    saw_transfer: bool,
    ambiguous_transfer: bool,
}

impl Watch {
    #[cfg(test)]
    pub(in super::super) fn lp01_test_scope(&self) -> super::super::lp01_observation::Scope {
        super::super::lp01_observation::Scope {
            root: self.root,
            birth: self.formed,
            split: self.control,
            frame: self.frame,
        }
    }
    pub(in crate::ownership_checking::compilation_unit::dataflow) fn begin(
        checker: &Checker<'_>,
        statement: StatementId,
        condition: ExpressionId,
        body: StatementId,
        enclosing_depth: usize,
        entry: &ValueState,
    ) -> Option<Self> {
        if checker.constant_control
            || !checker.diagnostics.is_empty()
            || (!entry.values.is_empty()
                && (checker.mixed_loop.is_none() || entry.values.len() > 2))
            || !settled(entry)
            || checker.ordinary_condition_outcomes(condition) != (true, true)
            || !crate::ownership_checking::compilation_unit::prepared_loop_resource::is_runtime_guard_shape(
                checker.parsed,
                condition,
            )
        {
            return None;
        }
        let ast = checker.parsed.ast();
        let Statement::Block { elements } = ast.statements().get(body).ok()?.payload() else {
            return None;
        };
        let expression = |statement| {
            let Statement::Expression { expression } =
                ast.statements().get(statement).ok()?.payload()
            else {
                return None;
            };
            Some(*expression)
        };
        let [first, second, rest @ ..] = elements.as_slice() else {
            return None;
        };
        let (split, tail, second_birth, third_birth) = if expression(*second).is_some() {
            (*second, rest, None, None)
        } else if checker.mixed_loop.is_some() {
            let [split, tail @ ..] = rest else {
                return None;
            };
            let second_birth = typed_resource_birth(checker, *second)?;
            if expression(*split).is_some() {
                (*split, tail, Some(second_birth), None)
            } else {
                let [control, tail @ ..] = tail else {
                    return None;
                };
                (
                    *control,
                    tail,
                    Some(second_birth),
                    Some(typed_resource_birth(checker, *split)?),
                )
            }
        } else {
            return None;
        };
        let first_birth = typed_resource_birth(checker, *first)?;
        let control = checker.unit_expression(expression(split)?);
        let split_expression = ast.expressions().get(control.expression()).ok()?.payload();
        let Expression::If {
            condition: selected,
            then_branch,
            else_branch: Some(else_branch),
            ..
        } = split_expression
        else {
            return None;
        };
        let arms = [*then_branch, *else_branch];
        let ((root, formed, resource, _), peer, paired_site, second_peer) =
            if let (Some(second), Some(third)) = (second_birth, third_birth) {
                let births = [first_birth, second, third];
                if !ordered_resource_births(births) {
                    return None;
                }
                let mut sites = births.into_iter().enumerate().filter_map(|(rank, birth)| {
                    Some((rank, retained_callback::find_site(checker, arms, birth.0)?))
                });
                let (carrier_rank, site) = sites.next()?;
                if carrier_rank != 1 || sites.next().is_some() {
                    return None;
                }
                let mut peers = births
                    .into_iter()
                    .enumerate()
                    .filter(|(rank, _)| *rank != carrier_rank)
                    .map(|(rank, (root, formation, _, marker))| PeerBirth {
                        root,
                        formation,
                        marker,
                        precedes_carrier: rank < carrier_rank,
                        value: None,
                    });
                (
                    births[carrier_rank],
                    Some(peers.next()?),
                    Some(site),
                    Some(peers.next()?),
                )
            } else if let Some(second_birth) = second_birth {
                if !ordered_resource_births([first_birth, second_birth]) {
                    return None;
                }
                let first_site = retained_callback::find_site(checker, arms, first_birth.0);
                let second_site = retained_callback::find_site(checker, arms, second_birth.0);
                let (carrier, spectator, precedes_carrier, site) = match (first_site, second_site) {
                    (Some(site), None) => (first_birth, second_birth, false, site),
                    (None, Some(site)) => (second_birth, first_birth, true, site),
                    _ => return None,
                };
                let (peer_root, peer_formation, _, peer_marker) = spectator;
                (
                    carrier,
                    Some(PeerBirth {
                        root: peer_root,
                        formation: peer_formation,
                        marker: peer_marker,
                        precedes_carrier,
                        value: None,
                    }),
                    Some(site),
                    None,
                )
            } else {
                (first_birth, None, None, None)
            };
        if checker
            .typed
            .expression_type(checker.unit_expression(*selected))
            != checker.typed.types().builtin(BuiltinType::Boolean)
            || !scalar(checker, *selected, root)
        {
            return None;
        }
        // This slice has no lambda, method, or inner-loop authority.
        let mut enclosing = checker.parsed.roots().iter().copied().filter(|&item| {
            let Ok(node) = ast.items().get(item) else { return false; };
            let Item::Function { form: FunctionForm::Explicit { body: FunctionBody::Block(block), .. },
                extension_receiver: None, type_parameters, .. } = node.payload()
            else { return false; };
            type_parameters.is_empty() && ast.statements().get(*block).is_ok_and(|row| {
                matches!(row.payload(), Statement::Block { elements } if elements.contains(&statement))
            })
        });
        let callable = UnitItemId::new(checker.source_unit, enclosing.next()?);
        if enclosing.next().is_some() {
            return None;
        }
        let (tail, nested) = nested_break::checked_tail(
            checker,
            condition,
            *selected,
            tail,
            checker.mixed_loop.is_some()
                && entry.values.len() == 2
                && peer.is_none()
                && second_peer.is_none(),
        )?;
        // Resolve the bounded invariant before choosing the guard; a single
        // authenticated common Borrow call is not an ordinary tail expression.
        let outer_candidate = match entry.values.as_slice() {
            [value] if checker.mixed_loop.is_some() && peer.is_none() && second_peer.is_none() => {
                Some(outer_observation::Probe::checked(
                    checker,
                    value.symbol,
                    None,
                    root,
                )?)
            }
            [older, younger]
                if checker.mixed_loop.is_some() && peer.is_none() && second_peer.is_none() =>
            {
                Some(outer_observation::Probe::checked_with_nested(
                    checker,
                    older.symbol,
                    Some(younger.symbol),
                    root,
                    nested,
                )?)
            }
            _ => None,
        };
        let expected = outer_candidate
            .as_ref()
            .map(outer_observation::Probe::guard)
            .or_else(|| guard::expected(checker, &tail, root));
        let callback_site = if checker.mixed_loop.is_some()
            && expected.is_some_and(|guard| {
                guard.role == TransferExit::Continue
                    || (peer.is_some()
                        && second_peer.is_some()
                        && paired_site.is_some()
                        && entry.values.is_empty())
            }) {
            paired_site.or_else(|| retained_callback::find_site(checker, arms, root))
        } else {
            None
        };
        if peer.is_some() && callback_site.is_none() {
            return None;
        }
        // Nonempty preheaders have no ordinary/peer admission. Only the
        // separately observed invariant's exact bounded shape may proceed.
        let composite_outer = composite_outer::Probe::checked(
            checker,
            (callable, statement, expected),
            (root, formed, resource),
            peer.as_ref()
                .filter(|_| second_peer.is_none() && callback_site.is_some()),
            enclosing_depth,
            entry,
        )
        .map(Box::new);
        let outer = match entry.values.as_slice() {
            [_] if composite_outer.is_some() => None,
            [] => None,
            [_] | [_, _]
                if checker.mixed_loop.is_some()
                    && peer.is_none()
                    && second_peer.is_none()
                    && callback_site.is_none()
                    && expected.is_some_and(|guard| {
                        matches!(guard.role, TransferExit::Continue | TransferExit::Break)
                            || (guard.role == TransferExit::Return && entry.values.len() == 2)
                    }) =>
            {
                let mut probe = outer_candidate?;
                probe.begin(statement, body, enclosing_depth, entry);
                if !probe.ready() {
                    return None;
                }
                Some(Box::new(probe))
            }
            _ => return None,
        };
        Some(Self {
            callable,
            statement,
            body,
            condition: checker.unit_expression(condition),
            control,
            formed,
            root,
            resource,
            frame: enclosing_depth + 1,
            peer,
            outer,
            composite_outer,
            second_peer,
            second_peer_exit: None,
            tail,
            edge: None,
            callback_site,
            callback: None,
            callback_birth: None,
            saw_callback: false,
            callback_ambiguous: false,
            callback_retained: false,
            expected,
            observed: None,
            saw_transfer: false,
            ambiguous_transfer: false,
        })
    }

    fn ordered_loop_peers(&self) -> Option<OrderedLoopPeers<'_>> {
        let [older, younger] = [self.peer.as_ref()?, self.second_peer.as_ref()?];
        if !older.precedes_carrier
            || younger.precedes_carrier
            || older.root == younger.root
            || older.formation == younger.formation
            || older.marker.source_id() != younger.marker.source_id()
            || older.marker.start() >= younger.marker.start()
        {
            return None;
        }
        let values = [older.value.as_ref()?, younger.value.as_ref()?];
        if [older, younger]
            .into_iter()
            .zip(values)
            .any(|(peer, value)| {
                peer.root == self.root
                    || peer.formation == self.formed
                    || peer.root.source_unit() != self.control.source_unit()
                    || peer.formation.source_unit() != self.control.source_unit()
                    || value.scope_depth != self.frame
                    || value.symbol != peer.root
                    || value.declaration != peer.marker
                    || value.origin != peer.marker
            })
        {
            return None;
        }
        Some(OrderedLoopPeers([(older, values[0]), (younger, values[1])]))
    }

    /// Both spectator births must belong to this same iteration frame.
    fn two_peer_rows(
        &self,
        point: PlannerDropPoint,
        facts: &[PlannerDropFact],
    ) -> Option<[PlannerDropFact; 2]> {
        let expected = self
            .ordered_loop_peers()?
            .drop_order()
            .map(|key| (key.root, key.origin));
        let rows: Vec<_> = facts
            .iter()
            .copied()
            .filter(|row| row.point() == point)
            .collect();
        mixed_cleanup::checked_peer_retirements(point, &rows, expected)
    }

    fn callback_values<'a>(&self, state: &'a ValueState) -> Option<&'a OwnedValue> {
        if let Some(outer) = &self.composite_outer {
            return outer.callback_values(state, self.root, self.peer.as_ref()?);
        }
        if let Some(younger) = &self.second_peer {
            let older = self.peer.as_ref()?;
            let [first, carrier, third] = state.values.as_slice() else {
                return None;
            };
            return (older.precedes_carrier
                && !younger.precedes_carrier
                && carrier.symbol == self.root
                && retained_callback::same_live_value(first, older.value.as_ref()?)
                && retained_callback::same_live_value(third, younger.value.as_ref()?))
            .then_some(carrier);
        }
        match (self.peer.as_ref(), state.values.as_slice()) {
            (None, [root]) if root.symbol == self.root => Some(root),
            (Some(peer), [first, second]) => {
                let (spectator, root) = if peer.precedes_carrier {
                    (first, second)
                } else {
                    (second, first)
                };
                (root.symbol == self.root
                    && peer.value.as_ref().is_some_and(|expected| {
                        retained_callback::same_live_value(spectator, expected)
                    }))
                .then_some(root)
            }
            _ => None,
        }
    }

    pub(super) fn observe_split(
        &mut self,
        checker: &Checker<'_>,
        arms: [StatementId; 2],
        incoming: &ValueState,
        states: &[ValueState],
    ) {
        if let Some(outer) = self.outer.as_mut() {
            outer.split(checker, self.control, arms, incoming, states);
            self.edge = outer.split_edge().cloned();
            return;
        }
        let Some(owned) = self.callback_values(incoming) else {
            return;
        };
        let [then, otherwise] = states else {
            return;
        };
        if self.edge.is_some() || owned.symbol != self.root || owned.scope_depth != self.frame {
            return;
        }
        let moving_arm = match (then.position(self.root), otherwise.position(self.root)) {
            (None, Some(_)) => 0,
            (Some(_), None) => 1,
            _ => return,
        };
        let Some(call) = arm_expression(checker, arms[moving_arm]) else {
            return;
        };
        let Some(output) = arm_expression(checker, arms[1 - moving_arm]) else {
            return;
        };
        let callback = static_output(checker, output.expression()).is_none();
        if callback && !self.authenticated_retained_arm(output, owned) {
            return;
        }
        self.edge = partial_edges(
            checker,
            self.control,
            (arms, incoming, states),
            call,
            self.root,
            None,
        );
        if let Some(outer) = &self.composite_outer {
            self.callback_retained = callback && outer.split_matches(self, states);
            if !self.callback_retained {
                self.edge = None;
            }
            return;
        }
        if self.second_peer.is_some() {
            self.callback_retained = callback
                && self.edge.as_ref().is_some_and(|candidate| {
                    candidate.original_rank == 1
                        && self
                            .ordered_loop_peers()
                            .is_some_and(|peers| peers.matches_lives(&candidate.unaffected))
                        && self
                            .callback_values(&states[1 - candidate.absent_arm])
                            .is_some_and(|root| {
                                retained_callback::same_live_value(root, &candidate.retained)
                            })
                });
            if !self.callback_retained {
                self.edge = None;
            }
            return;
        }
        if let Some(peer) = &self.peer {
            let Some(candidate) = &self.edge else { return };
            let Some(expected) = &peer.value else {
                self.edge = None;
                return;
            };
            if !callback
                || candidate.original_rank != usize::from(peer.precedes_carrier)
                || !self
                    .callback_values(&states[1 - candidate.absent_arm])
                    .is_some_and(|root| {
                        retained_callback::same_live_value(root, &candidate.retained)
                    })
                || !matches!(states[candidate.absent_arm].values.as_slice(),
                    [actual] if retained_callback::same_live_value(actual, expected))
            {
                self.edge = None;
                return;
            }
        }
        self.callback_retained = callback && self.edge.is_some();
    }

    // Observe after existing loan cleanup and lexical drops. This record only
    // describes the physical edge; it never discharges the deferred marker.
    pub(in crate::ownership_checking::compilation_unit::dataflow) fn before_outer_return(
        &mut self,
        checker: &Checker<'_>,
        scope: Option<UnitStatementId>,
        jump: ExpressionId,
        boundaries: &[usize],
        state: &ValueState,
    ) {
        if let Some(outer) = self.outer.as_mut() {
            outer.before_return(checker, scope, jump, boundaries, state);
        }
    }

    // The existing one-peer/ordinary callback contract remains Continue-only.
    // The new explicit exit is confined to the authenticated same-round sandwich.
    fn retained_callback_transfer_allowed(&self, role: TransferExit) -> bool {
        role == TransferExit::Continue
            || (self.peer.is_some() && self.second_peer.is_some() && self.outer.is_none())
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow) fn observe_transfer(
        &mut self,
        checker: &Checker<'_>,
        (role, expression): (TransferExit, ExpressionId),
        scope: Option<UnitStatementId>,
        boundaries: &[usize],
        facts: &[PlannerDropFact],
        state: &ValueState,
    ) {
        if let Some(outer) = self.outer.as_mut() {
            outer.transfer(checker, scope, (role, expression), boundaries, state, facts);
        }
        if boundaries != [self.frame - 1]
            || scope != Some(UnitStatementId::new(checker.source_unit, self.statement))
        {
            return;
        }
        self.ambiguous_transfer |= self.saw_transfer;
        self.saw_transfer = true;
        let Some(guard) = self.expected.filter(|expected| {
            expected.jump == checker.unit_expression(expression) && expected.role == role
        }) else {
            self.ambiguous_transfer = true;
            return;
        };
        if let Some(outer) = &self.composite_outer
            && (role != TransferExit::Continue
                || !self.callback_retained
                || !outer.matches_exit(state))
        {
            return;
        }
        if self.second_peer.is_some() {
            if self.ambiguous_transfer
                || !self.callback_retained
                || self.edge.is_none()
                || !self.retained_callback_transfer_allowed(role)
                || !settled(state)
                || !state.values.is_empty()
            {
                return;
            }
            self.second_peer_exit =
                self.two_peer_rows(PlannerDropPoint::ControlTransfer(expression), facts);
            if self.second_peer_exit.is_none() {
                return;
            }
        }
        let Some(split) = self.edge.as_ref().map(SplitIdentity::from) else {
            self.ambiguous_transfer = true;
            return;
        };
        if self.ambiguous_transfer {
            return;
        }
        let point = PlannerDropPoint::ControlTransfer(expression);
        self.observed = Some(TransferObservation {
            guard,
            split,
            settled_without_owner: settled(state) && state.position(self.root).is_none(),
            post_edge_empty: state.values.is_empty(),
            ordinary_root_drops: facts
                .iter()
                .filter(|fact| {
                    fact.point() == point && fact.target() == PlannerDropTarget::Named(self.root)
                })
                .count(),
            ordinary_at_point: (checker.mixed_loop.is_some() || cfg!(test)).then(|| {
                facts
                    .iter()
                    .copied()
                    .filter(|fact| fact.point() == point)
                    .collect()
            }),
        });
    }

    fn same_round_peers(
        &self,
        checker: &Checker<'_>,
        edges: &mixed_cleanup::AuthenticatedCleanupEdges,
        unaffected: &[OwnedValue],
        body_facts: &[PlannerDropFact],
    ) -> Option<crate::ownership_checking::MixedLoopSameRoundPeers> {
        use crate::ownership_checking::{MixedLoopPeerBirth, MixedLoopSameRoundPeers};

        let peers = self.ordered_loop_peers()?;
        let [(older, _), (younger, _)] = peers.0;
        let carrier = self.callback_birth.as_ref()?;
        let transfer = self.observed.as_ref()?;
        let callback = &self.callback.as_ref()?.receipt;
        let split = &edges.split;
        let [natural_point, explicit_point] = edges.points;
        let [natural, explicit] = &edges.facts;
        if !self.retained_callback_transfer_allowed(transfer.guard.role)
            || !transfer.post_edge_empty
            || self.callback_ambiguous
            || !self.callback_retained
            || callback.root != self.root
            || callback.birth != self.formed
            || callback.frame != self.frame
            || !retained_callback::same_live_value(&split.retained, carrier)
            || !peers.matches_lives(unaffected)
            || carrier.symbol != self.root
            || carrier.scope_depth != self.frame
            || carrier.origin != carrier.declaration
            || carrier.declaration.source_id() != older.marker.source_id()
            || carrier.declaration.source_id() != younger.marker.source_id()
            || !(older.marker.start() < carrier.declaration.start()
                && carrier.declaration.start() < younger.marker.start())
        {
            return None;
        }
        if Some(explicit.as_slice()) != self.second_peer_exit.as_ref().map(|rows| rows.as_slice())
            || body_facts.iter().any(|row| {
                matches!(
                    row.target(),
                    PlannerDropTarget::Named(root) if root == older.root || root == younger.root
                ) && ![natural_point, explicit_point].contains(&row.point())
            })
        {
            return None;
        }
        let retirement = mixed_cleanup::CheckedPeerExitPair::authenticate(
            [natural_point, explicit_point],
            [natural, explicit],
            peers.drop_order(),
        )?;
        let source = checker.source_unit;
        let rows = retirement.unit_rows(source);
        #[cfg(test)]
        if tests::observing_three() {
            tests::assert_same_round_replay_guards(self, checker, edges, unaffected, body_facts);
            tests::observe_three(ThreeRootReceipt {
                frame: self.frame,
                births: [
                    (older.root, older.formation, self.frame),
                    (carrier.symbol, self.formed, carrier.scope_depth),
                    (younger.root, younger.formation, self.frame),
                ],
                caller: self.callable,
                split: (split.control, 1 - split.absent_arm),
                body: UnitStatementId::new(checker.source_unit, self.body),
                points: [natural_point, explicit_point]
                    .map(|point| point.into_unit(checker.source_unit)),
                rows,
                planner_rows: retirement.planner_rows(),
            });
        }
        Some(MixedLoopSameRoundPeers::new(
            self.frame,
            [older, younger]
                .map(|peer| MixedLoopPeerBirth::new(peer.root, peer.formation, peer.marker)),
            rows,
        ))
    }

    fn mixed_plan(
        &self,
        checker: &Checker<'_>,
        backedge: &ValueState,
        body_facts: &[PlannerDropFact],
        deferred: &[UnitOwnershipDeferredFact],
    ) -> Option<(
        UnitOwnershipDeferredFact,
        crate::ownership_checking::MixedLoopPlan,
    )> {
        mixed_cleanup::PendingCleanupPair::seal(
            self,
            checker,
            self.edge.as_ref()?,
            backedge,
            body_facts,
            deferred,
        )?
        .into_plan(self, checker)
    }

    fn seal(
        self,
        checker: &Checker<'_>,
        backedge: &ValueState,
        body_facts: &[PlannerDropFact],
        deferred: &[UnitOwnershipDeferredFact],
    ) -> Option<PreparedLoopResource> {
        // An outer invariant can never enter the legacy natural-only route.
        if self.outer.is_some() || self.composite_outer.is_some() {
            return None;
        }
        let edge = self.edge.as_ref()?;
        let cleanup = PlannerDropPoint::AfterStatement(self.body);
        #[cfg(test)]
        if self.second_peer.is_none() {
            tests::observe(&self, checker, edge, backedge, body_facts, deferred);
        }
        // Do not let a zero-drop explicit transfer masquerade as the only
        // natural backedge. A mixed receipt must validate all observed points.
        if self.callback_retained || self.peer.is_some() {
            return None;
        }
        if self.saw_transfer
            || !settled(backedge)
            || backedge.values != edge.unaffected
            || !backedge.values.is_empty()
            || body_facts.iter().any(|drop| {
                drop.point() == cleanup
                    || drop.target() == PlannerDropTarget::Named(self.root)
                    || matches!(drop.point(), PlannerDropPoint::ControlTransfer(_))
            })
            || !deferred.contains(&UnitOwnershipDeferredFact::new(
                self.control,
                OwnershipDeferredReason::ResourceLifetime,
            ))
            || !self.tail.iter().copied().all(|expr| {
                static_output(checker, expr).is_some() || scalar_write(checker, expr, self.root)
            })
        {
            return None;
        }
        let qualify = |id| UnitStatementId::new(checker.source_unit, id);
        Some(PreparedLoopResource {
            callable: self.callable,
            marker: UnitOwnershipDeferredFact::new(
                self.control,
                OwnershipDeferredReason::ResourceLifetime,
            ),
            loop_statement: qualify(self.statement),
            body: qualify(self.body),
            cleanup: cleanup.into_unit(checker.source_unit),
            condition: self.condition,
            control: self.control,
            formed: self.formed,
            original: edge.retained.origin,
            resource: self.resource,
            root: self.root,
            call: edge.transferred.call,
            argument: edge.transferred.argument,
            callee: edge.transferred.free_declaration()?,
            absent_arm: edge.absent_arm,
        })
    }
}

fn scalar_type(checker: &Checker<'_>, ty: UnitTypeId) -> bool {
    use crate::type_checking::UnitTypeKind;
    matches!(
        checker.typed.types().get(ty),
        Some(UnitTypeKind::Builtin(
            BuiltinType::Int | BuiltinType::Boolean
        ))
    )
}

fn scalar(checker: &Checker<'_>, expression: ExpressionId, root: UnitSymbolId) -> bool {
    let id = checker.unit_expression(expression);
    if !checker
        .typed
        .expression_type(id)
        .is_some_and(|ty| scalar_type(checker, ty))
    {
        return false;
    }
    let Ok(node) = checker.parsed.ast().expressions().get(expression) else {
        return false;
    };
    match node.payload() {
        Expression::Name => checker
            .place(expression)
            .ok()
            .flatten()
            .is_some_and(|place| place.is_root() && place.root() != root),
        Expression::Literal(LiteralKind::Integer(_) | LiteralKind::Boolean(_)) => true,
        Expression::Group { expression } => scalar(checker, *expression, root),
        Expression::Prefix {
            operator: PrefixOperator::Not,
            operand,
            ..
        } => scalar(checker, *operand, root),
        Expression::Binary {
            operator: BinaryOperator::Add | BinaryOperator::Subtract,
            left,
            right,
            ..
        } => scalar(checker, *left, root) && scalar(checker, *right, root),
        _ => false,
    }
}

fn scalar_write(checker: &Checker<'_>, expression: ExpressionId, root: UnitSymbolId) -> bool {
    let Ok(node) = checker.parsed.ast().expressions().get(expression) else {
        return false;
    };
    let Expression::Assignment {
        target,
        operator: AssignmentOperator::Assign,
        value,
        ..
    } = node.payload()
    else {
        return false;
    };
    checker
        .typed
        .assignment(checker.unit_expression(expression))
        .is_some_and(|row| {
            row.falls_through()
                && scalar_type(checker, row.target_type())
                && row.value() == checker.unit_expression(*value)
        })
        && checker.place(*target).ok().flatten().is_some_and(|place| {
            place.is_root()
                && place.root() != root
                && checker.symbol_kind(place.root())
                    == Some(crate::name_resolution::SymbolKind::Variable)
        })
        && scalar(checker, *value, root)
}

mod mixed_cleanup;
#[cfg(test)]
mod tests;

impl super::Preparation {
    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn seal_loop(
        &mut self,
        mut watch: Watch,
        checker: &Checker<'_>,
        backedge: &ValueState,
        drops: &[PlannerDropFact],
        deferred: &[UnitOwnershipDeferredFact],
    ) -> Option<crate::ownership_checking::PreparedLoopResource> {
        if watch.is_outer_break() {
            return None;
        }
        if let Some(outer) = watch.outer.as_mut() {
            outer.natural(watch.statement, true, backedge, drops);
        }
        if let Some(plans) = self.mixed_loop_plans.as_mut()
            && let Some(plan) = watch.mixed_plan(checker, backedge, drops, deferred)
        {
            plans.push(plan);
        }
        watch.seal(checker, backedge, drops, deferred)
    }
}
