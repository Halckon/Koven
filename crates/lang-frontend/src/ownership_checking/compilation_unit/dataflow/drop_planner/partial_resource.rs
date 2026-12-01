//! Private evidence at a checked two-edge resource join; never a cleanup plan.
//! Production preparation only; never an execution capability until consumed.

mod early_exit;
mod exit_order;
use early_exit::{EarlySite, OutputSite, early_exit};
pub(super) mod fresh_loop;
mod multi;

use super::{
    Checker, OwnedValue, OwnershipDeferredReason, PlannerDropFact, PlannerDropPoint,
    PlannerDropTarget, UnitExpressionId, UnitOwnershipDeferredFact, UnitSymbolId, ValueState,
};
use crate::{
    ast::{ExpressionId, StatementId},
    name_resolution::DeclarationId,
    ownership_checking::{UnitCallArgumentOwnershipKind, UnitValueDeliveryKind},
    parser::{Expression, Statement, StringPart},
    type_checking::{BuiltinType, ParameterMode, UnitCallTarget},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct NormalResourceMove {
    pub(super) call: UnitExpressionId,
    pub(super) argument: UnitExpressionId,
    pub(super) declaration: DeclarationId,
    pub(super) root: UnitSymbolId,
}

// The type descriptor alone cannot prove that the argument completed or that
// the chosen call returned normally. The checked delivery alone cannot prove
// which typed call/ABI completed. Require both producers.
pub(super) fn observe_normal_resource_move(
    checker: &Checker<'_>,
    call: UnitExpressionId,
    root: UnitSymbolId,
) -> Option<NormalResourceMove> {
    if !checker.diagnostics.is_empty()
        || call.source_unit() != checker.source_unit
        || root.source_unit() != checker.source_unit
        || checker.call_dispatch.get(&call) != Some(&true)
        || !checker.entered_calls.contains(&call)
    {
        return None;
    }
    let typed = checker.typed;
    let descriptor = typed.call(call)?;
    let UnitCallTarget::Declaration(declaration) = descriptor.target() else {
        return None;
    };
    let [parameter] = descriptor.arguments() else {
        return None;
    };
    let [contract] = checker.contracts_by_call.get(&call)?.as_slice() else {
        return None;
    };
    let argument = contract.argument();
    if descriptor.expression() != call
        || descriptor.receiver().is_some()
        || descriptor.aborts()
        || Some(descriptor.return_type()) != typed.types().builtin(BuiltinType::Unit)
        || parameter.argument_index() != 0
        || parameter.parameter_index() != 0
        || parameter.mode() != ParameterMode::Value
        || parameter.parameter_type() != contract.parameter_type()
        || Some(contract.parameter_type()) != typed.symbol_type(root)
        || typed.is_resource_type(contract.parameter_type()) != Some(true)
        || contract.call() != call
        || contract.parameter_index() != 0
        || contract.kind() != UnitCallArgumentOwnershipKind::Value
        || contract.crosses_thread()
        || argument.source_unit() != checker.source_unit
        || !checker.completed_arguments.contains(&argument)
    {
        return None;
    }
    let mut deliveries = checker
        .value_deliveries
        .iter()
        .filter(|row| row.call() == call && row.argument() == argument);
    let delivery = deliveries.next()?;
    if deliveries.next().is_some()
        || delivery.kind() != UnitValueDeliveryKind::Move
        || !delivery
            .place()
            .is_some_and(|place| place.is_root() && place.root() == root)
    {
        return None;
    }
    Some(NormalResourceMove {
        call,
        argument,
        declaration,
        root,
    })
}

/// Closed ordinary if edges with one missing root. Exact generations of all
/// remaining roots and their relative order are preserved as planner values.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::ownership_checking::compilation_unit::dataflow) struct PartialResourceEdges {
    pub(super) control: UnitExpressionId,
    pub(super) transferred: NormalResourceMove,
    pub(super) absent_arm: usize,
    pub(super) retained: OwnedValue,
    /// Offset in the real pre-split lexical ownership sequence, not symbol order.
    pub(super) original_rank: usize,
    unaffected: Vec<OwnedValue>,
    reinit: Option<PartialResourceReinitEdge>,
    additional: Option<multi::AdditionalEdge>,
}

