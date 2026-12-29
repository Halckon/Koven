//! A straight-line continuation after an authenticated conditional transfer.
//! This is a source eligibility check, not a new lowering path.
use super::*;
use crate::{
    parser::{BinaryOperator, LiteralKind, StringPart},
    type_checking::{UnitDisplayTarget, UnitInterpolationPart, UnitTypeKind, is_integer_builtin},
};

fn expression(checker: &Checker<'_>, stmt: StatementId) -> Option<ExpressionId> {
    let Statement::Expression { expression } =
        *checker.parsed.ast().statements().get(stmt).ok()?.payload()
    else {
        return None;
    };
    Some(expression)
}

fn elements<'a>(checker: &'a Checker<'_>, arm: StatementId) -> Option<&'a [StatementId]> {
    match checker.parsed.ast().statements().get(arm).ok()?.payload() {
        Statement::Block { elements } | Statement::ControlBody { elements } => Some(elements),
        _ => None,
    }
}

pub(super) fn arm_expression(checker: &Checker<'_>, arm: StatementId) -> Option<UnitExpressionId> {
    let [row] = elements(checker, arm)? else {
        return None;
    };
    expression(checker, *row).map(|id| checker.unit_expression(id))
}

pub(super) fn ordinary_expr(checker: &Checker<'_>, id: ExpressionId) -> bool {
    let unit = checker.unit_expression(id);
    if checker.typed.expression_falls_through(unit) == Some(false) {
        return false;
    }
    let Ok(row) = checker.parsed.ast().expressions().get(id) else {
        return false;
    };
    let sub = |expr| ordinary_expr(checker, expr);
    match row.payload() {
        Expression::Name | Expression::This | Expression::Literal(_) => true,
        Expression::Group { expression } | Expression::TypeTest { expression, .. } => {
            sub(*expression)
        }
        Expression::Prefix { operand, .. } => sub(*operand),
        Expression::String { parts } => parts.iter().all(|part| match *part {
            StringPart::Text(_) => true,
            StringPart::Interpolation { expression, .. } => sub(expression),
            StringPart::Error(_) => false,
        }),
        Expression::Member {
            receiver,
            safe: false,
            ..
        } => sub(*receiver),
        Expression::Call {
            callee, arguments, ..
        } => {
            (checker.typed.call(unit).is_some_and(|call| !call.aborts())
                || checker.typed.construction(unit).is_some())
                && sub(*callee)
                && arguments.iter().all(|argument| sub(argument.value))
        }
        // Additional local control transfers are intentionally not admitted.
        _ => false,
    }
}

// Only a literal or actual field/name place in this source, never a call,
// computed index, user-defined comparison, or mixed-width conversion.
fn comparison_operand(checker: &Checker<'_>, id: ExpressionId) -> bool {
    let typed = checker.typed;
    if typed.expression_falls_through(checker.unit_expression(id)) != Some(true) {
        return false;
    }
    let Ok(node) = checker.parsed.ast().expressions().get(id) else {
        return false;
    };
    match node.payload() {
        Expression::Literal(LiteralKind::Integer(_)) => true,
        Expression::Name | Expression::This => checker.place(id).ok().flatten().is_some(),
        Expression::Member {
            receiver,
            safe: false,
            ..
        } => checker.place(id).ok().flatten().is_some() && comparison_operand(checker, *receiver),
        Expression::Group { expression } => comparison_operand(checker, *expression),
        _ => false,
    }
}

pub(super) fn comparison_output(
    checker: &Checker<'_>,
    stmt: StatementId,
) -> Option<UnitExpressionId> {
    let call = expression(checker, stmt)?;
    let argument = checker.unit_expression(output::typed_output_operand(checker, call)?);
    let typed = checker.typed;
    let mut parts = typed
        .interpolation_plan(argument)?
        .iter()
        .filter(|part| !matches!(part, UnitInterpolationPart::Text(_)));
    let &UnitInterpolationPart::Format {
        operand,
        target: UnitDisplayTarget::Builtin(BuiltinType::Boolean),
    } = parts.next()?
    else {
        return None;
    };
    if operand.source_unit() != checker.source_unit || parts.next().is_some() {
        return None;
    }
    let Expression::Binary {
        left,
        right,
        operator:
            BinaryOperator::Less
            | BinaryOperator::LessEqual
            | BinaryOperator::Greater
            | BinaryOperator::GreaterEqual,
        ..
    } = checker
        .parsed
        .ast()
        .expressions()
        .get(operand.expression())
        .ok()?
        .payload()
    else {
        return None;
    };
    let ty = typed.expression_type(checker.unit_expression(*left))?;
    let call = checker.unit_expression(call);
    (matches!(typed.types().get(ty), Some(UnitTypeKind::Builtin(kind)) if is_integer_builtin(*kind))
        && typed.expression_type(checker.unit_expression(*right)) == Some(ty)
        && typed.expression_type(operand) == Some(typed.types().builtin(BuiltinType::Boolean)?)
        && [operand, call]
            .into_iter()
            .all(|id| typed.expression_falls_through(id) == Some(true))
        && comparison_operand(checker, *left)
        && comparison_operand(checker, *right))
    .then_some(call)
}

