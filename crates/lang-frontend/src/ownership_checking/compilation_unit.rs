//! SPEC-0198 compilation-unit 所有权产物、身份门禁与 body-local call 数据流。
pub(super) mod loop_no_carry;
pub use loop_no_carry::{UnitLoopBranchNoCarryFact, UnitLoopNoCarryFact};
mod loan_bounded_forward_regions;
pub use loan_bounded_forward_regions::{
    UnitBoundedBorrowContinuation, UnitBoundedBorrowContinuationRegion,
    UnitBoundedBorrowForwardPath, UnitBoundedBorrowForwardRegion,
    UnitBoundedBorrowMultiContinuationRegion, UnitBoundedBorrowMultiJoin,
    UnitBoundedBorrowSharedTail, UnitBoundedBorrowTailOrigin,
};
mod box_shared_argument;
mod indexed_borrow_preparation;
pub use box_shared_argument::UnitBoxSharedArgumentFact;
pub use indexed_borrow_preparation::IndexedBorrowPreparation;
mod drop_point;
pub use drop_point::{
    UnitConditionalReceiverDropFact, UnitDropFact, UnitDropPoint, UnitDropTarget,
};

mod loan_region_validation;
mod loan_regions;
pub use loan_regions::{UnitDirectCallLoanRegion, UnitLoanRegionFamily};
mod loan_auxiliary_binding_region_validation;
mod loan_auxiliary_binding_regions;
mod loan_binding_region_validation;
mod loan_binding_regions;
pub use loan_auxiliary_binding_regions::UnitBorrowAuxiliaryBindingRegion;
mod loan_branch_forward_regions;
mod loan_nested_forward_lineage;
mod loan_nested_forward_regions;
pub use loan_nested_forward_lineage::{UnitLoanNestedForwardEdge, UnitLoanNestedForwardLineage};
pub use loan_nested_forward_regions::{
    UnitBorrowNestedForwardCascadeContinuation, UnitBorrowNestedForwardContinuation,
    UnitBorrowNestedForwardFlagLayout, UnitBorrowNestedForwardRegion,
    UnitBorrowNestedForwardTopology,
};
mod loan_child_region_validation;
mod loan_child_regions;
mod loan_forward_regions;
pub use loan_binding_regions::UnitBorrowBindingRegion;
pub use loan_branch_forward_regions::{
    UnitBorrowBranchForwardPath, UnitBorrowBranchForwardRegion, UnitBorrowBranchForwardTopology,
};
pub use loan_child_regions::UnitBorrowChildRegion;
pub use loan_forward_regions::UnitBorrowForwardRegion;
mod loan_binding_dependency_drop;
pub use loan_binding_dependency_drop::UnitLoanBindingDependencyDrop;
mod loan_binding_child_actions;
pub use loan_binding_child_actions::{
    UnitLoanBindingChildCommit, UnitLoanBindingChildRetirement, UnitLoanBindingChildUseReturn,
};
mod loan_binding_actions;
pub use loan_binding_actions::{UnitLoanBindingSourceRetirement, UnitLoanBindingUseReturn};
mod loan_actions;
mod loan_auxiliary_retirement;
mod loan_auxiliary_sequence_regions;
mod loan_binding_use_sets;
mod loan_loop_invariant;
pub use loan_loop_invariant::UnitLoanLoopInvariantLineage;
mod loan_multi_binding_regions;
pub use loan_multi_binding_regions::{
    UnitBorrowMultiBindingRegion, UnitMultiBindingAuxiliaryUse, UnitMultiBindingSourceState,
};
mod loan_interleaved_auxiliary_regions;
pub use loan_binding_use_sets::{
    UnitBindingUseReturn, UnitLoanBindingUseSet, UnitLoanBindingUseSetRetirement,
};
pub use loan_interleaved_auxiliary_regions::{
    UnitAuxiliarySourceState, UnitBorrowInterleavedAuxiliaryRegion, UnitLoanInterleavedAuxiliaryUse,
};
mod loan_distinct_auxiliary_binding_region_validation;
mod loan_distinct_auxiliary_binding_regions;
mod loan_later_auxiliary_binding_region_validation;
mod loan_later_auxiliary_binding_regions;
pub use loan_actions::{
    UnitLoanAction, UnitLoanActionCoverage, UnitLoanActionId, UnitLoanActionObservation,
    UnitLoanConsumerRetirement, UnitLoanForwardBranch, UnitLoanForwardHandoff,
};
pub use loan_auxiliary_retirement::{
    UnitLoanAuxiliaryRetirement, UnitLoanDistinctAuxiliaryRetirement,
};
pub use loan_auxiliary_sequence_regions::{
    UnitBorrowAuxiliarySequenceRegion, UnitLoanAuxiliarySequenceUse,
};
pub use loan_distinct_auxiliary_binding_regions::UnitBorrowDistinctAuxiliaryBindingRegion;
pub use loan_later_auxiliary_binding_regions::UnitBorrowLaterAuxiliaryBindingRegion;

