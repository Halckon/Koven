//! ADR-0032 ownership refinement layer: typed and ownership facts become a slot-based
//! CFG with explicit moves, drops and loans; SSA construction is generic.
//!
//! During migration `lower_owned_unit_with_entry` routes a function instance here only
//! when [`accepts`] proves its whole body lies inside the migrated subset. Once routed,
//! a failure is an error; there is no fallback to the per-family lowering.
use lang_frontend::ownership_checking::UnitLoweringFacts;
pub(crate) mod arm_loop_receipt;
mod body;
pub(in crate::ssa) mod build;
mod named_rotation_entry;
pub(in crate::ssa) use named_rotation_entry::{
    NamedRotationInputs, NamedRotationThunkRole, emit_named_rotation, emit_named_rotation_thunk,
};
mod callable_rebinding;
mod child_cycle_receipt;
mod common_backing_preflight;
mod conditional_alias;
mod control_bridge_receipt;
#[cfg(test)]
pub(in crate::ssa) mod initializer_probe;
mod nested_body_receipt;
mod nested_exit_receipt;
mod nested_resume_receipt;
#[cfg(test)]
pub(crate) use crate::ssa::lower_frontend_tests::boxed_signature_storage_tests::owner_consumer_test_support::{
    OwnerFault, observe_owner_actions, with_owner_fault,
};
pub(crate) mod bounded_receipt;
pub(crate) mod branch_receipt;
pub(crate) mod child_receipt;
mod display;
mod element_swap;
mod elvis;
mod emit;
mod field_operand;
pub(crate) mod forward_receipt;
pub(crate) mod fresh_loop_receipt;
#[cfg(feature = "d10-catalog-experiment")]
pub(crate) mod identity_return;
mod inline_range;
mod inout_field;
pub(crate) mod loan_receipt;
pub(crate) mod loop_receipt;
mod map_exit;
#[deny(dead_code)]
pub(crate) mod multi_receipt;
#[deny(dead_code)]
pub(crate) mod nested_receipt;
mod nullable_when;
mod paired_range_retirement;
mod receiver_field_replace;
mod receiver_scalar_return;
mod unit_argument;
pub(in crate::ssa) use nullable_when::owned_string_presence_only;
pub(crate) mod receiver_receipt;
#[deny(dead_code)]
pub(crate) mod single_receipt;
mod subset;
pub(in crate::ssa) use subset::integer as is_integer_builtin;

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
    pub(in crate::ssa) span: Span,
}

/// A lambda thunk instance lowered by the refinement layer (ADR-0034 §1).
#[derive(Clone, Debug)]
pub(in crate::ssa) struct RefineThunk {
    pub(in crate::ssa) enclosing: Option<UnitExpressionId>,
    pub(in crate::ssa) expression: lang_frontend::type_checking::UnitExpressionId,
    pub(in crate::ssa) body: StatementId,
    pub(in crate::ssa) result: Option<ExpressionId>,
    /// The closure's `.environment` aggregate type when `!captures.is_empty()`.
    pub(in crate::ssa) environment: Option<SsaTypeId>,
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
    /// The captured binding's SSA type.
    pub(in crate::ssa) ty: SsaTypeId,
    pub(in crate::ssa) checked_callable_layout: bool,
    pub(in crate::ssa) captured_view: Option<SsaTypeId>,
    pub(in crate::ssa) mode: lang_frontend::ownership_checking::ClosureCaptureMode,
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
pub(in crate::ssa) struct RefineInputs<'a> {
    pub(in crate::ssa) sources: &'a SourceMap,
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
    pub(in crate::ssa) references: &'a BTreeMap<(usize, usize), UnitSymbolId>,
    /// `Some` for a function instance, `None` for a lambda thunk.
    pub(in crate::ssa) function_item: Option<ItemId>,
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

impl RefineInputs<'_> {
    fn synchronous_borrow_use(
        &self,
        call: UnitExpressionId,
        argument: UnitExpressionId,
    ) -> Option<&drop_index::SynchronousBorrowUse> {
        let facts = self.owned.borrow_results().call_uses();
        if let Some(index) = self.drop_index {
            index.synchronous_borrow_use(facts, (call, argument))
        } else {
            facts
                .iter()
                .find(|fact| fact.call() == call && fact.argument() == argument)
        }
    }

