//! ADR-0032 ownership refinement layer: typed and ownership facts become a slot-based
//! CFG with explicit moves, drops and loans; SSA construction is generic.
//!
//! During migration `lower_owned_unit_with_entry` routes a function instance here only
//! when [`accepts`] proves its whole body lies inside the migrated subset. Once routed,
//! a failure is an error; there is no fallback to the per-family lowering.
mod type_inputs;
use lang_frontend::ownership_checking::UnitLoweringFacts;
pub(in crate::ssa) use type_inputs::{RefineTypes, prepare_types};
pub(crate) mod arm_loop_receipt;
mod body;
mod borrowed_box;
mod box_value;
#[cfg(all(test, feature = "loan-observation-test-support"))]
pub(in crate::ssa) mod brx04_private;
pub(in crate::ssa) mod build;
mod input_proofs;
mod named_rotation_entry;
mod narrow_writer_wrapper;
pub(in crate::ssa) use named_rotation_entry::{
    NamedRotationInputs, NamedRotationThunkRole, emit_named_rotation, emit_named_rotation_thunk,
};
mod callable_rebinding;
mod capture_slot;
mod child_cycle_receipt;
mod common_backing_preflight;
mod conditional_alias;
mod container_append;
mod control_bridge_receipt;
mod cursor_projection;
#[cfg(test)]
pub(in crate::ssa) mod initializer_probe;
#[cfg(test)]
pub(in crate::ssa) mod inline_projection_authority;
#[cfg(test)]
pub(in crate::ssa) mod map_replacement_probe;
#[cfg(test)]
pub(in crate::ssa) mod n09_scalar_probe;
mod nested_body_receipt;
mod nested_exit_receipt;
mod nested_resume_receipt;
#[cfg(test)]
pub(in crate::ssa) mod net_guard_inner_trace;
mod ordinary_identity;
#[cfg(test)]
pub(crate) use crate::ssa::lower_frontend_tests::boxed_signature_storage_tests::owner_consumer_test_support::{
    OwnerFault, observe_owner_actions, with_owner_fault,
};
pub(crate) mod bounded_receipt;
pub(crate) mod branch_receipt;
pub(crate) mod child_receipt;
mod display;
mod element_field_path;
mod element_operand;
mod element_swap;
mod elvis;
mod emit;
mod field_operand;
pub(crate) mod forward_receipt;
pub(crate) mod fresh_loop_receipt;
mod indexed_member;
#[cfg(test)]
pub(in crate::ssa) mod indexed_member_trace;
mod inline_range;
mod inout_field;
pub(crate) mod loan_receipt;
pub(crate) mod loop_receipt;
mod map_exit;
mod map_field;
mod map_receiver_result;
pub(in crate::ssa) mod mbc02_field;
#[deny(dead_code)]
pub(crate) mod multi_receipt;
#[deny(dead_code)]
pub(crate) mod nested_receipt;
mod nullable_local_take;
mod nullable_when;
mod paired_range_retirement;
mod receiver_field_replace;
mod receiver_scalar_return;
mod tested_field;
mod thin_owned;
mod unit_argument;
mod unit_value;
mod value_equality;
pub(in crate::ssa) use nullable_when::owned_string_presence_only;
pub(crate) mod receiver_receipt;
#[deny(dead_code)]
pub(crate) mod single_receipt;
mod subset;
#[cfg(test)]
pub(in crate::ssa) use subset::assert_lines_action_mutations;
pub(in crate::ssa) use subset::integer as is_integer_builtin;
#[cfg(test)]
pub(in crate::ssa) use subset::trim_gate_probe::observe_inner as observe_trim_inner;

use std::collections::{BTreeMap, BTreeSet};

