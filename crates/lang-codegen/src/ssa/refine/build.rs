//! AST + typed + ownership facts → slot CFG. Ownership decisions come only from facts:
//! drops at their published points, loans per Borrow argument, moves per Value delivery.
mod aggregate_value;
mod alternative_owned_caller;
mod binding_consumer;
mod borrow_binding;
mod borrow_cursor;
mod box_value;
mod builder_input;
mod callable;
mod callback_prefix;
mod capture_slot;
mod checked_edge_receipt;
mod child_receipt;
mod comma_when;
mod computed_callee;
pub(in crate::ssa::refine) mod condition;
mod conditional_alias;
mod conditional_owner;
mod container;
mod container_for;
use builder_input::build_inner;
mod direct_capture_worker;
mod entry_scalar_argument;
mod mixed_owned_wrapper;
mod pending_owned_prefix;
pub(super) use container_for::first_borrowed_rebind;
mod control_bridge;
mod copyable_narrowing;
mod counter_tail_receipt;
mod drop_check;
mod drop_emission;
mod element_field;
mod element_swap;
mod expression;
mod field_assignment;
mod guarded_capture;
mod indexed_copy_field;
mod inline_place;
mod interpolation;
mod named_callable;
pub(super) mod named_rotation;
pub(in crate::ssa) use named_rotation::direct_shared::emit_direct_shared;
pub(in crate::ssa) use named_rotation::nested_scope;
pub(in crate::ssa) use named_rotation::nullable_recurrence;
mod lexical_borrows;
mod placed_primitive;
mod previous_pick;
mod receiver_field_replace;
mod receiver_join;
mod result_propagation;
mod safe_call;
mod safe_member;
#[cfg(test)]
pub(in crate::ssa) mod v1_1501_observation;

// Main's newer receipt protocols still import the pre-fold paths; the folded
// modules stay reachable under their historical names.
pub(in crate::ssa::refine::build) use tagged::inout;
pub(in crate::ssa::refine::build) use value::field;
mod frames;
pub(super) use frames::Lowered;
use frames::{LoopFrame, MapForFrame, SeqForFrame, View};
mod arm_break;
mod branch_no_carry;
mod invariant_while;
mod map;
mod map_choice;
mod multi_root_receipt;
mod no_carry;
#[deny(dead_code)]
mod normal_header_return;
mod open_loop_return;
mod owner_consumer;
pub(in crate::ssa) mod partial_resource;
mod retained_map_choice;
#[cfg(test)]
pub(crate) use crate::ssa::lower_frontend_tests::boxed_signature_storage_tests::owner_consumer_test_support;
mod range_borrow;
mod short_range_index;
use short_range_index::ShortRanges;
pub(in crate::ssa) mod rc;
mod while_loop;
use rc::receiver;
mod case_payload_take;
mod channel;
mod scalar_text;
mod statements;
mod tagged;
mod temporary_delivery;
mod tested_field;
mod thread;
mod value;
#[cfg(test)]
pub(super) mod vpl01;
mod when;

use std::collections::{BTreeMap, BTreeSet};

use lang_frontend::{
    ast::{ExpressionId, StatementId},
    name_resolution::UnitSymbolId,
    ownership_checking::{UnitDropPoint, UnitDropTarget},
    parser::{Expression, Statement},
    source::Span,
    type_checking::{
        Copyability, ParameterMode, UnitElementPlaceDescriptor, UnitExpressionId, UnitItemId,
        UnitStatementId, UnitTypeId, UnitTypeKind,
    },
};

use super::{
    RefineBody, RefineInputs, RefineTypes,
    body::{BlockRef, ROp, RTerm, RefinedBody, Slot},
};
use crate::ssa::{
    lowering_support::{LoweringError, LoweringErrorKind, error},
    model::{EntityType, SsaTypeId},
};

enum IndexReceiver {
    Other,
    ElementRead { first_loan: usize },
    GetOrNull { temporary: Option<Slot> },
}

mod scoped_snapshot_origin;