    /// A capture's origin span may be the nested reference that caused it
    /// to be captured. The owning closure, not the nested thunk, drops it.
    fn is_enclosing_capture_drop(&self, target: UnitDropTarget) -> bool {
        matches!(
            (&self.body, target),
            (RefineBody::Lambda(thunk), UnitDropTarget::Captured { closure, .. })
                if thunk.enclosing == Some(closure)
        )
    }

    fn is_nullable_string(&self, ty: UnitTypeId) -> bool {
        crate::ssa::lowering_support::is_nullable_string(self.typed, ty)
    }

    /// A bottom right operand can exit after the nullable left operand has completed.
    fn is_nullable_string_equality(&self, left: UnitTypeId, right: UnitTypeId) -> bool {
        if crate::ssa::lowering_support::nullable_string_presence_on_left(self.typed, left, right)
            .is_some()
        {
            return true;
        }
        let types = self.typed.types();
        let left_nullable = self.is_nullable_string(left);
        let right_nullable = self.is_nullable_string(right);
        if left_nullable {
            right_nullable
                || matches!(
                    types.get(right),
                    Some(UnitTypeKind::Builtin(
                        BuiltinType::String | BuiltinType::Nothing
                    ))
                )
        } else {
            right_nullable
                && matches!(
                    types.get(left),
                    Some(UnitTypeKind::Builtin(BuiltinType::String))
                )
        }
    }

    /// A negated, direct Rc null comparison; logical combinations keep their own edge rules.
    fn negated_rc_null_test(&self, mut expression: ExpressionId) -> Option<(UnitSymbolId, bool)> {
        use lang_frontend::{parser::PrefixOperator, type_checking::IntrinsicTypeConstructor};

        let mut negated = false;
        let mut saw_not = false;
        loop {
            match self
                .parsed
                .ast()
                .expressions()
                .get(expression)
                .ok()?
                .payload()
            {
                Expression::Group { expression: inner } => expression = *inner,
                Expression::Prefix {
                    operator: PrefixOperator::Not,
                    operand,
                    ..
                } => {
                    expression = *operand;
                    saw_not = true;
                    negated = !negated;
                }
                _ => break,
            }
        }
        if !saw_not {
            return None;
        }
        let fact = self
            .typed
            .null_comparison(UnitExpressionId::new(self.source_unit, expression))?;
        let UnitTypeKind::Nullable(inner) = self
            .typed
            .types()
            .get(self.concrete(fact.nullable_type())?)?
        else {
            return None;
        };
        matches!(
            self.typed.types().get(*inner),
            Some(UnitTypeKind::Intrinsic {
                constructor: IntrinsicTypeConstructor::Rc,
                ..
            })
        )
        .then_some((fact.symbol(), fact.non_null_when_true() ^ negated))
    }

    fn string_entry_source(&self) -> Option<UnitSymbolId> {
        let index = self.borrow_return?;
        let source = *self.parameters.get(index)?;
        (self.modes.get(index) == Some(&ParameterMode::Borrow)
            && self.carrier_return.is_none()
            && matches!(
                self.typed.types().get(self.return_type),
                Some(UnitTypeKind::Builtin(BuiltinType::String))
            )
            && self
                .typed
                .symbol_type(source)
                .and_then(|ty| self.concrete(ty))
                == Some(self.return_type))
        .then_some(source)
    }

    fn abandoned_borrow_result_call(&self, id: UnitExpressionId) -> bool {
        // Only lower the call prefix when both frontend phases and dispatch planning
        // agree that execution never reaches the callee.
        id.source_unit() == self.source_unit
            && self.carrier_return.is_none()
            && (self.borrow_return.is_none() || self.string_entry_source().is_some())
            && self.typed.expression_falls_through(id) == Some(false)
            && self.owned.call_may_dispatch(id) == Some(false)
            && self.typed.call(id).is_some_and(|descriptor| {
                descriptor.borrow_return().is_some()
                    && descriptor.receiver().is_none()
                    && matches!(
                        descriptor.target(),
                        UnitCallTarget::Declaration(_) | UnitCallTarget::Symbol(_)
                    )
            })
            && self
                .source_plan
                .call_site(self.source_token, id)
                .is_some_and(|site| site.dispatch_key().is_none())
    }

    /// The lexical span of this function or lambda thunk.
    pub(in crate::ssa) fn scope_span(&self) -> Option<Span> {
        match self.function_item {
            Some(item) => self
                .parsed
                .ast()
                .items()
                .get(item)
                .ok()
                .map(|node| node.span()),
            None => Some(self.span),
        }
    }

