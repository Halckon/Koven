//! Bounded intake of a refused Unit's actual mixed-loop observation.
//! No syntax-derived ownership facts, Refine selection, or cleanup emission.

use lang_frontend::{
    ast::StatementId,
    name_resolution::{DeclarationId, SymbolKind, UnitSymbolId},
    ownership_checking::{
        MixedLoopCleanupProof, MixedLoopTransfer, UnitDropFact, UnitDropPoint, UnitDropTarget,
    },
    parser::{Expression, FunctionBody, FunctionForm, Item, NameMarker, Statement, VariableKind},
    source::Span,
    type_checking::{
        BuiltinType, ExpressionCategory, ParameterMode, UnitCallTarget, UnitExpressionId,
        UnitFinalTypeReceipt, UnitItemId, UnitStatementId,
    },
};

use super::{LoopResourceInput, ResourceMoveEdge};
use crate::ssa::{
    lowering_support::{LoweringError, LoweringErrorKind, callable_instances::CallableKey, error},
    model::FunctionId,
    refine::{RefineBody, RefineInputs},
};

mod invariant_outer;
mod nested_break;
pub(super) use invariant_outer::{CommonBorrow, InvariantOuter};
pub(super) use nested_break::NestedBreak;

pub(super) struct Retained {
    pub(super) arm: usize,
    pub(super) formation: UnitExpressionId,
    pub(super) origin: Span,
    pub(super) call: Span,
    pub(super) consumer: FunctionId,
    pub(super) thunk: FunctionId,
    pub(super) ordinal: usize,
}

/// Checked inputs for the existing single-carrier Refine path and one explicit
/// physical transfer. Cleanup rows remain in their original planner order.
pub(in crate::ssa) struct MixedLoopInput<'proof> {
    carrier: LoopResourceInput,
    pub(super) retained: Option<Retained>,
    guard: (
        UnitExpressionId,
        UnitExpressionId,
        UnitStatementId,
        UnitExpressionId,
    ),
    transfer: MixedLoopTransfer,
    points: [UnitDropPoint; 2],
    ordinary: [&'proof [UnitDropFact]; 2],
    peers: OrderedPeers,
    pub(super) outers: Vec<InvariantOuter>,
    pub(super) nested_break: Option<NestedBreak>,
}

pub(super) enum OrderedPeers {
    None,
    Single(Box<OrderedPeer>),
    Sandwich(Box<OrderedPeerPair>),
}

pub(super) struct OrderedPeerPair {
    pub(super) younger: OrderedPeer,
    pub(super) older: OrderedPeer,
}

pub(super) struct OrderedPeer {
    pub(super) root: UnitSymbolId,
    pub(super) birth: UnitExpressionId,
    pub(super) marker: Span,
    pub(super) formation_span: Span,
    pub(super) precedes_carrier: bool,
    pub(super) rows: [UnitDropFact; 2],
}