pub(super) struct Builder<'i, 'a> {
    inputs: &'i RefineInputs<'a>,
    owner_plan: Option<owner_consumer::OwnerPlan<'a>>,
    open_return_plan: Option<open_loop_return::Plan<'a>>,
    header_return_plan: Option<normal_header_return::Plan<'a>>,
    control_bridge_plan: Option<control_bridge::Plan<'a>>,
    control_chain_bodies: Option<control_bridge::BodyGroup<'a>>,
    nested_owner_body: Option<control_bridge::NestedBody<'a>>,
    counter_tail_plan: counter_tail_receipt::Plans<'a>,
    multi_root_plan: Option<multi_root_receipt::Plan<'a>>,
    checked_expression_edges: usize,
    checked_edge_receipts: Vec<checked_edge_receipt::Receipt>,
    types: &'i RefineTypes<'i>,
    body: RefinedBody,
    nullable_lexical_phase: partial_resource::nullable_lexical::Phase,
    guarded_partial_phase: partial_resource::guarded_complementary::Phase,
    partial_resource_carrier: Option<partial_resource::PartialResourceCarrier>,
    partial_resource_reinit: Option<partial_resource::PartialReinitCarrier>,
    partial_resource_consumed: bool,
    partial_resource_early: Option<partial_resource::PartialResourceEarlyFlow>,
    loop_resource: partial_resource::LoopResourcePhase,
    mixed_loop_cleanup: Option<partial_resource::mixed_loop_emission::State<'a>>,
    /// `None` after a terminator: the rest of the sequence is unreachable.
    block: Option<BlockRef>,
    bindings: BTreeMap<UnitSymbolId, Slot>,
    /// 条件拥有的绑定所用的隐藏 `T?` 槽（ADR-0053）。
    conditional_owners: BTreeMap<UnitSymbolId, Slot>,
    /// Immutable nullable integer declarations; `bindings` determines active slots.
    initialized_int_vals: BTreeSet<UnitSymbolId>,
    scoped_snapshots: scoped_snapshot_origin::Plans,
    storage_free_nulls: BTreeSet<UnitSymbolId>,
    /// Borrow and Inout parameters: the shared or exclusive loan the caller passed.
    borrowed: BTreeMap<UnitSymbolId, Slot>,
    /// `borrow var` 游标及其别名所属的根 loan。
    cursors: borrow_cursor::CursorRoots,
    borrowed_if_guards: BTreeMap<UnitExpressionId, super::borrowed_box::Case>,
    borrowed_cases: Vec<(super::borrowed_box::Case, Slot)>,
    /// Thunk-entry capture loans (parent field loans and shared reference follow loans).
    capture_loans: Vec<Slot>,
    direct_capture_worker: Option<direct_capture_worker::Worker>,
    /// 共享捕获另一个闭包的闭包，及其视图所依赖的上级借用：该闭包析构后随即归还。
    view_parents: BTreeMap<Slot, Vec<Slot>>,
    /// The current receiver's value, or the shared loan of a Borrow receiver.
    receiver: Option<Slot>,
    /// Copyable inner values available in each block while constructing the CFG.
    narrowed: BTreeMap<BlockRef, BTreeSet<UnitSymbolId>>,
    narrow_slots: BTreeMap<UnitSymbolId, Slot>,
    temporaries: BTreeMap<UnitExpressionId, Slot>,
    // Extracted payload arguments already moved the source at evaluation time.
    taken_arguments: BTreeSet<UnitExpressionId>,
    conditional_temporary_ids: BTreeSet<UnitExpressionId>,
    consumed_drops: BTreeSet<usize>,
    consumed_finite_provider: Option<UnitStatementId>,
    if_entry_drops: BTreeMap<(UnitExpressionId, usize), Vec<usize>>,
    /// Source scopes and exact edge points proven unreachable by the constructed CFG.
    unreachable_drop_scopes: Vec<Span>,
    unreachable_drop_points: Vec<UnitDropPoint>,
    /// MoveOnly non-null views created by a condition, keyed by the branch they enter.
    pending_views: Vec<View>,
    /// Views live on the current path, innermost last.
    active_views: Vec<View>,
    /// Enclosing loops, innermost last.
    loops: Vec<LoopFrame>,
    /// Named owners already dropped on the current path, and on entry to each block.
    /// A binding can die inside a loop on one path and at its `LoopExit` on another.
    dead: BTreeSet<UnitSymbolId>,
    this_dead: bool,
    dead_block: Option<BlockRef>,
    entry_dead: BTreeMap<BlockRef, BTreeSet<UnitSymbolId>>,
    /// 每个循环出口上，`break` 边留下的外层视图。
    break_views: BTreeMap<BlockRef, Vec<View>>,
    /// 字段或元素来源的父借用，按建立次序排列，与该循环的来源借用一同归还。
    iteration_parents: BTreeMap<UnitStatementId, Vec<Slot>>,
    /// 外围循环独占的字段容器，循环体从同一借用访问其他元素。
    held_containers: Vec<container_for::HeldContainer>,
    /// 为改写字段而拆开的值类，见 `inline_place`。
    opened_values: Vec<inline_place::OpenedValue>,
    /// 外围循环从 `inout` 形参取出、尚未放回的载荷。
    opened_lent: Vec<container::narrowed_owner::MutationOwner>,
    /// 本函数曾把 `inout` 借用再借给闭包；此后标量字段经只读重借读取，两份共享借用可以并存。
    lends_exclusive: bool,
    entry_this_dead: BTreeSet<BlockRef>,
    /// Blocks that hand control on after the receiver has been consumed or dropped.
    exit_this_dead: BTreeSet<BlockRef>,
    /// Loans created for call arguments/receiver that are currently active in the AST evaluation stack.
    pending_call_loans: Vec<Slot>,
    /// Owned interpolation prefixes paired with the loop depth where evaluation began.
    interpolation_owners: Vec<(Slot, usize)>,
    /// Receiver loans for the indices enclosing the AST expression being lowered.
    index_receiver_loans: Vec<Slot>,
    /// 上述借用中字段接收者所在的字段链（从根开始）；只有仍被持有的借用有效。
    index_receiver_paths: BTreeMap<Slot, container_for::IndexReceiverPath>,
    // Ordinary subscripts can also enclose an index without creating a new loan.
    index_receivers: Vec<IndexReceiver>,
    /// Borrowed result/range source loans kept alive until a local `borrow val` binding ends.
    result_source_loans: BTreeMap<UnitSymbolId, Vec<Slot>>,
    /// Value slots of local `borrow val` `RangeView` descriptors (`NewRangeDescriptor`).
    range_views: BTreeMap<UnitSymbolId, Slot>,
    /// Short-lived `RangeView` temporaries created for call arguments or `for` iteration:
    /// `(view_slot, protecting_loan, continued_loans)`.
    short_ranges: ShortRanges,
    expected_nullable: Option<SsaTypeId>,
    nested_borrowed_rebind: first_borrowed_rebind::State,
    selected_list: Option<super::OwnedNestedSite>,
    scoped_rhs: Option<(UnitSymbolId, crate::ssa::unit_plan::scoped_owned::Rhs)>,
    #[cfg(test)]
    test_vpl_call: Option<UnitExpressionId>,
}