use lang_frontend::{
    ast::{ExpressionId, ItemId, StatementId},
    name_resolution::{DeclarationId, SourceUnitId, UnitSymbolId, ValidatedCompilationUnitNames},
    ownership_checking::{
        ConstEnabledOwnedUnit, LoanKind, UnitDropPoint, UnitDropTarget, UnitLoanTarget,
    },
    parser::{Expression, ParsedFile},
    source::{SourceMap, Span},
    type_checking::{
        BuiltinType, CompilationUnitTypes, Copyability, ExpressionCategory, NominalKind,
        ParameterMode, UnitAggregateProjectionKind, UnitAggregateProjectionReceiver,
        UnitCallTarget, UnitExpressionId, UnitTypeId, UnitTypeKind,
    },
};

use super::{
    lowering_support::{LoweringError, callable_instances::SourceToken},
    model::{BlockId, EntityId, EntityType, Function, FunctionId, SsaTypeId},
    unit_plan::{UnitCallablePlan, UnitFunctionInstanceKey},
};

#[derive(Clone, Debug)]
pub(in crate::ssa) enum RefineBody {
    Expression(ExpressionId),
    Block(StatementId),
    /// A lambda thunk body (ADR-0034 §1).
    Lambda(RefineThunk),
}

/// One capture slot in a lambda thunk's borrowed environment (ADR-0034 §1).
#[derive(Clone, Copy, Debug)]
pub(in crate::ssa) struct RefineThunkCapture {
    pub(in crate::ssa) symbol: UnitSymbolId,
    pub(in crate::ssa) ty: UnitTypeId,
    pub(in crate::ssa) target: SsaTypeId,
    pub(in crate::ssa) captured_view: bool,
    pub(in crate::ssa) storage: SsaTypeId,
    /// A separately formed view of a checked concrete pointer slot.
    pub(in crate::ssa) callable_view: Option<SsaTypeId>,
    pub(in crate::ssa) mode: lang_frontend::ownership_checking::ClosureCaptureMode,
    /// Frontend permission, distinct from the environment storage class.
    pub(in crate::ssa) borrow_kind: Option<LoanKind>,
    pub(in crate::ssa) span: Span,
}

/// A lambda thunk instance lowered by the refinement layer (ADR-0034 §1).
#[derive(Clone, Debug)]
pub(in crate::ssa) struct RefineThunk {
    pub(in crate::ssa) mbc02_field: Option<mbc02_field::Receipt>,
    pub(in crate::ssa) enclosing: Option<UnitExpressionId>,
    pub(in crate::ssa) expression: lang_frontend::type_checking::UnitExpressionId,
    pub(in crate::ssa) body: StatementId,
    pub(in crate::ssa) result: Option<ExpressionId>,
    /// The closure's `.environment` aggregate type when `!captures.is_empty()`.
    pub(in crate::ssa) environment: Option<SsaTypeId>,
    /// If present, the exact outer named call authorizing a direct scalar-loan
    /// prefix instead of a concrete closure environment.
    pub(in crate::ssa) direct_capture_call: Option<UnitExpressionId>,
    pub(in crate::ssa) captures: Vec<RefineThunkCapture>,
}

/// The current receiver of a method instance; its entity precedes the parameters.
#[derive(Clone, Copy, Debug)]
pub(in crate::ssa) struct RefineReceiver {
    /// The classifier whose member this is; implicit-`this` projections name it.
    pub(in crate::ssa) owner: DeclarationId,
    pub(in crate::ssa) ty: UnitTypeId,
    /// Value, Borrow (a shared loan) or Inout (an exclusive loan).
    pub(in crate::ssa) mode: ParameterMode,
}

/// One capture of a lambda of this function instance (ADR-0034).
#[derive(Clone, Copy, Debug)]
pub(in crate::ssa) struct RefineCapture {
    pub(in crate::ssa) symbol: UnitSymbolId,
    /// Concrete source type carried by the layout planner, not inferred from storage.
    pub(in crate::ssa) unit_ty: UnitTypeId,
    /// The captured binding's SSA type.
    pub(in crate::ssa) ty: SsaTypeId,
    pub(in crate::ssa) checked_callable_layout: bool,
    pub(in crate::ssa) captured_view: Option<SsaTypeId>,
    pub(in crate::ssa) mode: lang_frontend::ownership_checking::ClosureCaptureMode,
    /// Frontend permission, distinct from the environment storage class.
    pub(in crate::ssa) borrow_kind: Option<LoanKind>,
    pub(in crate::ssa) effect: lang_frontend::ownership_checking::ClosureCaptureEffect,
}