fn arm_expression(checker: &Checker<'_>, arm: StatementId) -> Option<UnitExpressionId> {
    let ast = checker.parsed.ast().statements();
    let (Statement::Block { elements } | Statement::ControlBody { elements }) =
        ast.get(arm).ok()?.payload()
    else {
        return None;
    };
    let [element] = elements.as_slice() else {
        return None;
    };
    let Statement::Expression { expression } = ast.get(*element).ok()?.payload() else {
        return None;
    };
    Some(checker.unit_expression(*expression))
}

fn settled(state: &ValueState) -> bool {
    state.pending_loans.is_empty()
        && state.pending_temporaries.is_empty()
        && state.pending_borrows.is_empty()
        && state.pending_capture_borrows.is_empty()
        && state.borrow_bindings.is_empty()
        && state.pending_borrow_results.is_empty()
        && state.replacements.is_empty()
        && state.closures.is_empty()
        && state.iterations.is_empty()
        && state.this.is_none()
}

fn partial_edges(
    checker: &Checker<'_>,
    control: UnitExpressionId,
    arms: [StatementId; 2],
    incoming: &ValueState,
    continuations: &[ValueState],
    call: UnitExpressionId,
    root: UnitSymbolId,
    reinit: Option<PartialResourceReinitEdge>,
) -> Option<PartialResourceEdges> {
    let [then, otherwise] = continuations else {
        return None;
    };
    if control.source_unit() != checker.source_unit {
        return None;
    }
    // Neither the retained nor the missing owner may be backed by an
    // unfinished transport, a live borrow/capture, or a replacement in flight.
    if ![incoming, then, otherwise].into_iter().all(settled) {
        return None;
    }
    let transferred = observe_normal_resource_move(checker, call, root)?;
    let mut roots = incoming
        .values
        .iter()
        .enumerate()
        .filter(|(_, value)| value.symbol == root);
    let (original_rank, original) = roots.next()?;
    if roots.next().is_some() {
        return None;
    }
    let absent_arm = match (
        then.position(root).is_none(),
        otherwise.position(root).is_none(),
    ) {
        (true, false) => 0,
        (false, true) => 1,
        _ => return None,
    };
    if reinit.is_none() && arm_expression(checker, arms[absent_arm]) != Some(transferred.call) {
        return None;
    }
    let missing = &continuations[absent_arm].values;
    let present = &continuations[1 - absent_arm].values;
    if present != &incoming.values
        || !missing
            .iter()
            .eq(incoming.values.iter().filter(|value| value.symbol != root))
    {
        return None;
    }
    Some(PartialResourceEdges {
        control,
        transferred,
        absent_arm,
        retained: original.clone(),
        original_rank,
        unaffected: missing.clone(),
        reinit,
        additional: None,
    })
}

fn static_output(checker: &Checker<'_>, expression: ExpressionId) -> Option<ExpressionId> {
    let call_id = checker.unit_expression(expression);
    let call = checker.typed.call(call_id)?;
    if !call.prints_line()
        || call.aborts()
        || call.receiver().is_some()
        || call.result_source() != crate::type_checking::CallableResultSource::Owned
        || Some(call.return_type()) != checker.typed.types().builtin(BuiltinType::Unit)
        || checker.call_dispatch.get(&call_id) != Some(&true)
    {
        return None;
    }
    let ast = checker.parsed.ast().expressions();
    let Ok(node) = ast.get(expression) else {
        return None;
    };
    let Expression::Call { arguments, .. } = node.payload() else {
        return None;
    };
    let [argument] = arguments.as_slice() else {
        return None;
    };
    let value = ast.get(argument.value).ok()?;
    let operand = checker.unit_expression(argument.value);
    (argument.named_prefix.is_none()
        && argument.mode_marker.is_none()
        && checker.completed_arguments.contains(&operand)
        && checker.typed.expression_type(operand)
            == checker.typed.types().builtin(BuiltinType::String)
        && matches!(value.payload(), Expression::String { parts, .. }
            if parts.iter().all(|part| matches!(part, StringPart::Text(_)))))
    .then_some(argument.value)
}

