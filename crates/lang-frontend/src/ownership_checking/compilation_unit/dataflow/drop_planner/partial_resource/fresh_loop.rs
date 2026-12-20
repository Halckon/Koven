//! A fresh owner closed on the normal body edge; no executable authority yet.
use super::*;
use crate::{
    parser::{AssignmentOperator, BinaryOperator, LiteralKind, PrefixOperator, VariableKind},
    source::Span,
    type_checking::{UnitStatementId, UnitTypeId},
};

use crate::ownership_checking::PreparedLoopResource;
mod guard;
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

struct PeerBirth {
    root: UnitSymbolId,
    formation: UnitExpressionId,
    marker: Span,
    precedes_carrier: bool,
    value: Option<OwnedValue>,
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
            || !entry.values.is_empty()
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
        let resource_birth = |statement| {
            let Statement::LocalVariable { declaration } =
                ast.statements().get(statement).ok()?.payload()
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
        let (split, tail, second_birth) = if expression(*second).is_some() {
            (*second, rest, None)
        } else if checker.mixed_loop.is_some() {
            let [split, tail @ ..] = rest else {
                return None;
            };
            (*split, tail, Some(resource_birth(*second)?))
        } else {
            return None;
        };
        let first_birth = resource_birth(*first)?;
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
        let ((root, formed, resource, _), peer, paired_site) =
            if let Some(second_birth) = second_birth {
                let first_site = retained_callback::find_site(checker, arms, first_birth.0);
                let second_site = retained_callback::find_site(checker, arms, second_birth.0);
                let (carrier, spectator, precedes_carrier, site) = match (first_site, second_site) {
                    (Some(site), None) => (first_birth, second_birth, false, site),
                    (None, Some(site)) => (second_birth, first_birth, true, site),
                    _ => return None,
                };
                let (peer_root, peer_formation, peer_resource, peer_marker) = spectator;
                if peer_root == carrier.0
                    || peer_resource != carrier.2
                    || peer_formation == carrier.1
                    || peer_marker.source_id() != carrier.3.source_id()
                    || peer_marker.start() == carrier.3.start()
                    || (peer_marker.start() < carrier.3.start()) != precedes_carrier
                {
                    return None;
                }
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
                )
            } else {
                (first_birth, None, None)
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
        let tail = tail
            .iter()
            .copied()
            .map(expression)
            .collect::<Option<Vec<_>>>()?;
        let expected = guard::expected(checker, &tail, root);
        let callback_site = if checker.mixed_loop.is_some()
            && expected.is_some_and(|guard| guard.role == TransferExit::Continue)
        {
            paired_site.or_else(|| retained_callback::find_site(checker, arms, root))
        } else {
            None
        };
        if peer.is_some() && callback_site.is_none() {
            return None;
        }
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

    fn callback_values<'a>(&self, state: &'a ValueState) -> Option<&'a OwnedValue> {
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
    pub(in crate::ownership_checking::compilation_unit::dataflow) fn observe_transfer(
        &mut self,
        checker: &Checker<'_>,
        (role, expression): (TransferExit, ExpressionId),
        scope: Option<UnitStatementId>,
        boundaries: &[usize],
        facts: &[PlannerDropFact],
        state: &ValueState,
    ) {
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
        let edge = self.edge.as_ref()?;
        let cleanup = PlannerDropPoint::AfterStatement(self.body);
        #[cfg(test)]
        tests::observe(&self, checker, edge, backedge, body_facts, deferred);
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
        watch: Watch,
        checker: &Checker<'_>,
        backedge: &ValueState,
        drops: &[PlannerDropFact],
        deferred: &[UnitOwnershipDeferredFact],
    ) -> Option<crate::ownership_checking::PreparedLoopResource> {
        if let Some(plans) = self.mixed_loop_plans.as_mut()
            && let Some(plan) = watch.mixed_plan(checker, backedge, drops, deferred)
        {
            plans.push(plan);
        }
        watch.seal(checker, backedge, drops, deferred)
    }
}