/// A lambda of this function instance: its callable value type, thunk and captures.
#[derive(Clone, Debug)]
pub(in crate::ssa) struct RefineCallable {
    /// Function pointer (no captures) or concrete closure type.
    pub(in crate::ssa) callable: SsaTypeId,
    pub(in crate::ssa) thunk: FunctionId,
    pub(in crate::ssa) captures: Vec<RefineCapture>,
}

/// Physical wrapper choices local to a source-qualified terminal loop.
#[derive(Clone, Debug)]
pub(in crate::ssa) struct RefineGuardedCapture {
    pub(in crate::ssa) evidence: lang_frontend::ownership_checking::UnitGuardedCaptureLayout,
    pub(in crate::ssa) wrappers: [GuardedWrapper; 2],
}

#[derive(Clone, Copy, Debug)]
pub(in crate::ssa) struct GuardedWrapper {
    pub(in crate::ssa) callable: SsaTypeId,
    pub(in crate::ssa) thunk: FunctionId,
}

/// Source-local lexical while facts, built at most once when an iteration route needs them.
#[derive(Default)]
pub(in crate::ssa) struct WhileScopes(
    std::cell::OnceCell<Option<std::collections::BTreeMap<(usize, usize), bool>>>,
);

/// Everything one function or lambda thunk instance needs; all facts come from the same unit.
/// Crate-internal lowering input; it must be derived from a signed frontend
/// receipt at an explicit Refine-only intake, never reconstructed from the AST.
#[derive(Clone, Copy)]
pub(in crate::ssa) struct PartialResourceInput<'a> {
    pub(in crate::ssa) factory_call: Option<(FunctionId, Span)>,
    pub(in crate::ssa) guarded: Option<(
        lang_frontend::type_checking::UnitItemId,
        &'a lang_frontend::ownership_checking::PreparedPartialResource,
    )>,
    pub(in crate::ssa) second_close_error_drop:
        Option<lang_frontend::ownership_checking::UnitDropFact>,
    pub(in crate::ssa) suffix_errors: Option<[lang_frontend::ownership_checking::UnitDropPoint; 2]>,
    pub(in crate::ssa) three_owner_normal_drops:
        Option<[lang_frontend::ownership_checking::UnitDropFact; 2]>,
    pub(in crate::ssa) complementary_peer_drops:
        Option<&'a [lang_frontend::ownership_checking::UnitDropFact]>,
    pub(in crate::ssa) propagation_drops: &'a [lang_frontend::ownership_checking::UnitDropFact],
    pub(in crate::ssa) late_peer_errors: Option<
        [(
            lang_frontend::type_checking::UnitExpressionId,
            Option<lang_frontend::ownership_checking::UnitDropFact>,
        ); 2],
    >,
    pub(in crate::ssa) carrier_first: bool,
    pub(in crate::ssa) control: lang_frontend::type_checking::UnitExpressionId,
    pub(in crate::ssa) resource: UnitTypeId,
    pub(in crate::ssa) edge: build::partial_resource::PartialResourceEdgeContract,
    pub(in crate::ssa) additional_control: Option<lang_frontend::type_checking::UnitExpressionId>,
    pub(in crate::ssa) additional: Option<(
        UnitTypeId,
        build::partial_resource::PartialResourceEdgeContract,
    )>,
    pub(in crate::ssa) reinit: Option<build::partial_resource::ReinitResourceInput>,
    pub(in crate::ssa) early: Option<build::partial_resource::PartialResourceEarlyInput>,
}