fn sole_common_exit(
    checker: &Checker<'_>,
    join: UnitExpressionId,
    returned: UnitExpressionId,
) -> Option<(StatementId, ExpressionId, ExpressionId)> {
    let ast = checker.parsed.ast();
    let Ok(returned_node) = ast.expressions().get(returned.expression()) else {
        return None;
    };
    if join.source_unit() != checker.source_unit
        || returned.source_unit() != checker.source_unit
        || !matches!(
            returned_node.payload(),
            Expression::Return { value: None, .. }
        )
    {
        return None;
    }
    let statement_expression = |statement| {
        let node = ast.statements().get(statement).ok()?;
        let Statement::Expression { expression } = node.payload() else {
            return None;
        };
        Some(*expression)
    };
    let mut scopes = ast.statements().iter().filter_map(|(_, node)| {
        let Statement::Block { elements } = node.payload() else {
            return None;
        };
        match elements.as_slice() {
            [.., split, neutral, exit]
                if statement_expression(*split) == Some(join.expression())
                    && statement_expression(*exit) == Some(returned.expression()) =>
            {
                let expression = statement_expression(*neutral)?;
                Some((*neutral, expression, static_output(checker, expression)?))
            }
            _ => None,
        }
    });
    let site = scopes.next()?;
    scopes.next().is_none().then_some(site)
}

use crate::{
    parser::{FunctionBody, FunctionForm, Item},
    type_checking::UnitItemId,
};
use std::collections::BTreeMap;

#[derive(Clone, Copy)]
struct Site {
    callable: UnitItemId,
    returned: UnitExpressionId,
    parameter_count: usize,
    early: Option<EarlySite>,
    multiple: bool,
    sequential: Option<[UnitExpressionId; 2]>,
}

#[derive(Clone, Debug)]
struct ReinitWatch {
    outer: UnitExpressionId,
    inner: UnitExpressionId,
    original: OwnedValue,
    moving_arm: usize,
    moved_call: UnitExpressionId,
    inner_edge: Option<PartialResourceReinitEdge>,
}

fn two_arm_statements(
    checker: &Checker<'_>,
    statement: StatementId,
) -> Option<[UnitExpressionId; 2]> {
    let ast = checker.parsed.ast().statements();
    let (Statement::Block { elements } | Statement::ControlBody { elements }) =
        ast.get(statement).ok()?.payload()
    else {
        return None;
    };
    let [first, second] = elements.as_slice() else {
        return None;
    };
    let expression = |statement| {
        let Statement::Expression { expression } = ast.get(statement).ok()?.payload() else {
            return None;
        };
        Some(checker.unit_expression(*expression))
    };
    Some([expression(*first)?, expression(*second)?])
}