mod loan;
pub use loan::{
    ReturnBorrowRetirement, UnitBorrowBindingTransportFact, UnitBorrowCallHandoffFact,
    UnitBorrowCallPrefixEndFact, UnitBorrowCallTransportFact, UnitBorrowForwardTransportFact,
    UnitDirectCallLoanEndFact, UnitExclusiveCallPrefixEndFact, UnitLoanFact, UnitLoanTarget,
};

mod analysis;
pub use dataflow::drop_planner::direct_replacement::Receipt as UnitDirectSharedDeclaration;
mod rotation_declaration;
pub use rotation_declaration::{
    UnitRotationBody, UnitRotationDeclaration, UnitRotationDeclarationView,
};
mod binding;
mod map_callback_choice;
pub use map_callback_choice::UnitMapCallbackChoice;
mod callback_prefix_cleanup;
mod capture;
mod common_backing_cleanup;
mod computed_callee_cleanup;
mod conditional_alias_cleanup;
mod conditional_owner;
pub use conditional_owner::{
    UnitConditionalOwnerEdge, UnitConditionalOwnerState, UnitConditionalOwners,
};
mod retained_alias_cleanup;
mod retained_map_choice;
pub use retained_alias_cleanup::{UnitRetainedAliasFirstCall, UnitRetainedConditionalAliasCleanup};
pub use retained_map_choice::{
    UnitRetainedMapChoiceReceipt, UnitRetainedMapHolder, UnitRetainedMapRoot, UnitRetainedMapSite,
};
mod previous_pick_cleanup;
pub use previous_pick_cleanup::{UnitPreviousChoiceCleanup, UnitPreviousPickCleanup};
mod constant;
#[cfg(test)]
mod constants_tests;
mod construction;
pub(super) mod contracts;
mod guarded_capture_layout;
mod named_callable_cleanup;
mod replacement_choice_cleanup;
pub use callback_prefix_cleanup::{UnitCallbackCleanup, UnitCallbackTerminal};
pub use common_backing_cleanup::UnitCommonBackingCleanup;
pub use computed_callee_cleanup::{UnitComputedCalleeArm, UnitComputedCalleeCleanup};
pub use conditional_alias_cleanup::{
    UnitConditionalAliasCleanup, UnitNestedCallableCleanup, UnitOwnedConditionalAliasCleanup,
};
pub use dataflow::drop_planner::UnitThinOwnedDelivery;
pub use dataflow::drop_planner::pending_owned_abort::UnitPendingOwnedCallable;
pub use named_callable_cleanup::{UnitNamedCallableArm, UnitNamedCallableCleanup};
pub use replacement_choice_cleanup::UnitReplacementChoiceCleanup;
mod iteration;
mod iteration_validation;
mod map_iteration;
mod map_iteration_validation;
mod primitive_accessors;
mod product;
pub use guarded_capture_layout::UnitGuardedCaptureLayout;
pub use map_iteration::*;
#[cfg(test)]
mod iteration_validation_tests;
pub use iteration::*;
mod paired_range_retirement;
pub use paired_range_retirement::PairedRangeRetirement;
mod same_backing_range_retirement;
pub use same_backing_range_retirement::Receipt as SameBackingRangeRetirement;
mod dataflow;
pub use dataflow::borrow_binding::indexed_lexical::UnitIndexedLexicalBorrow;
#[doc(hidden)]
pub use dataflow::drop_planner::{
    nullable_lexical_resource::PreparedNullableLexicalResource, when_resource::PreparedWhenResource,
};
mod prepared_loop_resource;
pub use prepared_loop_resource::PreparedLoopResource;
mod prepared_partial_resource;
use prepared_partial_resource::PreparedResourceReinit;
#[cfg(feature = "e2-two-source-test-support")]
#[doc(hidden)]
pub use prepared_partial_resource::factory::with_private_factory_pair;
#[doc(hidden)]
pub use prepared_partial_resource::{
    PreparedGuardedComplementaryResource, PreparedGuardedThirdSibling, PreparedPartialResource,
    PreparedResourceColumn,
};
mod finite_route;
pub use dataflow::AlternativeOwnedTerminalPlan;
pub use dataflow::drop_planner::finite_selected_loop_plan::{
    Plan as UnitSelectedOwnedLoop, Role as UnitSelectedOwnedLoopRole,
};
mod field_replace;
#[cfg(test)]
mod formed_tests;
#[cfg(test)]
mod materialization_tests;
mod non_null_assertion;
mod nullable_when;
pub use nullable_when::*;
mod owner_transport;
mod owner_transport_validation;
mod ownership_primitive;
pub use owner_transport::*;
#[cfg(test)]
mod owner_transport_tests;
#[cfg(test)]
mod pending_temporary_tests;
mod receiver;