/// This private worker has no callable-view parameter at the selected
/// formal. Its physical replacement is the direct-thunk loan prefix.
#[derive(Clone)]
pub(in crate::ssa) struct DirectCaptureWorker {
    pub(in crate::ssa) caller: SourceToken,
    pub(in crate::ssa) outer_call: UnitExpressionId,
    pub(in crate::ssa) formation: UnitExpressionId,
    pub(in crate::ssa) worker: FunctionId,
    pub(in crate::ssa) thunk: FunctionId,
    pub(in crate::ssa) initializer: Option<FunctionId>,
    /// `None` for the outer worker; otherwise the forwarding call whose private
    /// helper variant this body is.
    pub(in crate::ssa) hop: Option<UnitExpressionId>,
    /// Every forwarding call of this site's tree and its private helper variant.
    pub(in crate::ssa) hops: BTreeMap<UnitExpressionId, FunctionId>,
}

pub(in crate::ssa) type DirectCaptureCalls =
    BTreeMap<SourceToken, BTreeMap<UnitExpressionId, DirectCaptureWorker>>;

pub(in crate::ssa) struct RefineInputs<'a> {
    pub(in crate::ssa) indexed_borrow_preparation:
        Option<&'a lang_frontend::ownership_checking::IndexedBorrowPreparation>,
    pub(in crate::ssa) sources: &'a SourceMap,
    pub(in crate::ssa) nullable_lexical_resource: Option<nullable_lexical::Input<'a>>,
    pub(in crate::ssa) when_resource: Option<(
        &'a lang_frontend::ownership_checking::PreparedWhenResource,
        SsaTypeId,
    )>,
    pub(in crate::ssa) partial_resource: Option<PartialResourceInput<'a>>,
    pub(in crate::ssa) loop_resource: Option<build::partial_resource::LoopResourceInput>,
    pub(in crate::ssa) parsed: &'a ParsedFile,
    pub(in crate::ssa) while_scopes: &'a WhileScopes,
    pub(in crate::ssa) source_unit: SourceUnitId,
    pub(in crate::ssa) names: &'a ValidatedCompilationUnitNames,
    pub(in crate::ssa) typed: &'a CompilationUnitTypes,
    pub(in crate::ssa) owned: &'a dyn UnitLoweringFacts,
    pub(in crate::ssa) owned_receiver_sequence_facts: Option<&'a OwnedReceiverSequenceFacts>,
    pub(in crate::ssa) single_receiver_receipts: Option<&'a SingleReceiverReceiptIndex>,
    pub(in crate::ssa) drop_index: Option<&'a RefineDropIndex>,
    pub(in crate::ssa) single_receiver_facts: Option<&'a SingleReceiverFacts>,
    /// Present for the constant capability; const uses stay on the existing path.
    pub(in crate::ssa) constant_owned: Option<&'a ConstEnabledOwnedUnit>,
    pub(in crate::ssa) function_ids: &'a BTreeMap<UnitFunctionInstanceKey, FunctionId>,
    pub(in crate::ssa) source_plan: &'a UnitCallablePlan,
    pub(in crate::ssa) source_token: SourceToken,
    pub(in crate::ssa) direct_field_view: Option<SsaTypeId>,
    pub(in crate::ssa) direct_capture_worker: Option<DirectCaptureWorker>,
    pub(in crate::ssa) direct_capture_calls:
        Option<&'a BTreeMap<UnitExpressionId, DirectCaptureWorker>>,
    pub(in crate::ssa) references: &'a BTreeMap<(usize, usize), UnitSymbolId>,
    /// `Some` for a function instance, `None` for a lambda thunk.
    pub(in crate::ssa) function_item: Option<ItemId>,
    /// Authored nominal owner from an ordinary planned member instance.
    pub(in crate::ssa) function_owner: Option<DeclarationId>,
    pub(in crate::ssa) body: RefineBody,
    pub(in crate::ssa) return_type: UnitTypeId,
    pub(in crate::ssa) receiver: Option<RefineReceiver>,
    /// Parameters in declaration order.
    pub(in crate::ssa) parameters: Vec<UnitSymbolId>,
    /// Per parameter: Value, Borrow (a shared loan) or Inout (an exclusive loan).
    pub(in crate::ssa) modes: Vec<ParameterMode>,
    pub(in crate::ssa) span: Span,
    /// The instance's type-parameter substitutions; empty for a non-generic function.
    pub(in crate::ssa) substitutions: &'a BTreeMap<UnitSymbolId, UnitTypeId>,
    /// The concrete `Self` of a static-self instance.
    pub(in crate::ssa) static_self: Option<UnitTypeId>,
    /// This instance's lambdas, by lambda expression (ADR-0034).
    pub(in crate::ssa) callables:
        &'a BTreeMap<lang_frontend::type_checking::UnitExpressionId, RefineCallable>,
    pub(in crate::ssa) rotating: Option<&'a crate::ssa::unit_lower::closure::rotating_outer::Plan>,
    pub(in crate::ssa) mixed_owned_break:
        Option<&'a crate::ssa::unit_lower::closure::mixed_owned_wrapper::BreakPair>,
    pub(in crate::ssa) mixed_owned_wrapper:
        Option<&'a crate::ssa::unit_lower::closure::mixed_owned_wrapper::Pair>,
    pub(in crate::ssa) alternative_owned:
        Option<&'a crate::ssa::unit_lower::closure::alternative_owned::OuterPair>,
    pub(in crate::ssa) previous_choices: Option<
        &'a BTreeMap<
            lang_frontend::type_checking::UnitStatementId,
            crate::ssa::unit_lower::closure::previous_choice_preflight::Caller,
        >,
    >,
    pub(in crate::ssa) guarded_captures: Option<
        &'a std::collections::BTreeMap<
            lang_frontend::type_checking::UnitStatementId,
            RefineGuardedCapture,
        >,
    >,
    /// Callable view targets of Borrow function types, by concrete function type.
    pub(in crate::ssa) views: &'a BTreeMap<UnitTypeId, SsaTypeId>,
    /// `Result` 载荷中函数类型的具体布局（SPEC-1383）。
    pub(in crate::ssa) stored_callables: &'a BTreeMap<UnitTypeId, SsaTypeId>,
    /// Concrete callable return types of planned functions that return a callable.
    pub(in crate::ssa) callable_returns: &'a BTreeMap<FunctionId, SsaTypeId>,
    /// Sealed known-function targets mapped to their `(FunctionId, FunctionPointer SsaTypeId)`.
    pub(in crate::ssa) known_functions:
        &'a BTreeMap<lang_frontend::type_checking::UnitCallableTarget, (FunctionId, SsaTypeId)>,
    /// Source parameter index when the function returns a shared borrow.
    pub(in crate::ssa) borrow_return: Option<usize>,
    /// Source parameter/receiver index when the function returns a `RangeView` carrier.
    pub(in crate::ssa) carrier_return: Option<usize>,
}