pub(super) fn build(
    inputs: &RefineInputs<'_>,
    entities: &[crate::ssa::model::EntityId],
    types: &RefineTypes<'_>,
    selected_list: Option<super::OwnedNestedSite>,
    pending_owned_formals: &[(UnitSymbolId, SsaTypeId)],
    scoped_rhs: Option<(UnitSymbolId, crate::ssa::unit_plan::scoped_owned::Rhs)>,
) -> Result<RefinedBody, LoweringError> {
    build_inner(
        inputs,
        entities,
        types,
        selected_list,
        pending_owned_formals,
        scoped_rhs,
        None,
        #[cfg(test)]
        None,
    )
}

/// Scoped lowering test entry. The carrier is installed only after checking
/// the proof against the exact inputs that are about to be lowered.
pub(super) fn build_with_mixed_loop_cleanup<'a>(
    inputs: &mut RefineInputs<'a>,
    entities: &[crate::ssa::model::EntityId],
    types: &RefineTypes<'a>,
    proof: &'a lang_frontend::ownership_checking::MixedLoopCleanupProof,
    final_types: &lang_frontend::type_checking::UnitFinalTypeReceipt,
    site: (
        lang_frontend::name_resolution::DeclarationId,
        UnitSymbolId,
        UnitExpressionId,
    ),
) -> Result<RefinedBody, LoweringError> {
    if inputs.partial_resource.is_some() {
        return Err(error(LoweringErrorKind::InvalidModel, inputs.span));
    }
    let (caller, root, jump) = site;
    let plan = partial_resource::mixed_loop_input::MixedLoopInput::checked(
        inputs,
        proof,
        final_types,
        caller,
        root,
        jump,
    )?;
    inputs.loop_resource = Some(plan.carrier());
    let built = build_inner(
        inputs,
        entities,
        types,
        None,
        &[],
        None,
        Some(plan),
        #[cfg(test)]
        None,
    );
    inputs.loop_resource = None;
    built
}

/// The loan a parameter of `mode` arrives as; `None` for a Value parameter.
const fn loan_kind(mode: ParameterMode) -> Option<crate::ssa::model::LoanKind> {
    match mode {
        ParameterMode::Value => None,
        ParameterMode::Borrow => Some(crate::ssa::model::LoanKind::Shared),
        ParameterMode::Inout => Some(crate::ssa::model::LoanKind::Exclusive),
    }
}

impl Builder<'_, '_> {
    // ---- facts and types ----