    /// The concrete identity of a type read from the (template) typed facts; the identity
    /// itself for a non-generic function.
    pub(in crate::ssa) fn concrete(&self, ty: UnitTypeId) -> Option<UnitTypeId> {
        super::unit_plan::resolve_concrete_type(
            self.typed,
            ty,
            self.substitutions,
            self.static_self,
            self.span,
        )
        .ok()
    }

    /// A source-qualified use already narrowed by frontend flow after this control.
    fn borrowed_narrowing_used_after(&self, symbol: UnitSymbolId, control: Span) -> bool {
        self.narrowing_used_after(symbol, control, |kind| {
            matches!(
                kind,
                UnitTypeKind::Builtin(BuiltinType::String)
                    | UnitTypeKind::Intrinsic {
                        constructor: lang_frontend::type_checking::IntrinsicTypeConstructor::Rc,
                        ..
                    }
            )
        })
    }

    fn rc_narrowing_used_after(&self, symbol: UnitSymbolId, control: Span) -> bool {
        self.narrowing_used_after(symbol, control, |kind| {
            matches!(
                kind,
                UnitTypeKind::Intrinsic {
                    constructor: lang_frontend::type_checking::IntrinsicTypeConstructor::Rc,
                    ..
                }
            )
        })
    }

    fn narrowing_used_after(
        &self,
        symbol: UnitSymbolId,
        control: Span,
        accepts: impl Fn(&UnitTypeKind) -> bool,
    ) -> bool {
        self.typed.non_null_uses().iter().any(|fact| {
            let use_id = fact.expression();
            fact.symbol() == symbol
                && use_id.source_unit() == self.source_unit
                && self
                    .concrete(fact.narrowed_type())
                    .and_then(|inner| self.typed.types().get(inner))
                    .is_some_and(&accepts)
                && self
                    .parsed
                    .ast()
                    .expressions()
                    .get(use_id.expression())
                    .is_ok_and(|use_node| use_node.span().start() >= control.end())
        })
    }

    /// The active proof may be consumed only for the frontend's exact whole-root move.
    fn narrowed_string_delivery(
        &self,
        call: UnitExpressionId,
        argument: UnitExpressionId,
        parameter: UnitTypeId,
    ) -> Option<UnitSymbolId> {
        use lang_frontend::ownership_checking::{
            UnitCallArgumentOwnershipKind, UnitValueDeliveryKind,
        };

        if call.source_unit() != self.source_unit
            || argument.source_unit() != self.source_unit
            || self.typed.types().get(parameter)
                != Some(&UnitTypeKind::Builtin(BuiltinType::String))
            || self.typed.nullable_when_use(argument).is_some()
        {
            return None;
        }
        let expressions = self.parsed.ast().expressions();
        let span = expressions.get(argument.expression()).ok()?.span();
        let root =
            crate::ssa::borrow_result_support::ungroup(self.parsed, argument.expression(), span)
                .ok()?;
        let node = expressions.get(root).ok()?;
        if !matches!(node.payload(), Expression::Name) {
            return None;
        }
        let symbol = *self
            .references
            .get(&(node.span().start(), node.span().end()))?;
        let proof = self
            .typed
            .non_null_use(UnitExpressionId::new(self.source_unit, root))?;
        if proof.symbol() != symbol
            || self.concrete(proof.narrowed_type()) != Some(parameter)
            || self.typed.symbol_type(symbol) != Some(proof.declared_type())
            || self
                .concrete(proof.declared_type())
                .is_none_or(|ty| !self.is_nullable_string(ty))
        {
            return None;
        }
        let mut contracts = self
            .owned
            .call_argument_contracts_for(call)
            .filter(|contract| contract.argument() == argument);
        let contract = contracts.next()?;
        if contracts.next().is_some()
            || contract.kind() != UnitCallArgumentOwnershipKind::Value
            || contract.category() != ExpressionCategory::Place
            || self.concrete(contract.parameter_type()) != Some(parameter)
            || contract.crosses_thread()
        {
            return None;
        }
        let mut deliveries = self
            .owned
            .value_deliveries()
            .iter()
            .filter(|delivery| delivery.call() == call && delivery.argument() == argument);
        let delivery = deliveries.next()?;
        (deliveries.next().is_none()
            && delivery.kind() == UnitValueDeliveryKind::Move
            && delivery.span() == span
            && delivery.parameter_span() == contract.parameter_span()
            && delivery
                .place()
                .is_some_and(|place| place.is_root() && place.root() == symbol))
        .then_some(symbol)
    }