mod guarded_complementary;
pub(in crate::ssa) mod nullable_lexical;
mod route;
#[cfg(test)]
pub(in crate::ssa) mod route_gate_trace;
pub(in crate::ssa) use build::first_borrowed_rebind::owned_nested_loop::OwnedNestedSite;
#[cfg(all(test, feature = "project-route-observation-test-support"))]
pub(crate) use route::per_family_override_active;
#[cfg(test)]
pub(crate) use route::with_per_family_lowering;
pub(in crate::ssa) use route::{CallableRoute, route};

struct BorrowedElement {
    receiver: UnitExpressionId,
    index: UnitExpressionId,
    element: UnitTypeId,
    range: bool,
}

impl RefineInputs<'_> {
    fn indexed_lexical(
        &self,
    ) -> Option<&lang_frontend::ownership_checking::UnitIndexedLexicalBorrow> {
        let item =
            lang_frontend::type_checking::UnitItemId::new(self.source_unit, self.function_item?);
        let proof = self.owned.indexed_lexical_borrow(self.typed, item)?;
        self.drop_index?.validate_indexed_lexical(self, proof)?;
        Some(proof)
    }

    fn indexed_lexical_index_owner(&self, id: UnitExpressionId) -> Option<UnitSymbolId> {
        let proof = self.indexed_lexical()?;
        (proof.address().expression() == id).then_some(proof.owner())
    }

    fn indexed_lexical_initializer_owner(&self, id: UnitExpressionId) -> Option<UnitSymbolId> {
        let proof = self.indexed_lexical()?;
        (proof.initializer() == id).then_some(proof.owner())
    }

    fn indexed_lexical_field(&self, id: UnitExpressionId) -> bool {
        self.indexed_lexical()
            .is_some_and(|proof| proof.fields().iter().any(|row| row.expression() == id))
    }

    fn direct_field(
        &self,
    ) -> Option<(
        &crate::ssa::unit_plan::direct_owned_field::PlannedField,
        SsaTypeId,
    )> {
        let field = self.source_plan.direct_owned_field_probe()?;
        if field.owner != self.source_token
            || field.source.formation.source_unit() != self.source_unit
        {
            return None;
        }
        self.direct_field_view.map(|view| (field, view))
    }
    /// Keep a range element distinct from an owning container index all the way to emission.
    fn borrowed_element(&self, id: UnitExpressionId) -> Option<BorrowedElement> {
        let (receiver, index, element, range) = if let Some(d) = self.typed.element_place(id) {
            (d.receiver(), d.index(), d.element_type(), false)
        } else {
            let d = self.typed.range_element_place(id)?;
            (d.receiver(), d.index(), d.element_type(), true)
        };
        (receiver.source_unit() == self.source_unit && index.source_unit() == self.source_unit)
            .then_some(BorrowedElement {
                receiver,
                index,
                element,
                range,
            })
    }

    /// No member operation follows a receiver whose verified evaluation never continues.
    fn non_completing_projection_receiver(
        &self,
        expression: UnitExpressionId,
    ) -> Option<ExpressionId> {
        let receiver = if let Some(rc) = self.typed.rc_operation(expression) {
            (rc.expression() == expression).then_some(rc.receiver())?
        } else if let Some(projection) = self.typed.aggregate_projection(expression) {
            let UnitAggregateProjectionReceiver::Expression(receiver) = projection.receiver()
            else {
                return None;
            };
            (projection.expression() == expression).then_some(receiver)?
        } else {
            self.typed.string_operation(expression)?.receiver()
        };
        (receiver.source_unit() == self.source_unit
            && self.typed.expression_falls_through(receiver) == Some(false))
        .then_some(receiver.expression())
    }

    fn conditional_temporary_ids(&self) -> BTreeSet<UnitExpressionId> {
        let scope = self.scope_span().unwrap_or(self.span);
        self.owned
            .drops()
            .iter()
            .filter_map(|fact| {
                let UnitDropTarget::Temporary(id) = fact.target() else {
                    return None;
                };
                let origin = fact.value_origin();
                (fact.is_conditional_temporary()
                    && id.source_unit() == self.source_unit
                    && origin.source_id() == scope.source_id()
                    && origin.start() >= scope.start()
                    && origin.end() <= scope.end())
                .then_some(id)
            })
            .collect()
    }
}