fn ordinary_statement(checker: &Checker<'_>, stmt: StatementId) -> bool {
    expression(checker, stmt).is_some_and(|id| ordinary_expr(checker, id))
}

pub(super) fn first_arm_expression(
    checker: &Checker<'_>,
    arm: StatementId,
) -> Option<UnitExpressionId> {
    Some(checker.unit_expression(expression(checker, *elements(checker, arm)?.first()?)?))
}

pub(super) fn ordinary_arm(checker: &Checker<'_>, arm: StatementId) -> bool {
    elements(checker, arm)
        .is_some_and(|rows| rows.iter().all(|&row| ordinary_statement(checker, row)))
}

pub(super) fn matches_transfer(
    checker: &Checker<'_>,
    arm: StatementId,
    transfer: UnitExpressionId,
    ordinary: bool,
) -> bool {
    if !ordinary {
        return arm_expression(checker, arm) == Some(transfer);
    }
    elements(checker, arm).is_some_and(|rows| {
        let Some((first, suffix)) = rows.split_first() else {
            return false;
        };
        expression(checker, *first).map(|id| checker.unit_expression(id)) == Some(transfer)
            && suffix.iter().all(|&row| ordinary_statement(checker, row))
    })
}

pub(super) fn split_site<'a>(
    checker: &Checker<'_>,
    body: &'a [StatementId],
) -> Option<(&'a [StatementId], StatementId, Option<StatementId>)> {
    let ast = checker.parsed.ast();
    let mut candidates = body.iter().enumerate().filter(|(_, stmt)| {
        expression(checker, **stmt).is_some_and(|id| {
            ast.expressions()
                .get(id)
                .is_ok_and(|row| matches!(row.payload(), Expression::If { .. }))
        })
    });
    let (at, &split) = candidates.next()?;
    if candidates.next().is_some() {
        return None;
    }
    // Treat a literal scalar and its exact completed read as one neutral
    // segment. Keep non-scalar locals, owner formation, and borrowed
    // observations in the prefix where their own evidence is required.
    let mut prefix = &body[..at];
    let mut suffix = &body[at + 1..];
    let mut terminal_binding = None;
    if let [binding] = suffix
        && output::scalar_literal(checker, *binding).is_some()
    {
        terminal_binding = Some(*binding);
        suffix = &[];
    } else if let [binding, first, rest @ ..] = suffix
        && output::scalar_output(checker, *binding, *first).is_some()
    {
        suffix = rest;
    } else if let ([head @ .., binding], [first, rest @ ..]) = (prefix, suffix)
        && output::scalar_output(checker, *binding, *first).is_some()
    {
        prefix = head;
        suffix = rest;
    }
    if !suffix.iter().all(|&stmt| {
        ordinary_statement(checker, stmt) || comparison_output(checker, stmt).is_some()
    }) {
        return None;
    }
    while let [head @ .., last] = prefix {
        if !ordinary_statement(checker, *last) {
            break;
        }
        prefix = head;
    }
    Some((prefix, split, terminal_binding))
}

pub(super) fn ordinary_tail_facts(facts: &[PlannerDropFact]) -> bool {
    facts.iter().all(|fact| {
        matches!(fact.target(), PlannerDropTarget::Temporary(_))
            && matches!(
                fact.point(),
                PlannerDropPoint::AfterStatement(_)
                    | PlannerDropPoint::AfterExpression(_)
                    | PlannerDropPoint::CallReturn(_)
            )
    })
}