    fn string_borrow_adaptation(&self, argument: UnitExpressionId, parameter: UnitTypeId) -> bool {
        let Some(UnitTypeKind::Nullable(inner)) = self.typed.types().get(parameter) else {
            return false;
        };
        matches!(
            self.typed.types().get(*inner),
            Some(UnitTypeKind::Builtin(
                lang_frontend::type_checking::BuiltinType::String
            ))
        ) && self
            .typed
            .expression_type(argument)
            .and_then(|ty| self.concrete(ty))
            == Some(*inner)
    }

    /// The selected call lends either the named root or a borrow binding's proven origin.
    fn string_nullable_place_borrow(
        &self,
        call: UnitExpressionId,
        argument: UnitExpressionId,
        symbol: UnitSymbolId,
        parameter: UnitTypeId,
    ) -> bool {
        self.string_borrow_adaptation(argument, parameter)
            && self.typed.expression_category(argument) == Some(ExpressionCategory::Place)
            && self.owned.loans().iter().any(|loan| {
                loan.call() == call
                    && loan.argument() == argument
                    && loan.kind() == LoanKind::Shared
                    && (matches!(loan.target(), UnitLoanTarget::Place(place)
                        if place.is_root() && place.root() == symbol)
                        || self
                            .owned
                            .borrow_results()
                            .bindings()
                            .iter()
                            .any(|binding| {
                                binding.binding() == symbol && binding.origin() == loan.target()
                            }))
            })
    }

    /// Qualifies the shared field loan and the complete temporary that the call must clean up.
    fn temporary_field_argument(
        &self,
        call: UnitExpressionId,
        operand: ExpressionId,
        parameter: UnitTypeId,
    ) -> Option<(ExpressionId, bool)> {
        if call.source_unit() != self.source_unit {
            return None;
        }
        let nodes = self.parsed.ast().expressions();
        let argument = UnitExpressionId::new(self.source_unit, operand);
        let mut field = operand;
        let parent = 'projection: loop {
            while let Expression::Group { expression } = nodes.get(field).ok()?.payload() {
                field = *expression;
            }
            let id = UnitExpressionId::new(self.source_unit, field);
            let projection = self.typed.aggregate_projection(id)?;
            let UnitAggregateProjectionReceiver::Expression(mut receiver) = projection.receiver()
            else {
                return None;
            };
            if projection.expression() != id
                || projection.kind() != UnitAggregateProjectionKind::Field
                || receiver.source_unit() != self.source_unit
            {
                return None;
            }
            let receiver_ty = self.concrete(self.typed.expression_type(receiver)?)?;
            let UnitTypeKind::Nominal { declaration, .. } = self.typed.types().get(receiver_ty)?
            else {
                return None;
            };
            let kind = self
                .typed
                .signatures()
                .declaration(*declaration)?
                .nominal()?
                .kind();
            if !matches!(kind, NominalKind::Class | NominalKind::ValueClass) {
                return None;
            }
            loop {
                if self.typed.expression_category(receiver) == Some(ExpressionCategory::Temporary) {
                    break 'projection receiver;
                }
                let Expression::Group { expression } =
                    nodes.get(receiver.expression()).ok()?.payload()
                else {
                    break;
                };
                receiver = UnitExpressionId::new(self.source_unit, *expression);
            }
            field = receiver.expression();
        };
        let loan = self.owned.loans().iter().find(|loan| {
            loan.call() == call && loan.argument() == argument && loan.kind() == LoanKind::Shared
        })?;
        let UnitLoanTarget::Temporary(target) = loan.target() else {
            return None;
        };
        let actual = self.concrete(self.typed.expression_type(argument)?)?;
        let copied = actual != parameter;
        if copied
            && (*target != argument
                || self.typed.copyability(actual) != Copyability::Copyable
                || !matches!(self.typed.types().get(parameter), Some(UnitTypeKind::Nullable(inner)) if *inner == actual))
        {
            return None;
        }
        if !copied && *target != parent {
            return None;
        }
        // A completed prefix still evaluates the parent. An Abort path has no drop fact.
        if self.owned.call_may_dispatch(call) == Some(false)
            && self.owned.call_argument_completed(argument)
        {
            return Some((parent.expression(), copied));
        }
        let call_span = nodes.get(call.expression()).ok()?.span();
        let operand_span = nodes.get(operand).ok()?.span();
        self.owned
            .drops()
            .iter()
            .any(|drop| {
                drop.target() == UnitDropTarget::Temporary(parent)
                    && match drop.point() {
                        UnitDropPoint::CallReturn(id) => id == call,
                        UnitDropPoint::ControlTransfer(id) => {
                            id.source_unit() == self.source_unit
                                && nodes.get(id.expression()).is_ok_and(|node| {
                                    let span = node.span();
                                    operand_span.end() <= span.start()
                                        && span.end() <= call_span.end()
                                })
                        }
                        _ => false,
                    }
            })
            .then_some((parent.expression(), copied))
    }
}