/// Lowers an accepted function body into `function`, whose `entry` block holds
/// `parameters` (the receiver entity, if any, then one per `inputs.parameters` symbol).
pub(in crate::ssa) fn lower(
    inputs: &RefineInputs<'_>,
    function: &mut Function,
    entry: BlockId,
    parameters: &[EntityId],
    types: &RefineTypes<'_>,
) -> Result<(), LoweringError> {
    lower_routed(inputs, function, entry, parameters, types, None)
}

pub(in crate::ssa) fn lower_routed(
    inputs: &RefineInputs<'_>,
    function: &mut Function,
    entry: BlockId,
    parameters: &[EntityId],
    types: &RefineTypes<'_>,
    selected_list: Option<OwnedNestedSite>,
) -> Result<(), LoweringError> {
    if inputs.function_item.is_some_and(|item| {
        inputs
            .owned
            .requires_named_owned_body(lang_frontend::type_checking::UnitItemId::new(
                inputs.source_unit,
                item,
            ))
    }) {
        return Err(crate::ssa::lowering_support::error(
            crate::ssa::lowering_support::LoweringErrorKind::UnsupportedNode,
            inputs.span,
        ));
    }
    let thin_owned_worker = inputs.thin_owned_worker();
    let pending_owned_formal = if let Some(thin) = thin_owned_worker {
        Some(thin_owned::physical_formal(
            inputs, function, entry, parameters, types, thin,
        )?)
    } else if let Some(key) = inputs.source_plan.source(inputs.source_token)
        && inputs.source_plan.is_pending_owned_instance(key)
    {
        let missing = || {
            crate::ssa::lowering_support::error(
                crate::ssa::lowering_support::LoweringErrorKind::MissingFact,
                inputs.span,
            )
        };
        let [owner, _] = inputs.parameters.as_slice() else {
            return Err(missing());
        };
        let [first @ EntityId::Value(_), EntityId::Loan(_)] = parameters else {
            return Err(missing());
        };
        let [(0, token)] = key.callable_arguments() else {
            return Err(missing());
        };
        if !matches!(
            inputs.source_plan.callable(*token),
            Some(crate::ssa::lowering_support::callable_instances::CallableKey::Lambda { .. })
        ) || inputs.function_ids.get(key) != Some(&function.id())
            || inputs.modes
                != [
                    lang_frontend::type_checking::ParameterMode::Value,
                    lang_frontend::type_checking::ParameterMode::Borrow,
                ]
            || inputs.receiver.is_some()
            || function
                .block(entry)
                .is_none_or(|block| block.parameters.as_slice() != parameters)
        {
            return Err(missing());
        }
        let Some(EntityType::Value(concrete)) = function.entity(*first).map(|value| value.ty)
        else {
            return Err(missing());
        };
        if !matches!(types.ssa_types.get(concrete.index()),
            Some(super::model::SsaTypeKind::ConcreteClosure { captures, .. })
            if matches!(captures.as_slice(), [capture]
                if capture.mode == super::model::ClosureCaptureMode::Owned))
        {
            return Err(missing());
        }
        Some((*owner, concrete))
    } else {
        None
    };
    let body = build::build(
        inputs,
        parameters,
        types,
        selected_list,
        pending_owned_formal.as_slice(),
        None,
    )?;
    if (matches!(&inputs.body, RefineBody::Lambda(thunk) if thunk.direct_capture_call.is_some())
        || inputs.direct_capture_worker.is_some())
        && (inputs
            .direct_capture_worker
            .as_ref()
            .is_some_and(|variant| variant.worker != function.id())
            || function
                .block(entry)
                .is_none_or(|block| block.parameters.as_slice() != parameters)
            || parameters.len() != body.parameters.len()
            || parameters
                .iter()
                .zip(&body.parameters)
                .any(|(&entity, slot)| {
                    function.entity(entity).map(|data| data.ty) != body.slots.get(slot.0).copied()
                }))
    {
        return Err(crate::ssa::lowering_support::error(
            crate::ssa::lowering_support::LoweringErrorKind::InvalidModel,
            inputs.span,
        ));
    }
    if let Some(thin) = thin_owned_worker {
        thin_owned::checked_body(inputs, thin, &body, types)?;
    }
    #[cfg(test)]
    two_receiver_plan_test_support::record(function.id(), &body);
    emit::emit(&body, function, entry, parameters, inputs.span)?;
    #[cfg(test)]
    ROUTED.with(|routed| {
        if let Some(routed) = routed.borrow_mut().as_mut() {
            routed.push(function.name.clone());
        }
    });
    Ok(())
}