mod place;
pub use place::UnitOwnershipPlace;

pub use binding::UnitOwnershipBindingDescriptor;
pub use capture::{UnitClosureCaptureDescriptor, UnitClosureCaptureSource, UnitClosureDescriptor};
pub use constant::{
    CompilationUnitConstantOwnership, ConstEnabledOwnedUnit, UnitConstantMaterializationPlan,
    UnitShortCircuitPlan, UnitShortCircuitRhs,
    check_compilation_unit_constant_conditional_ownership,
    check_compilation_unit_constant_ownership,
};
pub use construction::{
    UnitConstructionDeliveryEffect, UnitConstructionOwnershipPlan,
    UnitConstructionRootDropObligation,
};
pub use non_null_assertion::UnitNonNullAssertionOwnershipPlan;
pub use receiver::{
    UnitCallReceiverOwnershipContract, UnitConditionalReceiverDeliveryFact,
    UnitDelegationOwnershipPlan, UnitReceiverCallPrefixEndFact, UnitReceiverCallReturnEndFact,
    UnitReceiverOwnershipFact, UnitReceiverOwnershipKind, UnitReceiverOwnershipTarget,
};

#[cfg(test)]
use crate::{
    name_resolution::{SourceUnitInput, ValidatedCompilationUnitNames},
    source::SourceMap,
    type_checking::TypeEnvironment,
};
use std::sync::Arc;

use crate::{
    diagnostic::{Diagnostic, Severity},
    name_resolution::{DeclarationId, UnitSymbolId},
    source::Span,
    type_checking::{
        CompilationUnitTypes, ExpressionCategory, UnitExpressionId, UnitItemId, UnitStatementId,
        UnitTypeId, ValidatedCompilationUnitTypes,
    },
};

use super::{
    LoanKind, OwnershipBindingKind, OwnershipCheckingError, OwnershipDeferredReason,
    RcOwnershipEffectKind, Transferability, UnitStringCloneLoanEndFact, UnitStringOwnershipEffect,
};

/// typed call argument 在 ownership 阶段采用的规范契约。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnitCallArgumentOwnershipKind {
    /// 向 Value 参数交付 owned copy 或 move；具体效果由后续数据流决定。
    Value,
    /// 要求后续 body-local checker 在同步调用期间建立 shared loan。
    SharedLoan,
    /// 要求后续 body-local checker 在同步调用期间建立 exclusive loan。
    ExclusiveLoan,
}

