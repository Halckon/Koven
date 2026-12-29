//! A single immutable preheader owner plus the existing younger-peer callback pair.
//! Both real body exits retain the same old owner, not just the same type.
use super::*;
use crate::{
    ownership_checking::{
        ConstructionDeliveryKind, ConstructionRootKind, UnitConstructionOwnershipPlan,
        mixed_loop_cleanup::MixedLoopOuterPending,
    },
    parser::StringPart,
    type_checking::{
        ExpressionCategory, UnitConstructionTarget, UnitDisplayTarget, UnitInterpolationPart,
    },
};

pub(super) struct Probe {
    birth: ResourceBirth,
    function_body: StatementId,
    entry: OwnedValue,
}

impl Probe {
    pub(super) fn checked(
        checker: &Checker<'_>,
        (caller, statement, guard): (UnitItemId, StatementId, Option<GuardedTransfer>),
        (carrier, formed, resource): (UnitSymbolId, UnitExpressionId, UnitTypeId),
        peer: Option<&PeerBirth>,
        depth: usize,
        state: &ValueState,
    ) -> Option<Self> {
        let [entry] = state.values.as_slice() else {
            return None;
        };
        let peer = peer?;
        if !matches!(guard?.role, TransferExit::Continue | TransferExit::Break)
            || peer.precedes_carrier
            || entry.scope_depth != depth
            || entry.symbol == carrier
            || entry.symbol == peer.root
            || !settled(state)
        {
            return None;
        }
        let ast = checker.parsed.ast();
        let Item::Function {
            form:
                FunctionForm::Explicit {
                    body: FunctionBody::Block(function_body),
                    ..
                },
            extension_receiver: None,
            type_parameters,
            ..
        } = ast.items().get(caller.item()).ok()?.payload()
        else {
            return None;
        };
        if !type_parameters.is_empty() {
            return None;
        }
        let Statement::Block { elements } = ast.statements().get(*function_body).ok()?.payload()
        else {
            return None;
        };
        let index = elements.iter().position(|&s| s == statement)?;
        // This lane has one direct adjacent preheader formation and one direct
        // post-loop read of the same root. No carried mutation or alias.
        let birth = typed_resource_birth(checker, *elements.get(index.checked_sub(1)?)?)?;
        // All three original births have one direct, completed String
        // interpolation argument from the same ordinary Int storage. A
        // construction descriptor alone does not rule out conditional or
        // abrupt descendant evaluation (including propagation).
        let counter = ordinary_interpolated_birth(checker, birth.1)?;
        if ordinary_interpolated_birth(checker, formed) != Some(counter)
            || ordinary_interpolated_birth(checker, peer.formation) != Some(counter)
        {
            return None;
        }
        let [post, tail] = elements.get(index + 1..)? else {
            return None;
        };
        let Statement::Expression { expression } = ast.statements().get(*post).ok()?.payload()
        else {
            return None;
        };
        let Statement::Expression {
            expression: tail_output,
        } = ast.statements().get(*tail).ok()?.payload()
        else {
            return None;
        };
        static_output(checker, *tail_output)?;
        let post_argument =
            outer_observation::checked_post_borrow(checker, entry.symbol, *expression)?;
        let loop_row = ast.statements().get(statement).ok()?;
        let function_row = ast.statements().get(*function_body).ok()?;
        let mut references = checker
            .references_by_span
            .range((birth.3.end(), 0)..=(function_row.span().end(), usize::MAX))
            .filter_map(|(&(start, end), symbol)| {
                (*symbol == entry.symbol && end <= function_row.span().end())
                    .then_some((start, end))
            });
        if references.next() != Some((post_argument.start(), post_argument.end()))
            || references.next().is_some()
            || birth.0 != entry.symbol
            || birth.1 == formed
            || birth.1 == peer.formation
            || birth.2 != resource
            || birth.3 != entry.declaration
            || birth.3 != entry.origin
            || birth.3.source_id() != peer.marker.source_id()
            || birth.3.end() > loop_row.span().start()
            || post_argument.start() < loop_row.span().end()
        {
            return None;
        }
        Some(Self {
            birth,
            function_body: *function_body,
            entry: entry.clone(),
        })
    }