mod route;
pub(in crate::ssa) use build::first_borrowed_rebind::owned_nested_loop::OwnedNestedSite;
#[cfg(test)]
pub(crate) use route::with_per_family_lowering;
pub(in crate::ssa) use route::{CallableRoute, route};

impl RefineInputs<'_> {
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

/// Intern the source types and the SSA-only storage for conditionally formed Rc owners.
pub(in crate::ssa) fn prepare_types(
    inputs: &RefineInputs<'_>,
    types: &mut super::unit_lower::type_lower::UnitTypeLowering,
    module: &mut super::model::Module,
) -> Result<(), LoweringError> {
    for ty in subset::type_demands(inputs) {
        types.intern(module, inputs.typed, ty, inputs.span)?;
    }
    for id in inputs.conditional_temporary_ids() {
        // A nested callable's generic arguments may not be bound in the current instance.
        let Some(ty) = inputs
            .typed
            .expression_type(id)
            .and_then(|ty| inputs.concrete(ty))
        else {
            continue;
        };
        let owner = types.intern(module, inputs.typed, ty, inputs.span)?;
        module.add_nullable_handle_type(owner).map_err(|_| {
            super::lowering_support::error(
                super::lowering_support::LoweringErrorKind::InvalidModel,
                inputs.span,
            )
        })?;
    }
    Ok(())
}