/// 一个 source-qualified call argument 的 ownership 输入契约。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnitCallArgumentOwnershipContract {
    call: UnitExpressionId,
    argument: UnitExpressionId,
    parameter_index: usize,
    parameter_type: UnitTypeId,
    category: ExpressionCategory,
    kind: UnitCallArgumentOwnershipKind,
    crosses_thread: bool,
    argument_span: Span,
    call_span: Span,
    parameter_span: Option<Span>,
    loan_begin_span: Span,
}

impl UnitCallArgumentOwnershipContract {
    /// 返回所属 call expression。
    #[must_use]
    pub const fn call(self) -> UnitExpressionId {
        self.call
    }

    /// 返回源码实参 expression。
    #[must_use]
    pub const fn argument(self) -> UnitExpressionId {
        self.argument
    }

    /// 返回声明顺序参数下标。
    #[must_use]
    pub const fn parameter_index(self) -> usize {
        self.parameter_index
    }

    /// 返回 callable 实例化后的参数类型。
    #[must_use]
    pub const fn parameter_type(self) -> UnitTypeId {
        self.parameter_type
    }

    /// 返回类型阶段确认的 place/temporary 类别。
    #[must_use]
    pub const fn category(self) -> ExpressionCategory {
        self.category
    }

    /// 返回 Value/shared-loan/exclusive-loan 契约。
    #[must_use]
    pub const fn kind(self) -> UnitCallArgumentOwnershipKind {
        self.kind
    }

    /// 返回参数是否由 compiler-bound effect 跨线程交付。
    #[must_use]
    pub const fn crosses_thread(self) -> bool {
        self.crosses_thread
    }

    /// 返回实参值表达式范围。
    #[must_use]
    pub const fn argument_span(self) -> Span {
        self.argument_span
    }

    /// 返回同步 call 的完整表达式范围。
    #[must_use]
    pub const fn call_span(self) -> Span {
        self.call_span
    }

    /// 返回源码 callable 参数声明范围；external/function-value target 没有源码参数范围。
    #[must_use]
    pub const fn parameter_span(self) -> Option<Span> {
        self.parameter_span
    }

    /// 返回 loan 的真实起点；Inout 使用调用点 `&`，其余使用 operand。
    #[must_use]
    pub const fn loan_begin_span(self) -> Span {
        self.loan_begin_span
    }
}

/// 向 Value 参数交付值时的实际所有权效果。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnitValueDeliveryKind {
    /// `Copyable` place 按值复制，源仍可用。
    Copy,
    /// MoveOnly owned place 被移动，源随后不可用。
    Move,
    /// 本次求值产生的 temporary 被直接交付。
    Temporary,
}

/// Value delivery 的可追溯来源。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UnitValueDeliverySource {
    /// 名称、字段或具名容器 element place。
    Place(UnitOwnershipPlace),
    /// 直接产生值的 temporary。
    Temporary(UnitExpressionId),
    /// 由 owner 支撑、但本身不是可移动 place 的 payload/element projection。
    BorrowedProjection {
        /// 保持投影值存活的 owner expression。
        owner: UnitExpressionId,
    },
    /// 当前 callable 的整个 `this` receiver。
    This(DeclarationId),
}

/// 一个已经由 body-local 数据流确认的 Value argument delivery。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnitValueDeliveryFact {
    call: UnitExpressionId,
    argument: UnitExpressionId,
    source: UnitValueDeliverySource,
    kind: UnitValueDeliveryKind,
    span: Span,
    parameter_span: Option<Span>,
}

/// 一个 source-qualified intrinsic `Rc<T>` ownership effect。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnitRcOwnershipEffect {
    expression: UnitExpressionId,
    receiver: UnitExpressionId,
    payload_type: UnitTypeId,
    kind: RcOwnershipEffectKind,
}