// Recognize once, lazily after the first potentially partial resource split.
// Dynamic checks, not this index, authenticate roots, effects and completion.
fn sites(checker: &Checker<'_>) -> BTreeMap<UnitExpressionId, Site> {
    let ast = checker.parsed.ast();
    let expression = |id| {
        let Statement::Expression { expression } = ast.statements().get(id).ok()?.payload() else {
            return None;
        };
        Some(*expression)
    };
    checker
        .parsed
        .roots()
        .iter()
        .filter_map(|&item| {
            let Item::Function {
                form:
                    FunctionForm::Explicit {
                        body: FunctionBody::Block(body),
                        ..
                    },
                type_parameters,
                extension_receiver: None,
                parameters,
                ..
            } = ast.items().get(item).ok()?.payload()
            else {
                return None;
            };
            if !type_parameters.is_empty() || !matches!(parameters.len(), 1..=3) {
                return None;
            }
            let Statement::Block { elements } = ast.statements().get(*body).ok()?.payload() else {
                return None;
            };
            let sequence = match elements.as_slice() {
                [_, _, _, first, second, _, _] if parameters.len() == 2 => Some([
                    checker.unit_expression(expression(*first)?),
                    checker.unit_expression(expression(*second)?),
                ]),
                _ => None,
            };
            let (first, second, split, returned, early) = match elements.as_slice() {
                [first, _, last, _, split, _, returned] if sequence.is_some() => {
                    (*first, *last, *split, *returned, None)
                }
                [first, second, split, _, returned] if parameters.len() <= 2 => {
                    (*first, *second, *split, *returned, None)
                }
                [first, _, last, split, _, returned] if parameters.len() == 1 => {
                    (*first, *last, *split, *returned, None)
                }
                [first, second, split, dispatch, output, returned] if parameters.len() >= 2 => (
                    *first,
                    *second,
                    *split,
                    *returned,
                    Some((*dispatch, *output)),
                ),
                _ => return None,
            };
            // A one-formal six-statement body is the separate two-column
            // slice: three lexical owners, two Own calls, one common exit.
            let (first, second, split, returned, early, middle) = match elements.as_slice() {
                [first, middle, last, _, split, _, returned] if sequence.is_some() => {
                    (*first, *last, *split, *returned, None, Some(*middle))
                }
                [first, middle, last, split, _, returned] if parameters.len() == 1 => {
                    (*first, *last, *split, *returned, None, Some(*middle))
                }
                _ => (first, second, split, returned, early, None),
            };
            for statement in [Some(first), middle, Some(second)].into_iter().flatten() {
                let Statement::LocalVariable { declaration } =
                    ast.statements().get(statement).ok()?.payload()
                else {
                    return None;
                };
                let Item::Variable { initializer, .. } =
                    ast.items().get(*declaration).ok()?.payload()
                else {
                    return None;
                };
                let descriptor = checker
                    .typed
                    .construction(checker.unit_expression(*initializer))?;
                if checker.typed.is_resource_type(descriptor.result_type()) != Some(true) {
                    return None;
                }
            }
            let control = expression(split)?;
            let returned = checker.unit_expression(expression(returned)?);
            let Expression::If { condition, .. } = ast.expressions().get(control).ok()?.payload()
            else {
                return None;
            };
            if checker
                .typed
                .expression_type(checker.unit_expression(*condition))
                != checker.typed.types().builtin(BuiltinType::Boolean)
                || !matches!(
                    ast.expressions().get(*condition).ok()?.payload(),
                    Expression::Name
                )
            {
                return None;
            }
            let control = checker.unit_expression(control);
            let early = if let Some((dispatch, output)) = early {
                Some(early_exit(checker, control, dispatch, output, returned)?)
            } else {
                sole_common_exit(checker, control, returned)?;
                None
            };
            if let Some([first, second]) = sequence {
                let selector = |control: UnitExpressionId| {
                    let Expression::If {
                        condition,
                        else_branch: Some(_),
                        ..
                    } = ast.expressions().get(control.expression()).ok()?.payload()
                    else {
                        return None;
                    };
                    let expression = checker.unit_expression(*condition);
                    let place = checker.place(*condition).ok()??;
                    (place.is_root()
                        && checker.symbol_kind(place.root())
                            == Some(crate::name_resolution::SymbolKind::ValueParameter)
                        && checker.typed.expression_type(expression)
                            == checker.typed.types().builtin(BuiltinType::Boolean)
                        && matches!(
                            ast.expressions().get(*condition).ok()?.payload(),
                            Expression::Name
                        ))
                    .then_some(place.root())
                };
                if selector(first)? == selector(second)? {
                    return None;
                }
            }
            Some((
                control,
                Site {
                    callable: UnitItemId::new(checker.source_unit, item),
                    returned,
                    parameter_count: parameters.len(),
                    early,
                    multiple: middle.is_some(),
                    sequential: sequence,
                },
            ))
        })
        .flat_map(|(control, site)| {
            std::iter::once((control, site)).chain(site.sequential.map(|[first, _]| (first, site)))
        })
        .collect()
}

#[derive(Default)]
pub(super) struct Preparation {
    sites: Option<BTreeMap<UnitExpressionId, Site>>,
    pub(super) fresh_loop: Option<Box<fresh_loop::Watch>>,
    pub(super) loop_receipts:
        BTreeMap<UnitExpressionId, crate::ownership_checking::PreparedLoopResource>,
    pending: Option<ReturnCandidate>,
    reinit: Option<Box<ReinitWatch>>,
    completed: BTreeMap<UnitExpressionId, super::super::super::PreparedPartialResource>,
}

pub(super) struct ReturnCandidate {
    site: Site,
    edge: PartialResourceEdges,
    frontier: usize,
    early_drop: Option<PlannerDropFact>,
}