#[cfg(test)]
thread_local! {
    static ROUTED: std::cell::RefCell<Option<Vec<String>>> = const { std::cell::RefCell::new(None) };
}

/// Test-only: runs `lower` and returns the names of the functions this layer lowered,
/// in lowering order.
#[cfg(test)]
pub(crate) fn observe_routing<T>(lower: impl FnOnce() -> T) -> (T, Vec<String>) {
    ROUTED.with(|routed| *routed.borrow_mut() = Some(Vec::new()));
    let result = lower();
    let names = ROUTED.with(|routed| routed.borrow_mut().take().unwrap_or_default());
    (result, names)
}

#[cfg(test)]
mod owner_drop_observation;
#[cfg(test)]
pub(crate) use owner_drop_observation::observe_owner_drops;
#[cfg(test)]
use owner_drop_observation::record_owner_drop;

#[cfg(test)]
mod owner_call_observation;
#[cfg(test)]
pub(crate) use owner_call_observation::{observe_owner_calls, observe_owner_returns};
#[cfg(test)]
use owner_call_observation::{record_owner_call, record_owner_return};

pub(crate) mod named_receipt;

pub(crate) mod temporary_receipt;

pub(crate) mod aux_binding_receipt;
pub(crate) mod auxiliary_sequence_receipt;
pub(crate) mod binding_receipt;
pub(crate) mod distinct_aux_receipt;
pub(crate) mod interleaved_aux_receipt;
pub(crate) mod later_aux_receipt;
pub(crate) mod multi_binding_receipt;