impl UnitRcOwnershipEffect {
    pub(super) const fn new(
        expression: UnitExpressionId,
        receiver: UnitExpressionId,
        payload_type: UnitTypeId,
        kind: RcOwnershipEffectKind,
    ) -> Self {
        Self {
            expression,
            receiver,
            payload_type,
            kind,
        }
    }

    /// 返回产生结果的 source-qualified expression。
    #[must_use]
    pub const fn expression(self) -> UnitExpressionId {
        self.expression
    }

    /// 返回被读取但不消费的 shared-owner receiver。
    #[must_use]
    pub const fn receiver(self) -> UnitExpressionId {
        self.receiver
    }

    /// 返回 control block payload 的 unit-global 类型。
    #[must_use]
    pub const fn payload_type(self) -> UnitTypeId {
        self.payload_type
    }

    /// 返回 retain 或 payload borrow effect。
    #[must_use]
    pub const fn kind(self) -> RcOwnershipEffectKind {
        self.kind
    }
}

impl UnitValueDeliveryFact {
    pub(super) const fn new(
        call: UnitExpressionId,
        argument: UnitExpressionId,
        source: UnitValueDeliverySource,
        kind: UnitValueDeliveryKind,
        span: Span,
        parameter_span: Option<Span>,
    ) -> Self {
        Self {
            call,
            argument,
            source,
            kind,
            span,
            parameter_span,
        }
    }

    /// 返回所属 call。
    #[must_use]
    pub const fn call(&self) -> UnitExpressionId {
        self.call
    }

    /// 返回源码实参。
    #[must_use]
    pub const fn argument(&self) -> UnitExpressionId {
        self.argument
    }

    /// 返回 place；temporary/borrowed projection 为 `None`。
    #[must_use]
    pub const fn place(&self) -> Option<&UnitOwnershipPlace> {
        match &self.source {
            UnitValueDeliverySource::Place(place) => Some(place),
            UnitValueDeliverySource::Temporary(_)
            | UnitValueDeliverySource::BorrowedProjection { .. }
            | UnitValueDeliverySource::This(_) => None,
        }
    }

    /// 返回完整 delivery source。
    #[must_use]
    pub const fn source(&self) -> &UnitValueDeliverySource {
        &self.source
    }

    /// 返回 copy/move/temporary 效果。
    #[must_use]
    pub const fn kind(&self) -> UnitValueDeliveryKind {
        self.kind
    }

    /// 返回交付操作数的源码范围。
    #[must_use]
    pub const fn span(&self) -> Span {
        self.span
    }

    /// 返回被选择源码参数的声明位置。
    #[must_use]
    pub const fn parameter_span(&self) -> Option<Span> {
        self.parameter_span
    }
}

/// unit ownership 仍无法发布完整 drop plan 的显式 recovery 边界。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnitOwnershipDeferredFact {
    expression: UnitExpressionId,
    reason: OwnershipDeferredReason,
}

impl UnitOwnershipDeferredFact {
    pub(super) const fn new(expression: UnitExpressionId, reason: OwnershipDeferredReason) -> Self {
        Self { expression, reason }
    }

    /// 返回被延后的 source-qualified expression。
    #[must_use]
    pub const fn expression(self) -> UnitExpressionId {
        self.expression
    }