    fn same(&self, actual: &OwnedValue) -> bool {
        retained_callback::same_live_value(actual, &self.entry)
    }

    pub(super) fn callback_values<'a>(
        &self,
        state: &'a ValueState,
        root: UnitSymbolId,
        peer: &PeerBirth,
    ) -> Option<&'a OwnedValue> {
        let [outer, carrier, younger] = state.values.as_slice() else {
            return None;
        };
        (self.same(outer)
            && carrier.symbol == root
            && !peer.precedes_carrier
            && retained_callback::same_live_value(younger, peer.value.as_ref()?))
        .then_some(carrier)
    }

    pub(super) fn matches_unaffected(&self, unaffected: &[OwnedValue], peer: &OwnedValue) -> bool {
        matches!(unaffected, [outer,younger] if self.same(outer) && retained_callback::same_live_value(younger, peer))
    }

    pub(super) fn split_matches(&self, watch: &Watch, states: &[ValueState]) -> bool {
        let Some(edge) = watch.edge.as_ref() else {
            return false;
        };
        let Some(peer) = watch.peer.as_ref().and_then(|peer| peer.value.as_ref()) else {
            return false;
        };
        edge.original_rank == 1
            && edge.absent_arm <= 1
            && self.matches_unaffected(&edge.unaffected, peer)
            && settled(&states[edge.absent_arm])
            && self.matches_unaffected(&states[edge.absent_arm].values, peer)
            && watch
                .callback_values(&states[1 - edge.absent_arm])
                .is_some_and(|root| retained_callback::same_live_value(root, &edge.retained))
    }

    pub(super) fn matches_exit(&self, state: &ValueState) -> bool {
        settled(state) && matches!(state.values.as_slice(),[outer] if self.same(outer))
    }

    // Only the private staged Break owner calls this at the plan's exact
    // ordinary while exit, before and after actual lexical cleanup.
    pub(super) fn matches_header_exit(
        &self,
        depth: usize,
        boundaries: &[usize],
        state: &ValueState,
    ) -> bool {
        self.entry.scope_depth == depth && boundaries.is_empty() && self.matches_exit(state)
    }

    pub(super) fn root(&self) -> UnitSymbolId {
        self.birth.0
    }

    pub(super) fn pending(&self) -> MixedLoopOuterPending {
        let (symbol, formation, resource, marker) = self.birth;
        MixedLoopOuterPending::new(
            symbol,
            formation,
            marker,
            resource,
            UnitStatementId::new(symbol.source_unit(), self.function_body),
            self.entry.scope_depth,
            None,
        )
    }
}