impl Preparation {
    pub(in super::super) fn take_return(
        &mut self,
        checker: &Checker<'_>,
        id: ExpressionId,
        state: &ValueState,
        prior_facts: &[PlannerDropFact],
    ) -> Option<ReturnCandidate> {
        let returned = checker.unit_expression(id);
        let candidate = self.pending.take()?;
        if candidate
            .site
            .result
            .is_some_and(|row| row.late_peers.is_some())
        {
            self.check_late_peer_return(checker, returned, state, prior_facts, &candidate)?;
            return Some(candidate);
        }
        let ReturnCandidate {
            site,
            edge,
            frontier,
            early_drop,
            ..
        } = &candidate;
        if !checker.diagnostics.is_empty() || state.values != edge.unaffected || !settled(state) {
            return None;
        }
        if let Some([first, second]) = site.sequential
            && (edge.control != first
                || edge
                    .additional
                    .as_ref()
                    .and_then(|column| column.split)
                    .map(|(control, _)| control)
                    != Some(second))
        {
            return None;
        }
        if site.returned == returned && site.result.is_some_and(|row| row.output.is_none()) {
            // The source index ruled out any additional exit. Ordinary lowering
            // still owns its temporary cleanup; it may not drop a named owner
            // or discharge anything at a different control transfer here.
            if let Some(call) = site.result?.tail_output
                && (call.source_unit() != checker.source_unit
                    || output::completed_output_operand(checker, call.expression()).is_none())
            {
                return None;
            }
            let actual = prior_facts.get(*frontier..)?;
            if let Some(site) = site.result.and_then(|row| row.suffix) {
                return self
                    .suffix_finished
                    .as_ref()
                    .filter(|row| {
                        row.site.acquire == site.acquire
                            && row.site.close == site.close
                            && row.site.binding == site.binding
                            && row.body_control == edge.control
                            && actual
                                .iter()
                                .copied()
                                .filter(|fact| {
                                    matches!(fact.point(), PlannerDropPoint::ControlTransfer(_))
                                })
                                .eq([row.acquire_error, row.close_error])
                            && actual
                                .iter()
                                .copied()
                                .filter(|fact| {
                                    !matches!(fact.point(), PlannerDropPoint::ControlTransfer(_))
                                })
                                .all(|fact| ordinary_tail_facts(std::slice::from_ref(&fact)))
                    })
                    .map(|_| candidate);
            }
            return ordinary_tail_facts(actual).then_some(candidate);
        }
        let (output, preceding) = match (site.early, *early_drop) {
            (Some(early), None) if early.returned == returned => (early.early_output, None),
            (Some(early), Some(drop)) if site.returned == returned => {
                (early.late_output, Some((early.early_output, drop)))
            }
            (None, None) if site.returned == returned && site.result.is_some() => {
                (site.result?.output?, None)
            }
            (None, None) if site.returned == returned => (
                sole_common_exit(
                    checker,
                    site.sequential.map_or(edge.control, |[_, second]| second),
                    returned,
                )?,
                None,
            ),
            _ => return None,
        };
        let is_output = |fact: &PlannerDropFact, (statement, call, literal): OutputSite| {
            fact.target() == PlannerDropTarget::Temporary(literal)
                && [
                    PlannerDropPoint::AfterStatement(statement),
                    PlannerDropPoint::AfterExpression(call),
                    PlannerDropPoint::AfterExpression(literal),
                    PlannerDropPoint::CallReturn(call),
                ]
                .contains(&fact.point())
        };
        let tail = prior_facts.get(*frontier..)?;
        if preceding.is_some_and(|(_, row)| tail.iter().filter(|fact| **fact == row).count() != 1)
            || tail.iter().any(|fact| {
                !is_output(fact, output)
                    && !preceding
                        .is_some_and(|(prefix, row)| *fact == row || is_output(fact, prefix))
            })
        {
            return None;
        }
        Some(candidate)
    }