    /// 返回未封闭的所有权类别。
    #[must_use]
    pub const fn reason(self) -> OwnershipDeferredReason {
        self.reason
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct UnitOwnershipProvenance {
    typed_analysis_owner: Arc<()>,
    analysis_owner: Arc<()>,
    requires_constant_capability: bool,
    typed_basic_is_valid: bool,
    typed_const_is_valid: bool,
}

/// SPEC-0198 的 recovery compilation-unit ownership product。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompilationUnitOwnership {
    when_observation: Option<Box<PreparedWhenResource>>,
    nullable_lexical_resource: Option<Box<PreparedNullableLexicalResource>>,
    prepared_partial_resources:
        std::collections::BTreeMap<UnitExpressionId, PreparedPartialResource>,
    prepared_loop_resources: std::collections::BTreeMap<UnitExpressionId, PreparedLoopResource>,
    indexed_copy_reads: std::collections::BTreeMap<UnitExpressionId, UnitSymbolId>,
    pub(super) indexed_lexical_borrows:
        std::collections::BTreeMap<crate::type_checking::UnitItemId, UnitIndexedLexicalBorrow>,
    pub(super) nullable_owned_loop: Option<SealedNullableLoop>,
    pub(super) scoped_nested:
        Option<Arc<dataflow::drop_planner::nested_shared::ScopedNestedCallableReceipt>>,
    pub(super) conditional_break: Option<Arc<dataflow::conditional_break::SealedConditionalBreak>>,
    named_direct: Option<Box<dataflow::drop_planner::direct_replacement::Receipt>>,
    held_rotation: Option<dataflow::rotation_candidate::Ready>,
    // Only validated source-qualified, exclusively routed finite plans.
    pub(super) selected_owned_loops:
        std::collections::BTreeMap<UnitStatementId, UnitSelectedOwnedLoop>,
    pub(super) alternative_terminals:
        std::collections::BTreeMap<UnitStatementId, Box<[AlternativeOwnedTerminalPlan; 2]>>,
    pub(super) mixed_owned_breaks: std::collections::BTreeMap<
        crate::type_checking::UnitStatementId,
        crate::ownership_checking::UnitMixedOwnedBreak,
    >,
    pub(super) mixed_owned_wrappers:
        std::collections::BTreeMap<UnitStatementId, super::UnitMixedOwnedWrapper>,
    pub(super) comma_when: std::collections::BTreeMap<UnitStatementId, super::UnitCommaWhenCleanup>,
    pub(super) retained_aliases: retained_alias_cleanup::RetainedAliases,
    retained_map_choice: Option<Box<UnitRetainedMapChoiceReceipt>>,
    pub(super) conditional_alias_views:
        std::collections::BTreeMap<UnitExpressionId, UnitStatementId>,
    pub(super) previous_choice_wrappers:
        std::collections::BTreeMap<UnitExpressionId, UnitStatementId>,
    pub(super) previous_pick_cleanups:
        std::collections::BTreeMap<UnitStatementId, UnitPreviousPickCleanup>,
    pub(super) owned_conditional_alias_cleanups:
        std::collections::BTreeMap<UnitStatementId, UnitOwnedConditionalAliasCleanup>,
    pub(super) common_backing_cleanups:
        std::collections::BTreeMap<UnitStatementId, UnitCommonBackingCleanup>,
    pub(super) replacement_choice_cleanups:
        std::collections::BTreeMap<UnitStatementId, UnitReplacementChoiceCleanup>,
    pub(super) nested_callable_cleanups:
        std::collections::BTreeMap<UnitStatementId, UnitNestedCallableCleanup>,
    pub(super) conditional_alias_cleanups:
        std::collections::BTreeMap<UnitStatementId, UnitConditionalAliasCleanup>,
    pub(super) thin_owned_deliveries:
        std::collections::BTreeMap<UnitExpressionId, UnitThinOwnedDelivery>,
    pub(super) pending_owned_aborts:
        std::collections::BTreeMap<UnitExpressionId, UnitPendingOwnedCallable>,
    pub(super) map_callback_choices:
        std::collections::BTreeMap<UnitExpressionId, UnitMapCallbackChoice>,
    pub(super) callback_cleanups: std::collections::BTreeMap<UnitExpressionId, UnitCallbackCleanup>,
    pub(super) named_callable_cleanups:
        std::collections::BTreeMap<UnitExpressionId, UnitNamedCallableCleanup>,
    pub(super) computed_callee_cleanups:
        std::collections::BTreeMap<UnitExpressionId, UnitComputedCalleeCleanup>,
    pub(super) vpl01: std::collections::BTreeMap<UnitExpressionId, Option<UnitVpl01Receipt>>,
    pub(super) vpl01_by_function: std::collections::BTreeMap<UnitItemId, Option<UnitExpressionId>>,
    pub(super) guarded_capture_layouts:
        std::collections::BTreeMap<UnitExpressionId, UnitGuardedCaptureLayout>,
    no_carry: loop_no_carry::CompletedNoCarry,
    pub(super) callable_provenance: super::callable_provenance::UnitCallableFacts,
    pub(super) borrow_results: super::borrow_result::UnitBorrowResults,
    indexed_borrow_preparation: Option<IndexedBorrowPreparation>,
    checked_indexed_local: Option<indexed_borrow_preparation::CheckedIndexedLocalPair>,
    pub(super) nested_ranges:
        std::collections::BTreeMap<crate::name_resolution::UnitSymbolId, NestedRangeBinding>,
    pub(super) borrow_return_origins:
        Vec<super::BorrowReturnOriginFact<UnitExpressionId, UnitLoanTarget>>,
    iteration_conditional_scopes: Vec<(UnitConditionalReceiverDropFact, Vec<UnitStatementId>)>,
    iteration_owner_scopes: Vec<(
        UnitStatementId,
        crate::ownership_checking::UnitDropTarget,
        bool,
    )>,
    iteration_loan_ends: Vec<(UnitDropPoint, UnitIterationCleanupAction)>,
    iterations: Vec<UnitIterationOwnershipPlan>,
    map_iterations: Vec<UnitMapIterationOwnershipPlan>,
    map_iteration_templates: Vec<UnitMapIterationOwnershipPlan>,
    map_iteration_inputs: Vec<crate::type_checking::UnitMapIterationDescriptor>,
    iteration_templates: Vec<UnitIterationOwnershipPlan>,
    iteration_required_exits: Vec<(
        crate::type_checking::UnitStatementId,
        UnitIterationExitKind,
        UnitDropPoint,
    )>,
    short_circuits: Option<Vec<constant::UnitShortCircuitPlan>>,
    constant_materializations: Option<Vec<constant::UnitConstantMaterializationPlan>>,
    non_null_assertions: Vec<UnitNonNullAssertionOwnershipPlan>,
    nullable_whens: Vec<UnitNullableWhenOwnershipPlan>,
    ownership_primitives: Vec<super::UnitOwnershipPrimitiveOwnershipPlan>,
    field_replacements: Vec<super::UnitFieldReplaceOwnershipPlan>,
    field_replacement_types:
        std::collections::BTreeMap<UnitExpressionId, field_replace::FieldReplacementType>,
    provenance: UnitOwnershipProvenance,
    diagnostics: Vec<Diagnostic>,
    bindings: Vec<UnitOwnershipBindingDescriptor>,
    formed_owned_locals: Vec<UnitSymbolId>,
    call_argument_contracts: Vec<UnitCallArgumentOwnershipContract>,
    call_receiver_contracts: Vec<UnitCallReceiverOwnershipContract>,
    receiver_facts: Vec<UnitReceiverOwnershipFact>,
    conditional_receiver_deliveries: Vec<UnitConditionalReceiverDeliveryFact>,
    delegations: Vec<UnitDelegationOwnershipPlan>,
    owner_observations: Vec<UnitOwnerObservation>,
    receiver_call_prefix_ends: Vec<UnitReceiverCallPrefixEndFact>,
    receiver_call_return_ends: Vec<UnitReceiverCallReturnEndFact>,
    exclusive_call_prefix_ends: Vec<UnitExclusiveCallPrefixEndFact>,
    loan_action_observations: Vec<UnitLoanActionObservation>,
    direct_call_loan_ends: Vec<UnitDirectCallLoanEndFact>,
    class_result_argument_unwinds: Vec<UnitDirectCallLoanEndFact>,
    singleton_temporary_argument_unwinds: Vec<UnitDirectCallLoanEndFact>,
    borrow_call_handoffs: Vec<UnitBorrowCallHandoffFact>,
    borrow_call_transports: Vec<UnitBorrowCallTransportFact>,
    conditional_range_custody: Vec<ConditionalRangeCustody>,
    paired_range_retirements: Vec<PairedRangeRetirement>,
    same_backing_ranges: Vec<SameBackingRangeRetirement>,
    return_borrow_retirements: Vec<loan::ReturnBorrowRetirement>,
    borrow_binding_transports: Vec<UnitBorrowBindingTransportFact>,
    borrow_forward_transports: Vec<UnitBorrowForwardTransportFact>,
    borrow_call_prefix_ends: Vec<UnitBorrowCallPrefixEndFact>,
    loans: Vec<UnitLoanFact>,
    box_shared_arguments:
        std::collections::BTreeMap<UnitExpressionId, Option<UnitBoxSharedArgumentFact>>,
    value_deliveries: Vec<UnitValueDeliveryFact>,
    rc_effects: Vec<UnitRcOwnershipEffect>,
    string_effects: Vec<UnitStringOwnershipEffect>,
    string_clone_loan_ends: Vec<UnitStringCloneLoanEndFact>,
    construction_plans: Vec<UnitConstructionOwnershipPlan>,
    drops: Vec<UnitDropFact>,
    named_drop_targets: std::collections::BTreeSet<UnitSymbolId>,
    conditional_receiver_drops: Vec<UnitConditionalReceiverDropFact>,
    conditional_owners: UnitConditionalOwners,
    captures: Vec<UnitClosureCaptureDescriptor>,
    closures: Vec<UnitClosureDescriptor>,
    transferabilities: Vec<Transferability>,
    deferred: Vec<UnitOwnershipDeferredFact>,
}

/// 不可伪造的无错误、drop plan 完整的 compilation-unit ownership product。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ValidatedCompilationUnitOwnership(CompilationUnitOwnership);

impl ValidatedCompilationUnitOwnership {
    /// Qualified exact nested Range binding authority from the validated Unit.
    pub fn nested_range_binding(
        &self,
        binding: crate::name_resolution::UnitSymbolId,
    ) -> Option<&NestedRangeBinding> {
        self.0.nested_ranges.get(&binding)
    }