/// The unit's interned type identities, filled in after [`prepare_types`].
pub(in crate::ssa) struct RefineTypes<'t> {
    pub(in crate::ssa) type_ids: &'t BTreeMap<UnitTypeId, SsaTypeId>,
    /// Class owner type to its payload aggregate.
    pub(in crate::ssa) heap_payloads: &'t BTreeMap<SsaTypeId, SsaTypeId>,
    /// (owner type, field symbol) to payload field index; enum roots index case payloads.
    pub(in crate::ssa) field_indices: &'t BTreeMap<(UnitTypeId, UnitSymbolId), usize>,
    /// (tagged union type, case value or type symbol) to (variant, payload aggregate).
    pub(in crate::ssa) enum_payloads: &'t BTreeMap<(SsaTypeId, UnitSymbolId), (usize, SsaTypeId)>,
    /// Registered `$map.result.tX` aggregate types mapped to their payload SSA types.
    pub(in crate::ssa) map_results: &'t BTreeMap<SsaTypeId, SsaTypeId>,
    /// Registered nullable map handle types mapped to their inner `MapContainer` SSA types.
    pub(in crate::ssa) nullable_maps: &'t BTreeMap<SsaTypeId, SsaTypeId>,
    /// Frozen module SSA type table.
    pub(in crate::ssa) ssa_types: &'t [super::model::SsaTypeKind],
    pub(in crate::ssa) scoped_owner_type: Option<SsaTypeId>,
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
    #[cfg(feature = "d10-catalog-experiment")]
    crate::ssa::d10_project_audit::identity_return::expect(inputs);
    #[cfg(feature = "d10-catalog-experiment")]
    crate::ssa::d10_project_audit::forward_consumption::expect(inputs);
    #[cfg(feature = "d10-catalog-experiment")]
    crate::ssa::d10_project_audit::binding_consumption::expect(inputs);
    #[cfg(feature = "d10-catalog-experiment")]
    crate::ssa::d10_project_audit::loop_consumption::expect(inputs, types);
    #[cfg(feature = "d10-catalog-experiment")]
    crate::ssa::d10_project_audit::fresh_loop_consumption::expect(inputs, types);
    #[cfg(feature = "d10-catalog-experiment")]
    crate::ssa::d10_project_audit::arm_loop_consumption::expect(inputs, types);
    #[cfg(feature = "d10-catalog-experiment")]
    crate::ssa::d10_project_audit::arm_loop_tail_consumption::expect(inputs, types);
    #[cfg(feature = "d10-catalog-experiment")]
    crate::ssa::d10_project_audit::arm_loop_counter_consumption::expect(inputs, types);
    #[cfg(feature = "d10-catalog-experiment")]
    crate::ssa::d10_project_audit::arm_loop_counter_break_consumption::expect(inputs, types);
    #[cfg(feature = "d10-catalog-experiment")]
    crate::ssa::d10_project_audit::aux_binding_consumption::expect(inputs, types);
    #[cfg(feature = "d10-catalog-experiment")]
    crate::ssa::d10_project_audit::distinct_aux_consumption::expect(inputs, types);
    #[cfg(feature = "d10-catalog-experiment")]
    crate::ssa::d10_project_audit::later_aux_consumption::expect(inputs, types);
    #[cfg(feature = "d10-catalog-experiment")]
    crate::ssa::d10_project_audit::interleaved_aux_consumption::expect(inputs, types);
    let pending_owned_formal = if let Some(key) = inputs.source_plan.source(inputs.source_token)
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
    #[cfg(test)]
    two_receiver_plan_test_support::record(function.id(), &body);
    emit::emit(&body, function, entry, parameters, inputs.span)?;
    #[cfg(feature = "d10-catalog-experiment")]
    if let Some(receipt) = identity_return::certify(inputs, function, types) {
        crate::ssa::d10_project_audit::identity_return::record(receipt);
    }
    #[cfg(all(test, feature = "d10-catalog-experiment"))]
    identity_return::test_record(inputs, function, types);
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
type OwnerCallWitness = (
    lang_frontend::type_checking::UnitExpressionId,
    crate::ssa::model::FunctionId,
    Vec<usize>,
    Option<usize>,
);
#[cfg(test)]
thread_local! {
    static OWNER_CALLS: std::cell::RefCell<Option<Vec<OwnerCallWitness>>> = const { std::cell::RefCell::new(None) };
}
#[cfg(test)]
pub(crate) fn observe_owner_calls<T>(lower: impl FnOnce() -> T) -> (T, Vec<OwnerCallWitness>) {
    OWNER_CALLS.with(|events| *events.borrow_mut() = Some(Vec::new()));
    let result = lower();
    let events = OWNER_CALLS.with(|events| events.borrow_mut().take().unwrap_or_default());
    (result, events)
}
#[cfg(test)]
fn record_owner_call(
    call: lang_frontend::type_checking::UnitExpressionId,
    callee: crate::ssa::model::FunctionId,
    arguments: &[body::Slot],
    receipt: Option<usize>,
) {
    OWNER_CALLS.with(|events| {
        if let Some(events) = events.borrow_mut().as_mut() {
            events.push((
                call,
                callee,
                arguments.iter().map(|s| s.0).collect(),
                receipt,
            ));
        }
    });
}

#[cfg(test)]
type OwnerReturnWitness = (
    lang_frontend::type_checking::UnitExpressionId,
    Option<usize>,
    Option<usize>,
);
#[cfg(test)]
thread_local! {
    static OWNER_RETURNS: std::cell::RefCell<Option<Vec<OwnerReturnWitness>>> = const { std::cell::RefCell::new(None) };
}
#[cfg(test)]
pub(crate) fn observe_owner_returns<T>(lower: impl FnOnce() -> T) -> (T, Vec<OwnerReturnWitness>) {
    OWNER_RETURNS.with(|events| *events.borrow_mut() = Some(Vec::new()));
    let result = lower();
    let events = OWNER_RETURNS.with(|events| events.borrow_mut().take().unwrap_or_default());
    (result, events)
}
#[cfg(test)]
fn record_owner_return(
    expression: lang_frontend::type_checking::UnitExpressionId,
    payload: Option<usize>,
    receipt: Option<usize>,
) {
    OWNER_RETURNS.with(|events| {
        if let Some(events) = events.borrow_mut().as_mut() {
            events.push((expression, payload, receipt));
        }
    });
}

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

#[cfg(feature = "d10-catalog-experiment")]
pub(crate) mod entry_borrow_receipt;
#[cfg(feature = "d10-catalog-experiment")]
pub(crate) mod entry_lifecycle;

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