mod statements;

#[cfg(test)]
pub(in crate::ssa::refine) mod temporary_ci_tests;

#[cfg(test)]
pub(in crate::ssa) mod two_receiver_plan_test_support;

#[cfg(test)]
pub(in crate::ssa) mod two_receiver_route_metrics;

mod owned_receiver_sequence_facts;
pub(in crate::ssa) use owned_receiver_sequence_facts::OwnedReceiverSequenceFacts;

mod single_receiver_receipt_index;
pub(in crate::ssa) use single_receiver_receipt_index::SingleReceiverReceiptIndex;

mod single_receiver_facts;
pub(in crate::ssa) use single_receiver_facts::SingleReceiverFacts;

mod drop_index;
pub(in crate::ssa) use drop_index::RefineDropIndex;

mod conditional_range_custody;

pub(in crate::ssa) use named_rotation_entry::emit_conditional_break;

mod scoped_nested;
mod scoped_worker;
pub(in crate::ssa) use scoped_worker::lower_scoped_worker;

/// Scoped experiment: run the ordinary Refine builder and SSA emitter with one
/// authenticated mixed-loop cleanup pair. This is not an ordinary Unit entry.
#[allow(clippy::too_many_arguments)]
pub(in crate::ssa) fn lower_mixed_loop_cleanup<'a>(
    mut inputs: RefineInputs<'a>,
    function: &mut Function,
    entry: BlockId,
    parameters: &[EntityId],
    types: &RefineTypes<'a>,
    proof: &'a lang_frontend::ownership_checking::MixedLoopCleanupProof,
    final_types: &lang_frontend::type_checking::UnitFinalTypeReceipt,
    site: (DeclarationId, UnitSymbolId, UnitExpressionId),
) -> Result<(), LoweringError> {
    let body = build::build_with_mixed_loop_cleanup(
        &mut inputs,
        parameters,
        types,
        proof,
        final_types,
        site,
    )?;
    emit::emit(&body, function, entry, parameters, inputs.span)
}

/// Test-only explicit source-selected VPL route. Uses the same Builder and
/// emitter as ordinary Refine; the caller still runs the normal final verifier.
#[cfg(test)]
pub(in crate::ssa) fn lower_vpl_selected(
    inputs: &RefineInputs<'_>,
    function: &mut Function,
    entry: BlockId,
    parameters: &[EntityId],
    types: &RefineTypes<'_>,
    call: UnitExpressionId,
) -> Result<(), LoweringError> {
    if !subset::accepts_vpl(inputs, call) {
        return Err(crate::ssa::lowering_support::error(
            crate::ssa::lowering_support::LoweringErrorKind::UnsupportedNode,
            inputs.span,
        ));
    }
    let body = build::vpl01::build_selected(inputs, parameters, types, call)?;
    emit::emit(&body, function, entry, parameters, inputs.span)
}