    pub(in super::super) fn seal_return(
        &mut self,
        checker: &Checker<'_>,
        id: ExpressionId,
        candidate: ReturnCandidate,
        actual: &[PlannerDropFact],
    ) {
        let ReturnCandidate {
            site,
            edge,
            frontier,
            early_drop,
            propagation_drops,
        } = candidate;
        let late_peer_closes = if site.result.is_some_and(|row| row.late_peers.is_some()) {
            let Some(closes) = self.seal_late_peers(checker) else {
                return;
            };
            Some(closes)
        } else {
            None
        };
        let (preceding, additional_rank) = {
            let primary = (edge.original_rank, &edge.retained);
            let mut ranked = [primary; 2];
            let count = if let Some(additional) = &edge.additional {
                ranked[1] = (additional.rank, &additional.retained);
                2
            } else {
                1
            };
            let Some(order) = exit_order::checked_exit_order(
                id,
                if late_peer_closes.is_some() {
                    &[]
                } else {
                    &edge.unaffected
                },
                &ranked[..count],
                actual,
            ) else {
                return;
            };
            let mut preceding = None;
            let mut added = None;
            for (rank, lane) in order.enumerate() {
                if lane == exit_order::ExitLane::Conditional(edge.retained.symbol) {
                    preceding = Some(rank);
                }
                if edge.additional.as_ref().is_some_and(|column| {
                    lane == exit_order::ExitLane::Conditional(column.retained.symbol)
                }) {
                    added = Some(rank);
                }
            }
            let Some(preceding) = preceding else {
                return;
            };
            (preceding, added)
        };
        let returned = checker.unit_expression(id);
        if site.early.is_some_and(|early| early.returned == returned) {
            let [row] = actual else {
                return;
            };
            if early_drop.is_none() {
                self.pending = Some(ReturnCandidate {
                    site,
                    edge,
                    frontier,
                    early_drop: Some(*row),
                    propagation_drops,
                });
            }
            return;
        }
        if site.returned != returned {
            return;
        }
        let early = match (site.early, early_drop) {
            (Some(site), Some(drop)) => Some((site.control, drop.into_unit(checker.source_unit))),
            (None, None) => None,
            _ => return,
        };
        let root = edge.retained.symbol;
        let Some(resource) = checker.typed.symbol_type(root) else {
            return;
        };
        let acquisitions = site
            .result
            .and_then(|result| result.derived.zip(result.second))
            .and_then(|(first, second)| {
                exit_order::acquisition_order(
                    checker,
                    &edge,
                    first,
                    second,
                    late_peer_closes.as_ref(),
                )
            });
        if site.result.is_some_and(|result| result.second.is_some()) && acquisitions.is_none() {
            return;
        }
        let third_acquisition = if let Some((root, member)) = site.result.and_then(|row| row.third)
        {
            let (expected, rank) = edge
                .additional
                .as_ref()
                .map_or((edge.retained.symbol, 0), |column| {
                    (column.retained.symbol, 1)
                });
            if (late_peer_closes.is_none() && root != expected)
                || preceding != rank
                || acquisitions.is_none()
            {
                return;
            }
            let Some(rows) =
                self.third_acquisition_drops(checker, member, &edge, late_peer_closes.is_some())
            else {
                return;
            };
            Some(rows)
        } else {
            None
        };
        let inter_acquisition_drop = match (
            acquisitions,
            site.result.and_then(|result| result.member_observation),
        ) {
            (Some((_, second)), Some(observation)) => {
                let Some(row) = self.inter_acquisition_drop(checker, observation, second) else {
                    return;
                };
                Some(row)
            }
            _ => None,
        };
        let additional = match (additional_rank, edge.additional) {
            (Some(rank), Some(column)) => {
                let propagation = site.result.and_then(|row| row.next_close);
                if propagation.is_none() != column.transfer.free_declaration().is_some() {
                    return;
                }
                Some(super::super::super::super::PreparedResourceColumn {
                    root: column.retained.symbol,
                    original: column.retained.origin,
                    resource: column.resource,
                    call: column.transfer.call,
                    argument: column.transfer.argument,
                    callee: column.transfer.target,
                    propagation,
                    error_drop: column
                        .error_drop
                        .map(|row| row.into_unit(checker.source_unit)),
                    rank,
                    opposite: column.opposite,
                    split: column.split.map(|(control, arm)| {
                        (
                            UnitOwnershipDeferredFact::new(
                                control,
                                OwnershipDeferredReason::ResourceLifetime,
                            ),
                            arm,
                        )
                    }),
                })
            }
            (None, None) => None,
            _ => return,
        };
        let suffix_errors = if site.result.is_some_and(|row| row.suffix.is_some()) {
            let Some(row) = self.suffix_finished.take() else {
                return;
            };
            if row.body_control != edge.control
                || preceding != 0
                || additional.is_some()
                || third_acquisition.is_some()
            {
                return;
            }
            Some(
                [row.acquire_error, row.close_error]
                    .map(|fact| fact.into_unit(checker.source_unit)),
            )
        } else {
            None
        };
        self.completed.insert(
            edge.control,
            super::super::super::super::PreparedPartialResource {
                guarded: None,
                #[cfg(any(test, feature = "e2-two-source-test-support"))]
                pending_factory: site.staged_factory.map(|factory| factory.pending()),
                callable: site.callable,
                control: edge.control,
                marker: UnitOwnershipDeferredFact::new(
                    edge.control,
                    OwnershipDeferredReason::ResourceLifetime,
                ),
                reinit: edge.reinit.map(|inner| {
                    super::super::super::super::PreparedResourceReinit {
                        marker: UnitOwnershipDeferredFact::new(
                            inner.control,
                            OwnershipDeferredReason::ResourceLifetime,
                        ),
                        replacement_arm: inner.replacement_arm,
                        assignment: inner.assignment,
                        formation: inner.formation,
                        replacement: inner.replacement.origin,
                    }
                }),
                additional,
                returned: site.returned,
                propagation: site.result.map(|row| row.propagation),
                propagation_drops: propagation_drops
                    .into_iter()
                    .map(|row| row.into_unit(checker.source_unit))
                    .collect(),
                third_acquisition,
                late_peer_closes,
                acquisitions,
                inter_acquisition_drop,
                suffix_errors,
                early,
                absent_arm: edge.absent_arm,
                root,
                original: edge.retained.origin,
                resource,
                call: edge.transferred.call,
                argument: edge.transferred.argument,
                callee: edge.transferred.target,
                preceding,
                ordinary: actual
                    .iter()
                    .map(|fact| fact.into_unit(checker.source_unit))
                    .collect(),
            },
        );
    }
}