/// The worker already passed exact source admission, the real worklist, and
/// physical declaration. Bind its affine Value by identity without putting the
/// carrier into the normal source type map. Use the existing Refine builder
/// and emitter for the actual body, invocation, and all frontend drop facts.
pub(in crate::ssa) fn lower_scoped_worker(
    inputs: &RefineInputs<'_>,
    function: &mut Function,
    entry: BlockId,
    parameters: &[EntityId],
    types: &RefineTypes<'_>,
    receipt: &crate::ssa::unit_plan::scoped_owned::Worker,
) -> Result<(), LoweringError> {
    let refused = || {
        crate::ssa::lowering_support::error(
            crate::ssa::lowering_support::LoweringErrorKind::UnsupportedNode,
            inputs.span,
        )
    };
    let primary = receipt.argument_ordinal(0).ok_or_else(refused)?;
    let Some(parameter @ EntityId::Value(_)) = parameters.get(primary) else {
        return Err(refused());
    };
    let Some(EntityType::Value(physical)) = function.entity(*parameter).map(|entity| entity.ty)
    else {
        return Err(refused());
    };
    let Some(source) = inputs.source_plan.source(inputs.source_token) else {
        return Err(refused());
    };
    let call_shape_matches = match (receipt.owners(), receipt.invariant_provider, receipt.rhs) {
        (1, None, None) => {
            inputs.modes.as_slice() == [ParameterMode::Value] && parameters.len() == 1
        }
        (1, None, Some(rhs)) => {
            primary == 1
                && rhs.control.source_unit() == inputs.source_unit
                && inputs.parameters.first() == Some(&rhs.list)
                && inputs.modes.as_slice()
                    == [
                        ParameterMode::Value,
                        ParameterMode::Value,
                        ParameterMode::Borrow,
                    ]
                && matches!(
                    parameters,
                    [EntityId::Value(_), EntityId::Value(_), EntityId::Loan(_)]
                )
        }
        (1, Some(provider), None) => {
            provider.source_unit() == inputs.source_unit
                && inputs.modes.as_slice() == [ParameterMode::Value, ParameterMode::Borrow]
                && matches!(parameters, [EntityId::Value(_), EntityId::Loan(_)])
        }
        (2, Some(provider), None) => {
            provider.source_unit() == inputs.source_unit
                && inputs.modes.as_slice()
                    == [
                        ParameterMode::Value,
                        ParameterMode::Value,
                        ParameterMode::Borrow,
                    ]
                && matches!(
                    parameters,
                    [EntityId::Value(_), EntityId::Value(_), EntityId::Loan(_)]
                )
        }
        _ => false,
    };
    if inputs.source_plan.scoped_worker(source) != Some(receipt)
        || inputs.function_ids.get(source) != Some(&function.id())
        || !call_shape_matches
        || inputs.receiver.is_some()
        || inputs.borrow_return.is_some()
        || inputs.carrier_return.is_some()
        || inputs.function_item.is_none_or(|item| {
            inputs
                .owned
                .requires_named_owned_body(lang_frontend::type_checking::UnitItemId::new(
                    inputs.source_unit,
                    item,
                ))
        })
        || function
            .block(entry)
            .is_none_or(|block| block.parameters.as_slice() != parameters)
        || types.ssa_types.get(physical.index())
            != Some(&super::model::SsaTypeKind::ScopedOwningCallable)
    {
        return Err(refused());
    }
    let mut owned_formals = [(receipt.formal, physical); 2];
    for (ordinal, binding) in owned_formals.iter_mut().take(receipt.owners()).enumerate() {
        let index = receipt.argument_ordinal(ordinal).ok_or_else(refused)?;
        let actual = parameters.get(index).ok_or_else(refused)?;
        let formal = receipt.at(ordinal).ok_or_else(refused)?;
        if inputs.parameters.get(index) != Some(&formal.formal)
            || function.entity(*actual).map(|entity| entity.ty) != Some(EntityType::Value(physical))
        {
            return Err(refused());
        }
        *binding = (formal.formal, physical);
    }
    let refined = if let Some(nested) = receipt.nested {
        scoped_nested::build(
            inputs, function, parameters, types, receipt, nested, physical,
        )?
    } else {
        build::build(
            inputs,
            parameters,
            types,
            None,
            &owned_formals[..receipt.owners()],
            receipt.rhs.map(|rhs| (receipt.formal, rhs)),
        )?
    };
    emit::emit(&refined, function, entry, parameters, inputs.span)?;
    let mut invokes = function.instructions.iter().filter(|inst| {
        matches!(
            inst.operation,
            super::model::Operation::CallableInvoke { .. }
        )
    });
    for ordinal in 0..receipt.owners() {
        let index = receipt.argument_ordinal(ordinal).ok_or_else(refused)?;
        let actual = parameters.get(index).ok_or_else(refused)?;
        let formal = receipt.at(ordinal).ok_or_else(refused)?;
        let invocation = inputs
            .parsed
            .ast()
            .expressions()
            .get(formal.invoke.expression())
            .map_err(|_| refused())?;
        if formal.invoke.source_unit() != inputs.source_unit
            || !invokes.next().is_some_and(|inst| inst.origin.span() == invocation.span()
                && matches!(inst.operation, super::model::Operation::CallableInvoke { callable, .. }
                    if function.entity(EntityId::Value(callable)).is_some_and(|entity|
                        entity.ty == EntityType::Value(physical))
                    && (receipt.invariant_provider.is_some()
                        || receipt.rhs.is_some()
                        || EntityId::Value(callable) == *actual)))
        {
            return Err(refused());
        }
    }
    if invokes.next().is_some() {
        return Err(refused());
    }
    #[cfg(test)]
    ROUTED.with(|routed| {
        if let Some(routed) = routed.borrow_mut().as_mut() {
            routed.push(function.name.clone());
        }
    });
    Ok(())
}