    fn unit(&self, expression: ExpressionId) -> UnitExpressionId {
        UnitExpressionId::new(self.inputs.source_unit, expression)
    }

    fn expression_type(&self, expression: ExpressionId) -> Result<UnitTypeId, LoweringError> {
        self.expression_type_of(self.unit(expression))
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, self.span(expression)))
    }

    /// Typed facts carry template types; a generic instance reads them concretely.
    pub(super) fn expression_type_of(&self, id: UnitExpressionId) -> Option<UnitTypeId> {
        self.inputs.concrete_expression_type(id)
    }

    pub(super) fn symbol_type(&self, symbol: UnitSymbolId) -> Option<UnitTypeId> {
        self.inputs
            .typed
            .symbol_type(symbol)
            .and_then(|ty| self.inputs.concrete(ty))
    }

    /// The concrete identity of a type carried by a typed descriptor; an unresolvable type
    /// stays as it is and has no SSA identity, so its use fails loudly.
    pub(super) fn c(&self, ty: UnitTypeId) -> UnitTypeId {
        self.inputs.concrete(ty).unwrap_or(ty)
    }

    pub(super) fn copyability_of(&self, ty: UnitTypeId) -> Copyability {
        self.inputs.typed.copyability(self.c(ty))
    }

    /// The SSA type of a storage type; a Borrow function type is its callable view target.
    fn ssa_type(&self, ty: UnitTypeId, span: Span) -> Result<SsaTypeId, LoweringError> {
        self.types
            .type_ids
            .get(&ty)
            .or_else(|| self.inputs.views.get(&ty))
            .copied()
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))
    }

    fn symbol_ssa_type(
        &self,
        symbol: UnitSymbolId,
        span: Span,
    ) -> Result<SsaTypeId, LoweringError> {
        let ty = self
            .symbol_type(symbol)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        self.ssa_type(ty, span)
    }

    fn is_unit(&self, ty: UnitTypeId) -> bool {
        matches!(
            self.inputs.typed.types().get(ty),
            Some(UnitTypeKind::Builtin(
                lang_frontend::type_checking::BuiltinType::Unit
            ))
        )
    }

    fn is_nothing(&self, ty: UnitTypeId) -> bool {
        matches!(
            self.inputs.typed.types().get(ty),
            Some(UnitTypeKind::Builtin(
                lang_frontend::type_checking::BuiltinType::Nothing
            ))
        )
    }

    fn move_only(&self, ty: UnitTypeId) -> bool {
        self.copyability_of(ty) == Copyability::MoveOnly
    }

    fn span(&self, expression: ExpressionId) -> Span {
        self.inputs
            .parsed
            .ast()
            .expressions()
            .get(expression)
            .map_or(self.inputs.span, |node| node.span())
    }

    fn node(&self, expression: ExpressionId) -> Result<(Expression, Span), LoweringError> {
        let node = self
            .inputs
            .parsed
            .ast()
            .expressions()
            .get(expression)
            .map_err(|_| error(LoweringErrorKind::MissingFact, self.inputs.span))?;
        Ok((node.payload().clone(), node.span()))
    }

    fn reference(&self, span: Span) -> Result<UnitSymbolId, LoweringError> {
        self.inputs
            .references
            .get(&(span.start(), span.end()))
            .copied()
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))
    }

    // ---- CFG construction ----

    fn current(&self, span: Span) -> Result<BlockRef, LoweringError> {
        self.block
            .ok_or_else(|| error(LoweringErrorKind::InvalidModel, span))
    }

    /// Loads the dead set of the block now being filled.
    fn sync_dead(&mut self) {
        if self.dead_block != self.block {
            self.dead = self
                .block
                .and_then(|block| self.entry_dead.get(&block).cloned())
                .unwrap_or_default();
            self.this_dead = self
                .block
                .is_some_and(|block| self.entry_this_dead.contains(&block));
            self.dead_block = self.block;
        }
    }

    fn terminate(&mut self, terminator: RTerm, span: Span) -> Result<(), LoweringError> {
        if matches!(
            terminator,
            RTerm::Return(_) | RTerm::BorrowReturn { .. } | RTerm::RangeReturn { .. }
        ) {
            self.drop_interpolation_prefixes(0, span)?;
        }
        self.sync_dead();
        let block = self.current(span)?;
        self.emit_mixed_loop_transfer(&terminator, block, span)?;
        self.body.loop_plans.terminate(&terminator, block, span)?;
        self.body
            .fresh_loop_plans
            .terminate(&terminator, block, span)?;
        self.body.branch_plans.terminate(&terminator, block, span)?;
        self.body.nested_plans.terminate(&terminator, block, span)?;
        self.body
            .bounded_plans
            .terminate(&terminator, block, span)?;
        self.body.single_plans.terminate(&terminator, block, span)?;
        self.body.multi_plans.terminate(&terminator, block, span)?;
        self.body
            .forward_plans
            .terminate(&terminator, block, span)?;
        if self.this_dead {
            self.exit_this_dead.insert(block);
        }
        self.propagate_narrowing(block, &terminator);
        for successor in terminator.successors() {
            self.body.blocks[successor.0].has_predecessor = true;
            self.entry_dead
                .entry(successor)
                .or_default()
                .extend(self.dead.iter().copied());
            if self.this_dead {
                self.entry_this_dead.insert(successor);
            }
        }
        self.body.blocks[block.0].terminator = Some((terminator, span));
        self.block = None;
        Ok(())
    }

    fn goto(&mut self, target: BlockRef, span: Span) -> Result<(), LoweringError> {
        if self.block.is_some() {
            self.terminate(RTerm::Goto(target), span)?;
        }
        Ok(())
    }

    pub(super) fn bind_parameters(
        &mut self,
        entities: &[crate::ssa::model::EntityId],
        pending_owned_formals: &[(UnitSymbolId, SsaTypeId)],
    ) -> Result<(), LoweringError> {
        self.bind_parameters_with_hidden(entities, pending_owned_formals, None)
            .map(|_| ())
    }

    fn bind_parameters_with_hidden(
        &mut self,
        entities: &[crate::ssa::model::EntityId],
        pending_owned_formals: &[(UnitSymbolId, SsaTypeId)],
        hidden: Option<(usize, &[EntityType])>,
    ) -> Result<Vec<Slot>, LoweringError> {
        use crate::ssa::model::EntityId;
        let at = self.inputs.span;
        let invalid = || error(LoweringErrorKind::InvalidModel, at);
        if self.inputs.modes.len() != self.inputs.parameters.len() {
            return Err(invalid());
        }
        let mut entities = entities.iter();
        let mut hidden_slots = Vec::new();
        for (param_index, (symbol, mode)) in self
            .inputs
            .parameters
            .iter()
            .zip(&self.inputs.modes)
            .enumerate()
        {
            if let Some((replace, types)) = hidden
                && param_index == replace
            {
                for &ty in types {
                    if !matches!(entities.next(), Some(EntityId::Loan(_))) {
                        return Err(invalid());
                    }
                    let slot = self.body.slot(ty);
                    self.body.parameters.push(slot);
                    hidden_slots.push(slot);
                }
                continue;
            }
            let entity = entities.next().ok_or_else(invalid)?;
            let ty = if let Some((_, ty)) = pending_owned_formals
                .iter()
                .find(|(formal, _)| formal == symbol)
            {
                *ty
            } else if let Some((formal, physical)) = self.inputs.staged_identity_worker() {
                if *symbol != formal
                    || param_index != 0
                    || *mode != ParameterMode::Value
                    || hidden.is_some()
                {
                    return Err(invalid());
                }
                physical
            } else {
                self.symbol_ssa_type(*symbol, self.inputs.span)?
            };
            let arg_no = u32::try_from(param_index + 1).ok();
            match (entity, loan_kind(*mode)) {
                (crate::ssa::model::EntityId::Value(_), None) => {
                    let slot = self.body.slot(EntityType::Value(ty));
                    self.body.parameters.push(slot);
                    self.bind_owned(*symbol, slot, self.inputs.span)?;
                    if let Some((name, param_span)) =
                        crate::ssa::debug_locals::symbol_debug_info(self.inputs.names, *symbol)
                    {
                        self.body
                            .debug_locals
                            .push((name, slot, arg_no, param_span));
                    }
                    self.open_loop_parameter_bound(*symbol, *mode, slot)?;
                    self.header_parameter_bound(*symbol, *mode, slot)?;
                }
                (crate::ssa::model::EntityId::Loan(_), Some(kind)) => {
                    let slot = self.body.slot(EntityType::Loan { kind, target: ty });
                    self.body.parameters.push(slot);
                    self.borrowed.insert(*symbol, slot);
                    if let Some((name, param_span)) =
                        crate::ssa::debug_locals::symbol_debug_info(self.inputs.names, *symbol)
                    {
                        self.body
                            .debug_locals
                            .push((name, slot, arg_no, param_span));
                    }
                }
                _ => return Err(error(LoweringErrorKind::InvalidModel, self.inputs.span)),
            }
        }
        if entities.next().is_some() {
            return Err(invalid());
        }
        Ok(hidden_slots)
    }

    fn finish_return(
        &mut self,
        result: Option<Slot>,
        unit_return: bool,
        span: Span,
    ) -> Result<(), LoweringError> {
        let result = if unit_return {
            None
        } else {
            Some(result.ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?)
        };
        self.end_all_views(span)?;
        for owner in self.opened_lent.clone().into_iter().rev() {
            self.store_lent_payload(owner, span)?;
        }
        for loan in self.capture_loans.clone().into_iter().rev() {
            self.push(ROp::BorrowEnd { loan }, Vec::new(), span)?;
        }
        self.terminate(RTerm::Return(result), span)
    }

    fn lower_element_read_index(
        &mut self,
        place: UnitElementPlaceDescriptor,
        created: &[Slot],
        span: Span,
    ) -> Result<Option<Slot>, LoweringError> {
        let exits = self.inputs.index_diverges(place);
        // The receiver has been evaluated. Without an element access its field
        // loans must end before the index can move or replace the parent.
        let loans = if exits {
            self.end_index_receiver_loans(created, span)?;
            &[]
        } else {
            created
        };
        let receiver = if self.inputs.typed.expression_falls_through(place.index()) == Some(true)
            && self
                .inputs
                .typed
                .expression_falls_through(place.expression())
                == Some(true)
        {
            IndexReceiver::ElementRead {
                first_loan: self.index_receiver_loans.len(),
            }
        } else {
            IndexReceiver::Other
        };
        let index = self.lower_index_with_receiver(place.index().expression(), loans, receiver)?;
        if index.is_some()
            && (exits || self.copyability_of(place.element_type()) != Copyability::Copyable)
        {
            return Err(error(LoweringErrorKind::InvalidModel, span));
        }
        Ok(index)
    }

    fn lower_index_with_receiver(
        &mut self,
        index: ExpressionId,
        created: &[Slot],
        receiver: IndexReceiver,
    ) -> Result<Option<Slot>, LoweringError> {
        let outer_loans = self.index_receiver_loans.len();
        self.index_receiver_loans.extend_from_slice(created);
        self.index_receivers.push(receiver);
        let index = self.required(index);
        self.index_receivers.pop();
        self.index_receiver_loans.truncate(outer_loans);
        index
    }

    // ---- ownership facts ----

    /// Consumes every drop fact published at `point`, in publication order.
    fn drops(&mut self, point: UnitDropPoint) -> Result<(), LoweringError> {
        self.end_result_bindings(point)?;
        if self.finish_nullable_lexical_at(point)? {
            return Ok(());
        }
        if let Some((proof, _)) = self.inputs.when_resource
            && point == proof.exit()
        {
            if !self.maybe_finish_partial_resource(point, proof.original())? {
                return Err(error(LoweringErrorKind::InvalidModel, proof.original()));
            }
            return Ok(());
        }
        self.drops_after_result_bindings(point)?;
        match lang_frontend::ownership_checking::UnitConditionalOwnerEdge::at(point) {
            Some(edge) => self.conditional_owner_edge(edge, self.inputs.span),
            None => Ok(()),
        }
    }

    fn drops_after_result_bindings(&mut self, point: UnitDropPoint) -> Result<(), LoweringError> {
        if self
            .loops
            .iter()
            .any(|frame| frame.seq_for.is_some() || frame.map_for.is_some())
            && self.iteration_cleanup(point)?
        {
            return Ok(());
        }
        if self.emit_sealed_rebind_role(point)? {
            return Ok(());
        }
        let facts = self.collect_drops(point);
        self.emit_exit_ordinary_cleanup(point, &facts)?;
        if let UnitDropPoint::ControlTransfer(_) = point {
            // A jump abandons the pending temporaries of the call it leaves; the normal
            // path still delivers them to that call.
            self.consumed_drops
                .extend(facts.iter().map(|(index, _, _)| *index));
        } else {
            // Grouped operands can register several expression IDs for one slot.
            // Retire only slots actually dropped on this normal edge. A propagation
            // exit above must leave the success path's pending arguments intact.
            if matches!(
                point,
                UnitDropPoint::CallReturn(_) | UnitDropPoint::AfterBinaryOperands(_)
            ) {
                let retired = facts
                    .iter()
                    .filter_map(|(_, target, _)| match target {
                        UnitDropTarget::Temporary(id) => self.temporaries.get(id).copied(),
                        _ => None,
                    })
                    .collect::<BTreeSet<_>>();
                if !retired.is_empty() {
                    self.temporaries.retain(|_, slot| !retired.contains(slot));
                }
            }
            self.finish_drops(&facts);
        }
        Ok(())
    }

    fn caller_drop_facts(&self) -> &[lang_frontend::ownership_checking::UnitDropFact] {
        let facts = self.inputs.owned.drops();
        #[cfg(test)]
        if facts.is_empty()
            && self.inputs.drop_index.is_none()
            && let Some(drop) = self
                .inputs
                .exact_indexed_borrow_caller()
                .and_then(|receipt| receipt.source_owner_drop())
        {
            return std::slice::from_ref(drop);
        }
        facts
    }

    /// The not-yet-consumed facts at `point`.
    pub(super) fn collect_drops(&self, point: UnitDropPoint) -> Vec<(usize, UnitDropTarget, Span)> {
        let drops = self.caller_drop_facts();
        let conditional = self.inputs.owned.conditional_receiver_drops();
        let mut facts = Vec::new();
        let mut add = |index: usize| {
            #[cfg(test)]
            super::receiver_receipt::work_count::visit(|c| c.emission_drop_rows += 1);
            if let Some(fact) = drops.get(index)
                && fact.point() == point
                && !self.consumed_drops.contains(&index)
            {
                facts.push((index, fact.target(), fact.value_origin()));
            }
        };
        #[cfg(test)]
        super::receiver_receipt::work_count::visit(|c| {
            c.emission_drop_queries += 1;
            c.emission_drop_full_scan_rows += drops.len();
        });
        let selected = if let Some(index) = self.inputs.drop_index {
            index
                .emission_rows(point, drops)
                .iter()
                .copied()
                .for_each(&mut add);
            index.first_conditional_emission(point, conditional)
        } else {
            (0..drops.len()).for_each(&mut add);
            conditional.iter().find(|fact| fact.point() == point)
        };
        if let Some(cond) = selected
            && self
                .inputs
                .receiver
                .is_some_and(|r| r.owner == cond.owner() && self.move_only(r.ty))
        {
            let pos = cond.preceding_drops().min(facts.len());
            facts.insert(
                pos,
                (
                    usize::MAX,
                    UnitDropTarget::This(cond.owner()),
                    cond.value_origin(),
                ),
            );
        }
        facts
    }

    pub(super) fn finish_drops(&mut self, facts: &[(usize, UnitDropTarget, Span)]) {
        for (index, target, _) in facts {
            #[cfg(test)]
            if self
                .owner_plan
                .as_ref()
                .is_some_and(|plan| plan.drop_index == Some(*index))
                && owner_consumer_test_support::take_fault(
                    owner_consumer_test_support::OwnerFault::MissingFinish,
                )
            {
                continue;
            }
            if let UnitDropTarget::Temporary(expression) = target {
                self.temporaries.remove(expression);
            }
            self.consumed_drops.insert(*index);
        }
    }

    /// Enters a branch block: views proven for it become active on this path.
    pub(super) fn enter(&mut self, block: BlockRef) -> usize {
        self.block = Some(block);
        let mark = self.active_views.len();
        let (entered, pending): (Vec<View>, Vec<View>) = self
            .pending_views
            .drain(..)
            .partition(|view| view.target == block);
        self.pending_views = pending;
        let loop_depth = self.loops.len();
        self.active_views
            .extend(entered.into_iter().map(|view| View { loop_depth, ..view }));
        mark
    }

    /// Leaves a branch normally: ends the views it activated that are still live.
    pub(super) fn leave(&mut self, mark: usize, span: Span) -> Result<(), LoweringError> {
        let mark = mark.min(self.active_views.len());
        while self.active_views.len() > mark {
            let view = self.active_views.pop().expect("length checked");
            if self.block.is_some() {
                self.push(ROp::BorrowEnd { loan: view.slot }, Vec::new(), span)?;
            }
        }
        Ok(())
    }

    /// Drops the tracked active views of `symbol` already consumed by `NullableTake`.
    pub(super) fn consume_views_of(&mut self, symbol: UnitSymbolId) {
        self.active_views.retain(|view| view.symbol != symbol);
    }

    /// 判空或分支证明在当前循环层激活的视图。
    fn guard_view(
        &self,
        symbol: UnitSymbolId,
        slot: Slot,
        target: BlockRef,
        borrowed_source: Option<Slot>,
    ) -> View {
        View {
            symbol,
            slot,
            target,
            borrowed_source,
            when_scope: None,
            loop_depth: self.loops.len(),
        }
    }

    /// 最内层循环之外的活动视图数；它们排在循环内视图之前。
    pub(super) fn outer_loop_views(&self) -> usize {
        self.active_views
            .iter()
            .take_while(|view| view.loop_depth < self.loops.len())
            .count()
    }

    /// 分叉后每条出边都会析构这些所有者：先在公共前驱归还其视图，各边才一致。
    pub(super) fn end_views_dropped_by(
        &mut self,
        facts: &[(
            usize,
            lang_frontend::ownership_checking::UnitDropTarget,
            Span,
        )],
    ) -> Result<(), LoweringError> {
        for (_, target, span) in facts {
            if let lang_frontend::ownership_checking::UnitDropTarget::Named(symbol) = target {
                self.end_views_of(*symbol, *span)?;
            }
        }
        Ok(())
    }

    /// 归还 `symbol` 除 `kept` 以外的视图；`kept` 随后由拆包操作消耗。
    fn end_views_of_except(
        &mut self,
        symbol: UnitSymbolId,
        kept: Slot,
        span: Span,
    ) -> Result<(), LoweringError> {
        let ended: Vec<Slot> = self
            .active_views
            .iter()
            .filter(|view| view.symbol == symbol && view.slot != kept)
            .map(|view| view.slot)
            .collect();
        self.active_views.retain(|view| !ended.contains(&view.slot));
        for loan in ended.into_iter().rev() {
            self.push(ROp::BorrowEnd { loan }, Vec::new(), span)?;
        }
        Ok(())
    }

    /// Views must not outlive their owner: end them before it is dropped or moved.
    pub(super) fn end_views_of(
        &mut self,
        symbol: UnitSymbolId,
        span: Span,
    ) -> Result<(), LoweringError> {
        self.end_matching_views(symbol, None, span)
    }

    pub(super) fn end_binding_views(
        &mut self,
        symbol: UnitSymbolId,
        backing: Slot,
        span: Span,
    ) -> Result<(), LoweringError> {
        // Keep legacy untagged proof handling. Tagged If views must belong to
        // both this lexical binding and this exact live generation of its loan.
        self.end_matching_views(symbol, Some(backing), span)
    }

    fn end_matching_views(
        &mut self,
        symbol: UnitSymbolId,
        backing: Option<Slot>,
        span: Span,
    ) -> Result<(), LoweringError> {
        let mut ended = Vec::new();
        let mut kept = Vec::new();
        for view in self.active_views.drain(..) {
            if view.symbol == symbol && frames::matches_view_backing(backing, view.borrowed_source)
            {
                ended.push(view);
            } else {
                kept.push(view);
            }
        }
        self.active_views = kept;
        for view in ended {
            self.push(ROp::BorrowEnd { loan: view.slot }, Vec::new(), span)?;
        }
        Ok(())
    }

    /// A control transfer leaves every active view; they end before the terminator.
    pub(super) fn end_all_views(&mut self, span: Span) -> Result<(), LoweringError> {
        self.end_views_except(&[], span)
    }

    /// 归还 `held` 以外的全部视图；`held` 仍被其他借用引用，由调用方稍后归还。
    fn end_views_except(&mut self, held: &[Slot], span: Span) -> Result<(), LoweringError> {
        let (kept, ended): (Vec<_>, Vec<_>) = std::mem::take(&mut self.active_views)
            .into_iter()
            .partition(|view| held.contains(&view.slot));
        self.active_views = kept;
        for view in ended.into_iter().rev() {
            self.push(ROp::BorrowEnd { loan: view.slot }, Vec::new(), span)?;
        }
        Ok(())
    }

    /// Blocks that never receive a view (loop exits, joins) must not have pending ones.
    pub(super) fn leave_unclaimed(&mut self, mark: usize, span: Span) -> Result<(), LoweringError> {
        if self.active_views.len() != mark || !self.pending_views.is_empty() {
            return Err(error(LoweringErrorKind::InvalidModel, span));
        }
        Ok(())
    }

    /// The view proving `symbol` non-null on the current path, if any.
    pub(super) fn active_view(&self, symbol: UnitSymbolId) -> Option<Slot> {
        self.active_views
            .iter()
            .rev()
            .find(|view| view.symbol == symbol)
            .map(|view| view.slot)
    }

    fn active_typed_borrow_view(&self, symbol: UnitSymbolId) -> Option<Slot> {
        self.active_views
            .iter()
            .rev()
            .find(|view| {
                view.symbol == symbol
                    && view
                        .borrowed_source
                        .is_none_or(|source| self.borrowed.get(&symbol).copied() == Some(source))
            })
            .map(|view| view.slot)
    }
}