    /// 返回 recovery product 的只读视图。
    #[must_use]
    pub const fn ownership(&self) -> &CompilationUnitOwnership {
        &self.0
    }

    /// 解包 recovery product。
    #[must_use]
    pub fn into_ownership(self) -> CompilationUnitOwnership {
        self.0
    }
}

pub(crate) use analysis::check_compilation_unit_ownership_recovering;
pub(super) use analysis::check_with_mixed_loop_capture;
pub use analysis::{
    check_compilation_unit_conditional_ownership, check_compilation_unit_ownership,
};
pub use dataflow::ConditionalRangeCustody;
mod nested_range_binding;
#[doc(hidden)]
pub use dataflow::drop_planner::nullable_recurrence::SealedNullableLoop;
pub use nested_range_binding::NestedRangeBinding;

#[cfg(feature = "loan-observation-test-support")]
pub(super) mod loan_observation_test_support;
#[cfg(feature = "loan-observation-test-support")]
pub use dataflow::borrow_binding::indexed_lexical_probe::{
    Brx04PrivateProjection, with_brx04_private_lowering_facts, with_brx04_private_projection,
};

#[cfg(feature = "loan-observation-test-support")]
#[doc(hidden)]
pub use dataflow::drop_planner::receiver_loan_end::mbc02_private::{
    Mbc02Observation, Mbc02Site, observe_mbc02_private,
};
#[doc(hidden)]
pub use dataflow::drop_planner::receiver_loan_end::vpl01_private::{UnitVpl01Receipt, Vpl01Site};
#[cfg(feature = "loan-observation-test-support")]
#[doc(hidden)]
pub use dataflow::drop_planner::receiver_loan_end::vpl01_private::{
    Vpl01Observation, observe_vpl01_private,
};
#[cfg(feature = "loan-observation-test-support")]
pub use dataflow::drop_planner::with_1498_private_lexical_facts;
#[cfg(feature = "loan-observation-test-support")]
pub use dataflow::drop_planner::{
    Row03EdgeObservation, Row03Observation, Row03Site, observe_row03_private,
};

pub use dataflow::conditional_break::ConditionalBreakInputs;

#[doc(hidden)]
pub use dataflow::drop_planner::nested_shared::ScopedNestedCallableReceipt;