impl RefineInputs<'_> {
    /// Shared admission and actual packing predicate. Neither the source function
    /// type nor a concrete layout alone permits an arbitrary owning call.
    pub(in crate::ssa) fn scoped_owned_delivery(
        &self,
        call: &lang_frontend::type_checking::UnitCallDescriptor,
        argument: lang_frontend::type_checking::UnitExpressionId,
        ordinal: usize,
    ) -> Option<(UnitSymbolId, SsaTypeId)> {
        use crate::ssa::lowering_support::callable_instances::CallableKey;
        use crate::ssa::unit_plan::UnitFunctionInstanceKey;
        use lang_frontend::ownership_checking::UnitCallableOrigin;
        use lang_frontend::type_checking::{BuiltinType, UnitTypeKind};
        let site = call.expression();
        let receipt = self
            .source_plan
            .scoped_site(self.source_token, site)?
            .at(ordinal)?;
        if receipt.delivery.argument != argument || receipt.delivery.ordinal != ordinal {
            return None;
        }
        let lang_frontend::type_checking::UnitCallTarget::Declaration(target) = call.target()
        else {
            return None;
        };
        let key = UnitFunctionInstanceKey::for_entry(target);
        let route = self.source_plan.call_site(self.source_token, site)?;
        let mapping = call.arguments().get(ordinal)?;
        let expected = mapping.parameter_type();
        if route.dispatch_key() != Some(&key)
            || !route.delegation().is_empty()
            || !self.function_ids.contains_key(&key)
            || call.receiver().is_some()
            || call.aborts()
            || call.borrow_return().is_some()
            || site.source_unit() != self.source_unit
            || argument.source_unit() != self.source_unit
            || (
                mapping.argument_index(),
                mapping.parameter_index(),
                mapping.mode(),
            ) != (ordinal, ordinal, ParameterMode::Value)
            || self.typed.expression_type(argument) != Some(expected)
            || self.typed.types().get(call.return_type())
                != Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
            || !matches!(self.typed.types().get(expected),
                Some(UnitTypeKind::Function { move_only: true, parameters, return_type }) if parameters.is_empty()
                && self.typed.types().get(*return_type) == Some(&UnitTypeKind::Builtin(BuiltinType::Unit)))
            || self.owned.call_may_dispatch(site) != Some(true)
            || !self.owned.call_argument_completed(argument)
            || self.typed.expression_falls_through(argument) != Some(true)
        {
            return None;
        }
        let Some(CallableKey::Lambda {
            owner,
            expression: formation,
        }) = self.source_plan.callable(receipt.token)
        else {
            return None;
        };
        if *owner != self.source_token
            || formation.source_unit() != self.source_unit
            || *formation != receipt.delivery.formation
            || self.owned.callable_origin(argument)?.origin()
                != UnitCallableOrigin::Lambda(*formation)
        {
            return None;
        }
        let callable = self.callables.get(formation)?.callable;
        Some((receipt.delivery.moved, callable))
    }
}