// Exact new lane only. Inspect the fixed source tree of each initializer,
// not the Unit's expression list; other LP births use their old authority.
fn ordinary_interpolated_birth(
    checker: &Checker<'_>,
    formation: UnitExpressionId,
) -> Option<UnitSymbolId> {
    let typed = checker.typed;
    let ast = checker.parsed.ast();
    let Expression::Call {
        callee, arguments, ..
    } = ast
        .expressions()
        .get(formation.expression())
        .ok()?
        .payload()
    else {
        return None;
    };
    let [argument] = arguments.as_slice() else {
        return None;
    };
    let constructor = checker.construction_descriptors.get(&formation)?;
    let [mapped] = constructor.arguments() else {
        return None;
    };
    let UnitConstructionTarget::Nominal(target) = constructor.target() else {
        return None;
    };
    let declaration = checker.names.index().declarations().get(target.index())?;
    let argument_id = checker.unit_expression(argument.value);
    let string = typed.types().builtin(BuiltinType::String)?;
    let int = typed.types().builtin(BuiltinType::Int)?;
    if formation.source_unit() != checker.source_unit
        || declaration.id() != target
        || declaration.source_unit() != checker.source_unit
        || !matches!(
            ast.expressions().get(*callee).ok()?.payload(),
            Expression::Name
        )
        || argument.named_prefix.is_some()
        || argument.mode_marker.is_some()
        || constructor.expression() != formation
        || !constructor.instance().type_arguments().is_empty()
        || mapped.argument() != argument_id
        || mapped.parameter_index() != 0
        || mapped.evaluation_index() != 0
        || mapped.parameter_type() != string
        || mapped.category() != ExpressionCategory::Temporary
        || typed.expression_type(argument_id) != Some(string)
        || typed.expression_falls_through(formation) != Some(true)
        || typed.expression_falls_through(argument_id) != Some(true)
        || !completed_construction(checker, formation).is_some_and(|plan| {
            let [delivery] = plan.deliveries() else {
                return false;
            };
            plan.construction() == formation
                && plan.target() == constructor.target()
                && plan.terminating_operand().is_none()
                && delivery.construction() == formation
                && delivery.argument() == argument_id
                && delivery.parameter_index() == mapped.parameter_index()
                && delivery.parameter_symbol() == mapped.parameter_symbol()
                && delivery.evaluation_index() == mapped.evaluation_index()
                && delivery.kind() == ConstructionDeliveryKind::DeliverTemporary
                && plan.root_obligation().is_some_and(|root| {
                    root.construction() == formation
                        && root.result_type() == constructor.result_type()
                        && root.kind() == ConstructionRootKind::HeapOwner
                })
        })
    {
        return None;
    }
    let Expression::String { parts } = ast.expressions().get(argument.value).ok()?.payload() else {
        return None;
    };
    let mut interpolation = None;
    for part in parts {
        match part {
            StringPart::Text(_) => {}
            StringPart::Interpolation { expression, .. } if interpolation.is_none() => {
                interpolation = Some(*expression)
            }
            _ => return None,
        }
    }
    let operand = checker.unit_expression(interpolation?);
    let mut formats = typed
        .interpolation_plan(argument_id)?
        .iter()
        .filter(|part| !matches!(part, UnitInterpolationPart::Text(_)));
    let &UnitInterpolationPart::Format {
        operand: actual,
        target: UnitDisplayTarget::Builtin(BuiltinType::Int),
    } = formats.next()?
    else {
        return None;
    };
    if actual != operand
        || formats.next().is_some()
        || typed.expression_type(operand) != Some(int)
        || typed.expression_falls_through(operand) != Some(true)
        || !matches!(
            ast.expressions().get(operand.expression()).ok()?.payload(),
            Expression::Name
        )
    {
        return None;
    }
    let place = checker.place(operand.expression()).ok()??;
    let evaluation = checker.interpolation_evaluations.get(&operand)?;
    (place.is_root()
        && typed.symbol_type(place.root()) == Some(int)
        && evaluation.completes()
        && evaluation.requirement().is_none())
    .then_some(place.root())
}

// Constructors take a distinct ownership traversal from ordinary calls.
// The plan tape is finalized before the drop planner. Index only this
// source's newly appended rows, once per checker, leaving all other routes
// untouched. Identical observations are equivalent; any conflicting path
// refuses this site rather than selecting a convenient row.
fn completed_construction<'a>(
    checker: &'a Checker<'_>,
    formation: UnitExpressionId,
) -> Option<&'a UnitConstructionOwnershipPlan> {
    let index = checker.lp_composite_constructions.get_or_init(|| {
        let mut index = std::collections::BTreeMap::<_, Option<usize>>::new();
        for (offset, plan) in checker.construction_plans[checker.source_construction_base..]
            .iter()
            .enumerate()
        {
            let id = plan.construction();
            if id.source_unit() != checker.source_unit {
                continue;
            }
            let ordinal = checker.source_construction_base + offset;
            index
                .entry(id)
                .and_modify(|prior| {
                    if prior.is_some_and(|i| checker.construction_plans[i] != *plan) {
                        *prior = None;
                    }
                })
                .or_insert(Some(ordinal));
        }
        index
    });
    checker.construction_plans.get((*index.get(&formation)?)?)
}