impl<'proof> MixedLoopInput<'proof> {
    pub(in crate::ssa) fn checked(
        input: &RefineInputs<'_>,
        proof: &'proof MixedLoopCleanupProof,
        final_types: &UnitFinalTypeReceipt,
        caller: DeclarationId,
        root: UnitSymbolId,
        jump: UnitExpressionId,
    ) -> Result<Self, LoweringError> {
        Self::for_site(input, proof, final_types, caller, root, jump)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, input.span))
    }

    fn for_site(
        input: &RefineInputs<'_>,
        proof: &'proof MixedLoopCleanupProof,
        final_types: &UnitFinalTypeReceipt,
        caller: DeclarationId,
        root: UnitSymbolId,
        jump: UnitExpressionId,
    ) -> Option<Self> {
        let source = input.source_unit;
        let item = input.function_item?;
        let caller_site = UnitItemId::new(source, item);
        let plan = proof.for_site_with_invariant_outer(
            input.typed,
            final_types,
            caller_site,
            root,
            jump,
        )?;
        let (statement, condition, body) = plan.loop_scope;
        let (control, retained_arm) = plan.split;
        let (symbol, formed, original, resource) = plan.generation;
        let (move_call, argument, declaration) = plan.move_call;
        let (guard, guard_condition, arm, transfer) = plan.guard;
        if input.receiver.is_some()
            || input.loop_resource.is_some()
            || !input.substitutions.is_empty()
            || input.static_self.is_some()
            || symbol != root
            || root.source_unit() != source
            || plan.caller != caller_site
            || transfer != jump
            || [statement, body, arm]
                .into_iter()
                .any(|id| id.source_unit() != source)
            || [
                condition,
                control,
                formed,
                move_call,
                argument,
                guard,
                guard_condition,
                transfer,
            ]
            .into_iter()
            .any(|id| id.source_unit() != source)
            || plan.points
                != [
                    UnitDropPoint::AfterStatement(body),
                    UnitDropPoint::ControlTransfer(transfer),
                ]
            || control == guard
        {
            return None;
        }

        let ast = input.parsed.ast();
        let callable = ast.items().get(item).ok()?;
        let Item::Function {
            name: NameMarker::Present(function_name),
            form:
                FunctionForm::Explicit {
                    body: FunctionBody::Block(function_body),
                    ..
                },
            ..
        } = callable.payload()
        else {
            return None;
        };
        let declaration_row = input
            .names
            .names()
            .index()
            .declarations()
            .get(caller.index())?;
        if declaration_row.id() != caller
            || declaration_row.source_unit() != source
            || declaration_row.kind() != SymbolKind::Function
            || declaration_row.name_span() != *function_name
        {
            return None;
        }
        let scoped_source = input
            .names
            .names()
            .index()
            .source_units()
            .get(source.index())?;
        if !matches!(&input.body, RefineBody::Block(block) if block == function_body)
            || scoped_source.source_id() != input.parsed.source_id()
        {
            return None;
        }

        let function_span = callable.span();
        let statement_row = ast.statements().get(statement.statement()).ok()?;
        let Statement::While {
            condition: actual_condition,
            body: actual_body,
            ..
        } = statement_row.payload()
        else {
            return None;
        };
        let body_row = ast.statements().get(body.statement()).ok()?;
        let span = |id: UnitExpressionId| Some(ast.expressions().get(id.expression()).ok()?.span());
        if *actual_condition != condition.expression()
            || *actual_body != body.statement()
            || !contains(function_span, statement_row.span())
            || !contains(statement_row.span(), body_row.span())
            || !contains(body_row.span(), original)
            || ![
                control,
                formed,
                move_call,
                argument,
                guard,
                guard_condition,
                transfer,
            ]
            .into_iter()
            .all(|id| span(id).is_some_and(|child| contains(body_row.span(), child)))
        {
            return None;
        }

        let guard_row = ast.expressions().get(guard.expression()).ok()?;
        let Expression::If {
            condition: actual_guard_condition,
            then_branch,
            else_branch: None,
            ..
        } = guard_row.payload()
        else {
            return None;
        };
        let arm_row = ast.statements().get(arm.statement()).ok()?;
        let actual_transfer = ast.expressions().get(transfer.expression()).ok()?;
        let boolean = input.typed.types().builtin(BuiltinType::Boolean)?;
        let unit = input.typed.types().builtin(BuiltinType::Unit)?;
        if *actual_guard_condition != guard_condition.expression()
            || *then_branch != arm.statement()
            || !contains(guard_row.span(), arm_row.span())
            || !contains(arm_row.span(), actual_transfer.span())
            || input.typed.expression_type(guard_condition) != Some(boolean)
            || input.typed.expression_falls_through(transfer) != Some(false)
            || !matches!(
                (plan.transfer, actual_transfer.payload()),
                (MixedLoopTransfer::Continue, Expression::Continue { .. })
                    | (MixedLoopTransfer::Break, Expression::Break { .. })
                    | (
                        MixedLoopTransfer::Return,
                        Expression::Return { value: None, .. }
                    )
            )
            || (plan.transfer == MixedLoopTransfer::Return && input.return_type != unit)
        {
            return None;
        }

        let split_row = ast.expressions().get(control.expression()).ok()?;
        let Expression::If {
            then_branch,
            else_branch: Some(else_branch),
            ..
        } = split_row.payload()
        else {
            return None;
        };
        let arms = [*then_branch, *else_branch];
        let absent_arm = match retained_arm {
            0 => 1,
            1 => 0,
            _ => return None,
        };
        let moved_arm = ast.statements().get(arms[absent_arm]).ok()?.span();
        let retained = ast.statements().get(arms[retained_arm]).ok()?.span();
        let call_row = ast.expressions().get(move_call.expression()).ok()?;
        let Expression::Call { arguments, .. } = call_row.payload() else {
            return None;
        };
        let [actual_argument] = arguments.as_slice() else {
            return None;
        };
        let descriptor = input.typed.call(move_call)?;
        let [mapping] = descriptor.arguments() else {
            return None;
        };
        let operand = span(argument)?;
        if !contains(moved_arm, call_row.span())
            || contains(retained, call_row.span())
            || actual_argument.value != argument.expression()
            || input.references.get(&(operand.start(), operand.end())) != Some(&root)
            || input.typed.symbol_type(root) != Some(resource)
            || input.typed.expression_type(formed) != Some(resource)
            || descriptor.expression() != move_call
            || descriptor.target() != UnitCallTarget::Declaration(declaration)
            || descriptor.receiver().is_some()
            || descriptor.return_type() != unit
            || mapping.parameter_index() != 0
            || mapping.argument_index() != 0
            || mapping.mode() != ParameterMode::Value
            || mapping.category() != ExpressionCategory::Place
            || mapping.parameter_type() != resource
            || mapping.crosses_thread()
        {
            return None;
        }

        let token = input.source_plan.checked_registered_direct_source(
            caller,
            input.source_token,
            move_call,
            declaration,
        )?;
        let callee = *input.function_ids.get(input.source_plan.source(token)?)?;

        let retained = if let Some(callback) = &plan.retained_callback {
            let call = span(callback.call)?;
            let origin = span(callback.formation)?;
            let token = input.source_plan.checked_registered_direct_source(
                caller,
                input.source_token,
                callback.call,
                callback.consumer,
            )?;
            let consumer = *input.function_ids.get(input.source_plan.source(token)?)?;
            let callable_key = input
                .source_plan
                .borrowed_argument(input.source_token, callback.formation)?;
            let callable = input.callables.get(&callback.formation)?;
            let [capture] = callable.captures.as_slice() else {
                return None;
            };
            if callback.root != root
                || callback.birth != formed
                || callback.call.source_unit() != source
                || callback.formation.source_unit() != source
                || !contains(retained, call)
                || !contains(call, origin)
                || (plan.transfer != MixedLoopTransfer::Continue
                    && !plan.has_invariant_peer_compound()
                    && (plan.same_round_peers().is_none()
                        || plan.ordered_peer.is_some()
                        || !plan.invariant_outers().is_empty()))
                || input.source_plan.callable(callable_key)
                    != Some(&CallableKey::Lambda {
                        owner: input.source_token,
                        expression: callback.formation,
                    })
                || input
                    .source_plan
                    .runtime_callback(input.source_token, callback.call)
                    .is_some()
                || capture.symbol != root
                || capture.captured_view.is_some()
                || capture.borrow_kind != Some(lang_frontend::ownership_checking::LoanKind::Shared)
                || callback.environment_drop.target()
                    != UnitDropTarget::Temporary(callback.formation)
                || callback.environment_drop.value_origin() != origin
            {
                return None;
            }
            let mut rows = input
                .owned
                .drops()
                .iter()
                .enumerate()
                .filter(|(_, fact)| fact.point() == UnitDropPoint::CallReturn(callback.call));
            let (ordinal, fact) = rows.next()?;
            if fact != &callback.environment_drop || rows.next().is_some() {
                return None;
            }
            Some(Retained {
                arm: retained_arm,
                formation: callback.formation,
                origin,
                call,
                consumer,
                thunk: callable.thunk,
                ordinal,
            })
        } else {
            None
        };
        let ordinary = plan.actions.each_ref().map(Vec::as_slice);
        for (point, actions) in plan.points.into_iter().zip(ordinary) {
            for action in actions {
                let valid_target = match action.target() {
                    UnitDropTarget::Named(other) => other != root && other.source_unit() == source,
                    UnitDropTarget::Temporary(expr) => {
                        expr.source_unit() == source
                            && span(expr).is_some_and(|at| contains(function_span, at))
                    }
                    _ => false,
                };
                if action.point() != point
                    || !contains(function_span, action.value_origin())
                    || !valid_target
                {
                    return None;
                }
            }
        }

        let peers = match (plan.ordered_peer, plan.same_round_peers()) {
            (None, None) => OrderedPeers::None,
            (Some(_), Some(_)) => return None,
            (single, sandwich) => {
                let Statement::Block { elements } = body_row.payload() else {
                    return None;
                };
                let names = input
                    .names
                    .names()
                    .source_units()
                    .iter()
                    .find(|row| row.source_unit() == source)?;
                let declared = |statement: StatementId, root: UnitSymbolId| {
                    let Statement::LocalVariable { declaration } =
                        ast.statements().get(statement).ok()?.payload()
                    else {
                        return None;
                    };
                    let Item::Variable {
                        kind: VariableKind::Val,
                        name: NameMarker::Present(marker),
                        initializer,
                        ..
                    } = ast.items().get(*declaration).ok()?.payload()
                    else {
                        return None;
                    };
                    let symbol = names.resolution().symbols().get(root.symbol().index())?;
                    if root.source_unit() != source
                        || symbol.id() != root.symbol()
                        || symbol.span() != *marker
                        || symbol.kind() != SymbolKind::Variable
                        || symbol.is_synthetic()
                    {
                        return None;
                    }
                    Some((*marker, UnitExpressionId::new(source, *initializer)))
                };
                if retained.is_none()
                    || (plan.transfer != MixedLoopTransfer::Continue
                        && sandwich.is_none()
                        && !plan.has_invariant_peer_compound())
                {
                    return None;
                }
                if let Some(peers) = sandwich {
                    let [first, middle, third, ..] = elements.as_slice() else {
                        return None;
                    };
                    let [older, younger] = peers.births();
                    let (carrier_marker, carrier_birth) = declared(*middle, root)?;
                    let make_peer = |statement,
                                     symbol,
                                     formation,
                                     declaration,
                                     rows: [UnitDropFact; 2],
                                     precedes_carrier| {
                        let (marker, birth) = declared(statement, symbol)?;
                        if symbol == root
                            || birth == formed
                            || birth != formation
                            || marker != declaration
                            || input.typed.symbol_type(symbol) != Some(resource)
                            || input.typed.expression_type(birth) != Some(resource)
                            || !rows.iter().zip(plan.points).all(|(row, point)| {
                                row.point() == point
                                    && row.target() == UnitDropTarget::Named(symbol)
                                    && row.value_origin() == marker
                            })
                        {
                            return None;
                        }
                        Some(OrderedPeer {
                            root: symbol,
                            birth,
                            marker,
                            formation_span: span(birth)?,
                            precedes_carrier,
                            rows,
                        })
                    };
                    let [natural, continued] = [peers.natural_drops(), peers.explicit_drops()];
                    if plan.retained_callback.as_ref()?.frame != peers.frame()
                        || ordinary != [natural.as_slice(), continued.as_slice()]
                        || carrier_marker != original
                        || carrier_birth != formed
                    {
                        return None;
                    }
                    let older = make_peer(
                        *first,
                        older.symbol(),
                        older.formation(),
                        older.declaration(),
                        [natural[1], continued[1]],
                        true,
                    )?;
                    let younger = make_peer(
                        *third,
                        younger.symbol(),
                        younger.formation(),
                        younger.declaration(),
                        [natural[0], continued[0]],
                        false,
                    )?;
                    if older.root == younger.root
                        || older.birth == younger.birth
                        || ![
                            older.marker,
                            older.formation_span,
                            younger.marker,
                            younger.formation_span,
                        ]
                        .into_iter()
                        .all(|span| contains(body_row.span(), span))
                        || !(older.marker.start() < original.start()
                            && original.start() < younger.marker.start())
                    {
                        return None;
                    }
                    OrderedPeers::Sandwich(Box::new(OrderedPeerPair { younger, older }))
                } else {
                    let (peer, birth, rows) = single?;
                    let [first, second, ..] = elements.as_slice() else {
                        return None;
                    };
                    let precedes_carrier = declared(*first, peer).is_some();
                    let (peer_statement, carrier_statement) = if precedes_carrier {
                        (*first, *second)
                    } else {
                        (*second, *first)
                    };
                    let (peer_marker, peer_birth) = declared(peer_statement, peer)?;
                    let (carrier_marker, carrier_birth) = declared(carrier_statement, root)?;
                    if peer == root
                        || birth.source_unit() != source
                        || peer_birth != birth
                        || input.typed.symbol_type(peer) != Some(resource)
                        || input.typed.expression_type(birth) != Some(resource)
                        || carrier_birth != formed
                        || carrier_marker != original
                        || peer_marker.source_id() != carrier_marker.source_id()
                        || peer_marker.start() == carrier_marker.start()
                        || (peer_marker.start() < carrier_marker.start()) != precedes_carrier
                        || !rows.iter().zip(plan.points).zip(ordinary).all(
                            |((row, point), actions)| {
                                row.point() == point
                                    && row.target() == UnitDropTarget::Named(peer)
                                    && row.value_origin() == peer_marker
                                    && actions == [*row]
                            },
                        )
                    {
                        return None;
                    }
                    OrderedPeers::Single(Box::new(OrderedPeer {
                        root: peer,
                        birth,
                        marker: peer_marker,
                        formation_span: span(birth)?,
                        precedes_carrier,
                        rows,
                    }))
                }
            }
        };

        let check_outer =
            |outer| InvariantOuter::checked(input, plan, outer, *function_body, caller);
        let outers = match plan.invariant_outers() {
            [] => Vec::new(),
            [outer]
                if plan.transfer != MixedLoopTransfer::Return
                    && (outer.common_borrow().is_none()
                        || plan.transfer == MixedLoopTransfer::Continue) =>
            {
                vec![check_outer(outer)?]
            }
            [older, younger] => {
                let older = check_outer(older)?;
                let younger = check_outer(younger)?;
                if !matches!(
                    plan.transfer,
                    MixedLoopTransfer::Continue
                        | MixedLoopTransfer::Break
                        | MixedLoopTransfer::Return
                ) || older.root == younger.root
                    || older.formation == younger.formation
                    || older.formation_span.end() > younger.marker.start()
                    || older.marker.start() >= younger.marker.start()
                    || older.post.point() != younger.post.point()
                    || younger.ordinal >= older.ordinal
                    || !matches!(
                        (
                            older.common_borrow.is_some(),
                            younger.common_borrow.is_some(),
                            plan.transfer
                        ),
                        (false, false, _)
                            | (
                                true,
                                false,
                                MixedLoopTransfer::Continue | MixedLoopTransfer::Break
                            )
                            | (false, true, MixedLoopTransfer::Continue)
                    )
                {
                    return None;
                }
                if plan.transfer == MixedLoopTransfer::Return {
                    let (older_row, older_ordinal) = older.returned?;
                    let (younger_row, younger_ordinal) = younger.returned?;
                    if ordinary[1] != [younger_row, older_row]
                        || younger_ordinal >= older_ordinal
                        || older_ordinal >= younger.ordinal
                    {
                        return None;
                    }
                }
                vec![older, younger]
            }
            _ => return None,
        };
        let nested_break = match plan.nested_break() {
            Some(site) => Some(NestedBreak::checked(input, plan, site)?),
            None => None,
        };
        Some(Self {
            outers,
            nested_break,
            carrier: LoopResourceInput {
                statement,
                body,
                cleanup: plan.points[0],
                condition,
                control,
                formed,
                original,
                formation_span: span(formed)?,
                resource,
                edge: ResourceMoveEdge {
                    root,
                    absent_arm,
                    callee,
                    consumes_receiver: false,
                    propagation: None,
                    call_span: call_row.span(),
                },
            },
            retained,
            guard: plan.guard,
            transfer: plan.transfer,
            points: plan.points,
            ordinary,
            peers,
        })
    }

    pub(in crate::ssa) fn carrier(&self) -> LoopResourceInput {
        self.carrier
    }

    pub(in crate::ssa) fn transfer(
        &self,
    ) -> (
        (
            UnitExpressionId,
            UnitExpressionId,
            UnitStatementId,
            UnitExpressionId,
        ),
        MixedLoopTransfer,
    ) {
        (self.guard, self.transfer)
    }

    pub(super) fn peers(&self) -> &OrderedPeers {
        &self.peers
    }

    /// Return the planner's ordered actions only at the authenticated point.
    pub(in crate::ssa) fn ordinary_at(
        &self,
        point: UnitDropPoint,
    ) -> Option<&'proof [UnitDropFact]> {
        self.points
            .into_iter()
            .zip(self.ordinary)
            .find_map(|(actual, actions)| (actual == point).then_some(actions))
    }

    /// Compare actual Refine cleanup rows in the emitted order.
    pub(in crate::ssa) fn matches_ordinary(
        &self,
        point: UnitDropPoint,
        emitted: &[UnitDropFact],
    ) -> bool {
        self.ordinary_at(point) == Some(emitted)
    }
}

fn contains(parent: Span, child: Span) -> bool {
    parent.source_id() == child.source_id()
        && parent.start() <= child.start()
        && child.end() <= parent.end()
}