impl Preparation {
    pub(super) fn begin_if(
        &mut self,
        checker: &Checker<'_>,
        id: ExpressionId,
        arms: [StatementId; 2],
        state: &ValueState,
    ) {
        if self.reinit.is_some() || checker.constant_control || !checker.diagnostics.is_empty() {
            return;
        }
        let [original, _] = state.values.as_slice() else {
            return;
        };
        if !checker
            .typed
            .symbol_type(original.symbol)
            .is_some_and(|ty| checker.typed.is_resource_type(ty) == Some(true))
        {
            return;
        }
        let Some((moving_arm, [call, inner])) = arms
            .into_iter()
            .enumerate()
            .find_map(|(arm, statement)| Some((arm, two_arm_statements(checker, statement)?)))
        else {
            return;
        };
        let control = checker.unit_expression(id);
        let site = self
            .sites
            .get_or_insert_with(|| sites(checker))
            .get(&control);
        let Some(site) = site.filter(|site| {
            matches!(
                (site.parameter_count, site.early.is_some()),
                (2, false) | (3, true)
            )
        }) else {
            return;
        };
        let ast = checker.parsed.ast().expressions();
        let Some(Expression::If {
            condition,
            else_branch: Some(_),
            ..
        }) = ast.get(inner.expression()).ok().map(|node| node.payload())
        else {
            return;
        };
        let Some(Expression::If {
            condition: outer_condition,
            ..
        }) = ast.get(id).ok().map(|node| node.payload())
        else {
            return;
        };
        let same_type = checker.typed.types().builtin(BuiltinType::Boolean);
        let place = |expression| {
            checker
                .place(expression)
                .ok()
                .flatten()
                .filter(|place| place.is_root())
        };
        if checker
            .typed
            .expression_type(checker.unit_expression(*condition))
            != same_type
            || !matches!(
                ast.get(*condition).ok().map(|node| node.payload()),
                Some(Expression::Name)
            )
            || !matches!((place(*outer_condition), place(*condition)),
                (Some(outer), Some(inner)) if outer.root() != inner.root())
            || !arm_expression(checker, arms[1 - moving_arm])
                .is_some_and(|expression| static_output(checker, expression.expression()).is_some())
            || observe_normal_resource_move(checker, call, original.symbol).is_none()
        {
            return;
        }
        if let Some(early) = site.early {
            // The three-way resource choice and the later exit dispatch must
            // retain independent, distinctly bound Bool selectors.
            let (Some(outer), Some(inner)) = (place(*outer_condition), place(*condition)) else {
                return;
            };
            let formal = |symbol| {
                checker.symbol_kind(symbol)
                    == Some(crate::name_resolution::SymbolKind::ValueParameter)
            };
            if early.condition == inner.root()
                || ![outer.root(), inner.root(), early.condition]
                    .into_iter()
                    .all(formal)
            {
                return;
            }
        }
        self.reinit = Some(Box::new(ReinitWatch {
            outer: control,
            inner,
            original: original.clone(),
            moving_arm,
            moved_call: call,
            inner_edge: None,
        }));
    }

    pub(super) fn discard_unsealed_if(&mut self, control: UnitExpressionId) {
        if self
            .reinit
            .as_ref()
            .is_some_and(|watch| watch.outer == control)
        {
            self.reinit = None;
        }
    }

    pub(super) fn observe_if(
        &mut self,
        checker: &Checker<'_>,
        id: ExpressionId,
        arms: [StatementId; 2],
        incoming: &ValueState,
        states: &[ValueState],
        facts_written: usize,
    ) {
        let [then, otherwise] = states else { return };
        let control = checker.unit_expression(id);
        if let Some(watch) = self
            .fresh_loop
            .as_mut()
            .filter(|watch| watch.control == control)
        {
            watch.observe_split(checker, arms, incoming, states);
        }
        if let Some(watch) = self.reinit.as_mut().filter(|watch| watch.inner == control) {
            watch.inner_edge = observe_partial_reinit_edge(
                checker,
                control,
                arms,
                incoming,
                states,
                &watch.original,
            );
            return;
        }
        let reinit = if self
            .reinit
            .as_ref()
            .is_some_and(|watch| watch.outer == control)
        {
            self.reinit.take()
        } else {
            None
        };
        if let Some(site) = self
            .sites
            .get_or_insert_with(|| sites(checker))
            .get(&control)
            .copied()
            && let Some([first, second]) = site.sequential
        {
            self.observe_sequential_columns(
                checker,
                control,
                [first, second],
                site,
                arms,
                incoming,
                states,
                facts_written,
            );
            return;
        }
        let Some(earlier) = incoming.values.first() else {
            return;
        };
        if !matches!(incoming.values.len(), 2 | 3) {
            return;
        }
        let root = earlier.symbol;
        let absent = match (
            then.position(root).is_none(),
            otherwise.position(root).is_none(),
        ) {
            (true, false) => 0,
            (false, true) => 1,
            _ => return,
        };
        if checker.constant_control || !checker.diagnostics.is_empty() {
            return;
        }
        let Some(site) = self
            .sites
            .get_or_insert_with(|| sites(checker))
            .remove(&control)
        else {
            return;
        };
        if self.pending.take().is_some() {
            return;
        }
        if site.multiple {
            if reinit.is_some() || site.early.is_some() {
                return;
            }
            let Some(edge) = multi::paired_columns(checker, control, arms, incoming, states) else {
                return;
            };
            self.pending = Some(ReturnCandidate {
                site,
                edge,
                frontier: facts_written,
                early_drop: None,
            });
            return;
        }
        if incoming.values.len() != 2 {
            return;
        }
        let (call, inner) = if let Some(watch) = reinit {
            let Some(inner) = watch.inner_edge else {
                return;
            };
            if !matches!(
                (site.parameter_count, site.early.is_some()),
                (2, false) | (3, true)
            ) || watch.original != *earlier
                || watch.moving_arm != absent
            {
                return;
            }
            (watch.moved_call, Some(inner))
        } else {
            if !matches!(
                (site.parameter_count, site.early.is_some()),
                (1, false) | (2, true)
            ) {
                return;
            }
            let Some(call) = arm_expression(checker, arms[absent]) else {
                return;
            };
            (call, None)
        };
        let Some(edge) = partial_edges(checker, control, arms, incoming, states, call, root, inner)
        else {
            return;
        };
        self.pending = Some(ReturnCandidate {
            site,
            edge,
            frontier: facts_written,
            early_drop: None,
        });
    }

    pub(super) fn take_return(
        &mut self,
        checker: &Checker<'_>,
        id: ExpressionId,
        state: &ValueState,
        prior_facts: &[PlannerDropFact],
    ) -> Option<ReturnCandidate> {
        let returned = checker.unit_expression(id);
        let candidate = self.pending.take()?;
        let ReturnCandidate {
            site,
            edge,
            frontier,
            early_drop,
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
        let (output, preceding) = match (site.early, *early_drop) {
            (Some(early), None) if early.returned == returned => (early.early_output, None),
            (Some(early), Some(drop)) if site.returned == returned => {
                (early.late_output, Some((early.early_output, drop)))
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

    pub(super) fn seal_return(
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
        } = candidate;
        let (preceding, additional_rank) = {
            let primary = (edge.original_rank, &edge.retained);
            let mut ranked = [primary; 2];
            let count = if let Some(additional) = &edge.additional {
                ranked[1] = (additional.rank, &additional.retained);
                2
            } else {
                1
            };
            let Some(order) =
                exit_order::checked_exit_order(id, &edge.unaffected, &ranked[..count], actual)
            else {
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
        self.completed.insert(
            edge.control,
            super::super::super::PreparedPartialResource {
                callable: site.callable,
                control: edge.control,
                marker: UnitOwnershipDeferredFact::new(
                    edge.control,
                    OwnershipDeferredReason::ResourceLifetime,
                ),
                reinit: edge
                    .reinit
                    .map(|inner| super::super::super::PreparedResourceReinit {
                        marker: UnitOwnershipDeferredFact::new(
                            inner.control,
                            OwnershipDeferredReason::ResourceLifetime,
                        ),
                        replacement_arm: inner.replacement_arm,
                        assignment: inner.assignment,
                        formation: inner.formation,
                        replacement: inner.replacement.origin,
                    }),
                additional: additional_rank.zip(edge.additional).map(|(rank, column)| {
                    super::super::super::PreparedResourceColumn {
                        root: column.retained.symbol,
                        original: column.retained.origin,
                        resource: column.resource,
                        call: column.transfer.call,
                        argument: column.transfer.argument,
                        callee: column.transfer.declaration,
                        rank,
                        split: column.split.map(|(control, arm)| {
                            (
                                UnitOwnershipDeferredFact::new(
                                    control,
                                    OwnershipDeferredReason::ResourceLifetime,
                                ),
                                arm,
                            )
                        }),
                    }
                }),
                returned: site.returned,
                early,
                absent_arm: edge.absent_arm,
                root,
                original: edge.retained.origin,
                resource,
                call: edge.transferred.call,
                argument: edge.transferred.argument,
                callee: edge.transferred.declaration,
                preceding,
                ordinary: actual
                    .iter()
                    .map(|fact| fact.into_unit(checker.source_unit))
                    .collect(),
            },
        );
    }

    pub(super) fn into_receipts(
        self,
    ) -> BTreeMap<UnitExpressionId, super::super::super::PreparedPartialResource> {
        self.completed
    }
}
/// A proved inner split after the same lexical root has already been moved.
/// The flat planner may erase this generation at its merge, but it must not
/// authorize the outer join until the backend consumes both exact controls.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct PartialResourceReinitEdge {
    pub(super) control: UnitExpressionId,
    pub(super) replacement_arm: usize,
    pub(super) assignment: UnitExpressionId,
    pub(super) formation: UnitExpressionId,
    pub(super) replacement: OwnedValue,
}

pub(super) fn observe_partial_reinit_edge(
    checker: &Checker<'_>,
    control: UnitExpressionId,
    arms: [StatementId; 2],
    before: &ValueState,
    after: &[ValueState],
    original: &OwnedValue,
) -> Option<PartialResourceReinitEdge> {
    let [then, otherwise] = after else {
        return None;
    };
    let root = original.symbol;
    if !checker.diagnostics.is_empty()
        || checker.constant_control
        || control.source_unit() != checker.source_unit
        || root.source_unit() != checker.source_unit
        || before.position(root).is_some()
        || ![before, then, otherwise].into_iter().all(settled)
    {
        return None;
    }
    let (replacement_arm, replacement) = match (then.position(root), otherwise.position(root)) {
        (Some(index), None) => (0, &then.values[index]),
        (None, Some(index)) => (1, &otherwise.values[index]),
        _ => return None,
    };
    let absent_arm = 1 - replacement_arm;
    let assignment = arm_expression(checker, arms[replacement_arm])?;
    let output = arm_expression(checker, arms[absent_arm])?;
    static_output(checker, output.expression())?;
    let ast = checker.parsed.ast().expressions();
    let assignment_node = ast.get(assignment.expression()).ok()?;
    let Expression::Assignment {
        target,
        operator: crate::parser::AssignmentOperator::Assign,
        value,
        ..
    } = assignment_node.payload()
    else {
        return None;
    };
    let target_id = checker.unit_expression(*target);
    let formation = checker.unit_expression(*value);
    let descriptor = checker.typed.assignment(assignment)?;
    let construction = checker.typed.construction(formation)?;
    let ty = checker.typed.symbol_type(root)?;
    let target_place = checker.place(*target).ok()??;
    if !target_place.is_root()
        || target_place.root() != root
        || !matches!(ast.get(*target).ok()?.payload(), Expression::Name)
        || descriptor.expression() != assignment
        || descriptor.target() != target_id
        || descriptor.value() != formation
        || descriptor.operator() != crate::parser::AssignmentOperator::Assign
        || descriptor.target_type() != ty
        || !descriptor.falls_through()
        || checker.typed.expression_falls_through(formation) != Some(true)
        || construction.expression() != formation
        || construction.result_type() != ty
        || checker.typed.is_resource_type(ty) != Some(true)
        || replacement.owner.is_some()
        || replacement.origin != assignment_node.span()
        || replacement.origin == original.origin
        || replacement.declaration != original.declaration
        || replacement.scope_depth != original.scope_depth
        || after[absent_arm].values != before.values
        || !after[replacement_arm]
            .values
            .iter()
            .filter(|value| value.symbol != root)
            .eq(before.values.iter())
    {
        return None;
    }
    Some(PartialResourceReinitEdge {
        control,
        replacement_arm,
        assignment,
        formation,
        replacement: replacement.clone(),
    })
}
