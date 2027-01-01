//! Phase 3 变量所有权状态与 use-after-move 检查。
#![allow(unexpected_cfgs)]

mod borrow_last_use;
mod borrow_last_use_kernel;
#[cfg(kani)]
mod borrow_last_use_kernel_kani;
#[cfg(test)]
mod borrow_last_use_kernel_tests;
mod borrow_result;
mod callable_provenance;
#[cfg(test)]
mod capture;
mod capture_rules;
mod capture_rules_kernel;
#[cfg(kani)]
mod capture_rules_kernel_kani;
mod checked_file;
#[cfg(test)]
mod checker;
mod cleanup_condition;
#[cfg(any(test, kani))]
mod cleanup_condition_kernel;
#[cfg(kani)]
mod cleanup_condition_kernel_kani;
#[cfg(test)]
mod cleanup_condition_kernel_tests;
mod compilation_unit;
/// 所有权内核 `lang-frontend-kernel` 的投影：把已通过名称与类型检查的函数投影为内核输入
/// （ADR-0048，SPEC-0960）。只读阶段产物，不改变前端判定。
pub mod kernel_projection;

pub use compilation_unit::{
    IndexedBorrowPreparation, PreparedGuardedComplementaryResource, PreparedGuardedThirdSibling,
    PreparedLoopResource, PreparedNullableLexicalResource, PreparedPartialResource,
    PreparedResourceColumn, PreparedWhenResource, UnitBoxSharedArgumentFact,
    UnitDirectSharedDeclaration,
};
mod const_handoff;
mod constant;
mod construction;
mod element_index;
mod element_index_kernel;
#[cfg(kani)]
mod element_index_kernel_kani;
#[cfg(test)]
mod element_index_kernel_tests;
mod error;
mod handoff;
mod handoff_kernel;
#[cfg(kani)]
mod handoff_kernel_kani;
#[cfg(test)]
mod handoff_kernel_tests;
mod iteration;
mod iteration_source;
mod loan_conflict_kernel;
#[cfg(kani)]
mod loan_conflict_kernel_kani;
#[cfg(test)]
mod loan_conflict_kernel_tests;
mod loop_no_carry;
mod loop_no_carry_kernel;
#[cfg(kani)]
mod loop_no_carry_kernel_kani;
#[cfg(test)]
mod loop_no_carry_kernel_tests;
mod map_iteration;
mod map_iteration_validation;
mod place_overlap_kernel;
#[cfg(kani)]
mod place_overlap_kernel_kani;
#[cfg(test)]
mod place_overlap_kernel_tests;
pub use iteration_source::IterationSource;
pub use map_iteration::{
    MapIterationComponent, MapIterationLoan, MapIterationOwnershipPlan, MapIterationSourceAccess,
};
mod model;
mod named_numeric_loan;
mod non_null_assertion;
mod nullable_when;
pub use named_numeric_loan::{
    NamedNumericLoanCallee, NamedNumericLoanResult, named_numeric_loan_callee,
    named_numeric_loan_caller, named_numeric_loan_result,
};
mod ownership_primitive;
mod range_producer;
pub(crate) use compilation_unit::check_compilation_unit_ownership_recovering;
mod rc;
mod string;

#[cfg(test)]
use crate::{
    name_resolution::NameResolution, parser::ParsedFile, source::SourceMap,
    type_checking::TypedFile,
};

pub use borrow_result::{
    BorrowBindingEndFact, BorrowBindingFact, BorrowBindingStorage, BorrowCallUseFact,
    BorrowReadFact, BorrowRebindFact, BorrowResultFacts, BorrowReturnOriginFact, BorrowSourceLoan,
    NamedRangeLoopTransfer, RangeReturnOriginFact, RangeUseFact, RangeUseSite,
};
pub use callable_provenance::{
    CallableOrigin, CallableOriginFact, PointerCallableReturnOrigin, PointerCallableReturnSummary,
    UnitCallableOrigin, UnitCallableOriginFact, UnitClosureCallableReturnSummary,
    UnitInterpolationEvaluation, UnitPointerCallableReturnOrigin, UnitPointerCallableReturnSummary,
};
pub use cleanup_condition::{
    CleanupCaptureEdge, CleanupCaptureInput, CleanupCaptureSlot, CleanupCaptureSlotId,
    CleanupCaptureValue, CleanupCondition, CleanupConditionId, CleanupConditions,
    CleanupInstanceAddress, CleanupInstanceAddressId, CleanupOwnerInput, CleanupOwnerSnapshot,
    CleanupOwnerValue, CleanupOwnerValueId, CleanupSelection, CleanupSelector, CleanupSelectorCopy,
    CleanupSelectorId, CleanupSelectorSource,
};
pub use compilation_unit::PairedRangeRetirement;
pub use compilation_unit::loop_no_carry::{
    UnitLoopBreakBranchNoCarryFact, UnitLoopBreakPrefixFact, UnitLoopCounterBranchNoCarryFact,
    UnitLoopCounterBreakBranchNoCarryFact, UnitLoopNoCarryExitKind, UnitLoopPrefixCounterBreakFact,
};
#[cfg(feature = "e2-two-source-test-support")]
#[doc(hidden)]
pub use compilation_unit::with_private_factory_pair;
pub use compilation_unit::{
    CompilationUnitConstantOwnership, CompilationUnitOwnership, ConstEnabledOwnedUnit,
    ReturnBorrowRetirement, UnitAuxiliarySourceState, UnitBindingUseReturn,
    UnitBorrowAuxiliaryBindingRegion, UnitBorrowAuxiliarySequenceRegion, UnitBorrowBindingRegion,
    UnitBorrowBindingTransportFact, UnitBorrowBranchForwardPath, UnitBorrowBranchForwardRegion,
    UnitBorrowBranchForwardTopology, UnitBorrowCallHandoffFact, UnitBorrowCallPrefixEndFact,
    UnitBorrowCallTransportFact, UnitBorrowChildRegion, UnitBorrowDistinctAuxiliaryBindingRegion,
    UnitBorrowForwardRegion, UnitBorrowForwardTransportFact, UnitBorrowInterleavedAuxiliaryRegion,
    UnitBorrowLaterAuxiliaryBindingRegion, UnitBorrowMultiBindingRegion,
    UnitBorrowNestedForwardCascadeContinuation, UnitBorrowNestedForwardContinuation,
    UnitBorrowNestedForwardFlagLayout, UnitBorrowNestedForwardRegion,
    UnitBorrowNestedForwardTopology, UnitBoundedBorrowContinuation,
    UnitBoundedBorrowContinuationRegion, UnitBoundedBorrowForwardPath,
    UnitBoundedBorrowForwardRegion, UnitBoundedBorrowMultiContinuationRegion,
    UnitBoundedBorrowMultiJoin, UnitBoundedBorrowSharedTail, UnitBoundedBorrowTailOrigin,
    UnitCallArgumentOwnershipContract, UnitCallArgumentOwnershipKind, UnitClosureCaptureDescriptor,
    UnitClosureCaptureSource, UnitClosureDescriptor, UnitConditionalReceiverDeliveryFact,
    UnitConditionalReceiverDropFact, UnitConstantMaterializationPlan,
    UnitConstructionDeliveryEffect, UnitConstructionOwnershipPlan,
    UnitConstructionRootDropObligation, UnitDelegationOwnershipPlan, UnitDirectCallLoanEndFact,
    UnitDirectCallLoanRegion, UnitDropFact, UnitDropPoint, UnitDropTarget,
    UnitExclusiveCallPrefixEndFact, UnitIndexedLexicalBorrow, UnitIterationCleanupAction,
    UnitIterationExitKind, UnitIterationExitPlan, UnitIterationOwnershipPlan,
    UnitIterationSourceAccess, UnitLoanAction, UnitLoanActionCoverage, UnitLoanActionId,
    UnitLoanActionObservation, UnitLoanAuxiliaryRetirement, UnitLoanAuxiliarySequenceUse,
    UnitLoanBindingChildCommit, UnitLoanBindingChildRetirement, UnitLoanBindingChildUseReturn,
    UnitLoanBindingDependencyDrop, UnitLoanBindingSourceRetirement, UnitLoanBindingUseReturn,
    UnitLoanBindingUseSet, UnitLoanBindingUseSetRetirement, UnitLoanConsumerRetirement,
    UnitLoanDistinctAuxiliaryRetirement, UnitLoanFact, UnitLoanForwardBranch,
    UnitLoanForwardHandoff, UnitLoanInterleavedAuxiliaryUse, UnitLoanLoopInvariantLineage,
    UnitLoanNestedForwardEdge, UnitLoanNestedForwardLineage, UnitLoanRegionFamily, UnitLoanTarget,
    UnitLoopBranchNoCarryFact, UnitLoopNoCarryFact, UnitMapIterationLoan,
    UnitMapIterationOwnershipPlan, UnitMultiBindingAuxiliaryUse, UnitMultiBindingSourceState,
    UnitNonNullAssertionOwnershipPlan, UnitNullableWhenEntryOwnershipFact,
    UnitNullableWhenOwnershipPlan, UnitNullableWhenUseFact, UnitNullableWhenUseKind,
    UnitOwnerBridgeCounterEntryV1, UnitOwnerBridgeCounterTailV1, UnitOwnerCallable,
    UnitOwnerChildGenerationRuleV1, UnitOwnerChoiceIdV1, UnitOwnerChoiceInputV1, UnitOwnerChoiceV1,
    UnitOwnerClosedLoopBatchV1, UnitOwnerConditionalBreakBackedgeV1,
    UnitOwnerConditionalReturnBackedgeV1, UnitOwnerContinueArmBoundaryV1,
    UnitOwnerContinueBackedgeV1, UnitOwnerControlBridgeEvidenceV1, UnitOwnerControlChainBodiesV1,
    UnitOwnerControlChainBodyV1, UnitOwnerControlChainLeadingV1, UnitOwnerCounterBatchEvidenceV1,
    UnitOwnerCounterTailEvidenceV1, UnitOwnerDefinition, UnitOwnerHeaderSourceV1, UnitOwnerId,
    UnitOwnerInvariantBreakObservationV1, UnitOwnerInvariantLoopObservationV1,
    UnitOwnerInvariantMixedJoinObservationV1, UnitOwnerInvariantNormalJoinObservationV1,
    UnitOwnerInvariantSplitContinueObservationV1, UnitOwnerInvariantSplitExitObservationV1,
    UnitOwnerJumpArmBoundaryV1, UnitOwnerLoopBindingV1, UnitOwnerLoopEdgeV1,
    UnitOwnerLoopObservationV1, UnitOwnerMixedArmBoundaryV1, UnitOwnerMixedBackedgeV1,
    UnitOwnerMultiRootBoundaryV1, UnitOwnerMultiRootNormalTransportV1, UnitOwnerNestedNormalBodyV1,
    UnitOwnerNestedParentBoundaryV1, UnitOwnerNestedResumeWriteV1, UnitOwnerNormalArmBoundaryV1,
    UnitOwnerNormalBackedgeV1, UnitOwnerNormalBindDropV1, UnitOwnerObservation,
    UnitOwnerObservationStatus, UnitOwnerOpenLoopObservationV1, UnitOwnerOpenLoopPrefixV1,
    UnitOwnerOpenLoopReturnV1, UnitOwnerOrigin, UnitOwnerProducerCatalogV1,
    UnitOwnerReplaceBreakCallActionV1, UnitOwnerReplaceBreakCallConsumerV1,
    UnitOwnerReplaceBreakConsumerActionV1, UnitOwnerReplaceBreakConsumerV1,
    UnitOwnerReplaceBreakObservationV1, UnitOwnerReplaceBreakReturnActionV1,
    UnitOwnerReplaceBreakReturnConsumerV1, UnitOwnerReplaceBreakStateV1, UnitOwnerReturnActionV1,
    UnitOwnerReturnEndpointV1, UnitOwnerRootBoundarySlotV1, UnitOwnerRootEdgeV1,
    UnitOwnerRootExitPartitionV1, UnitOwnerRootGenerationRuleV1, UnitOwnerRootReplaceStepV1,
    UnitOwnerScalarEntryV1, UnitOwnerTransportEvent, UnitOwnerUnsupportedReason,
    UnitOwnerValueEventV1, UnitOwnerValueObservationV1, UnitOwnerValueV1,
    UnitOwnershipBindingDescriptor, UnitOwnershipDeferredFact, UnitOwnershipPlace,
    UnitRcOwnershipEffect, UnitReceiverCallPrefixEndFact, UnitReceiverCallReturnEndFact,
    UnitReceiverOwnershipFact, UnitReceiverOwnershipKind, UnitReceiverOwnershipTarget,
    UnitShortCircuitPlan, UnitShortCircuitRhs, UnitValueDeliveryFact, UnitValueDeliveryKind,
    UnitValueDeliverySource, ValidatedCompilationUnitOwnership,
    check_compilation_unit_constant_ownership, check_compilation_unit_ownership,
};
pub use compilation_unit::{
    UnitCallbackCleanup, UnitCallbackTerminal, UnitCommonBackingCleanup, UnitComputedCalleeArm,
    UnitComputedCalleeCleanup, UnitConditionalAliasCleanup, UnitGuardedCaptureLayout,
    UnitMapCallbackChoice, UnitNamedCallableArm, UnitNamedCallableCleanup,
    UnitNestedCallableCleanup, UnitOwnedConditionalAliasCleanup, UnitPreviousChoiceCleanup,
    UnitPreviousPickCleanup, UnitReplacementChoiceCleanup, UnitRetainedAliasFirstCall,
    UnitRetainedConditionalAliasCleanup, UnitRetainedMapChoiceReceipt, UnitRetainedMapHolder,
    UnitRetainedMapRoot, UnitRetainedMapSite,
};
pub use compilation_unit::{
    UnitConditionalOwnerEdge, UnitConditionalOwnerState, UnitConditionalOwners,
    check_compilation_unit_conditional_ownership,
    check_compilation_unit_constant_conditional_ownership,
};
pub use const_handoff::{ConstOwnedCompilationUnitView, const_owned_compilation_unit_view};
pub use constant::{
    ConstantMaterializationKind, ConstantMaterializationPlan, ValidatedConstantMaterializations,
};
pub use construction::{
    ConstructionDeliveryEffect, ConstructionDeliveryKind, ConstructionOwnershipPlan,
    ConstructionRootDropObligation, ConstructionRootKind,
};
pub use error::OwnershipCheckingError;
mod iteration_validation;
pub use handoff::{
    OwnedCompilationUnitView, OwnedCompilationUnitViewError, PreparedLoopResourceRefineView,
    PreparedResourceRefineView, owned_compilation_unit_view, prepared_loop_resource_refine_view,
    prepared_resource_refine_view,
};
pub use iteration::{
    ClosureReleaseLayout, IterationCaptureGraph, IterationCaptureNode, IterationCaptureSource,
    IterationCleanupAction, IterationClosureBinding, IterationClosureFlow,
    IterationClosurePhiBinding, IterationClosurePhiOrigin, IterationClosurePhiSource,
    IterationExitKind, IterationExitPlan, IterationOwnershipPlan, IterationPhiBoundary,
    IterationPhiCaptureSlot, IterationPhiIncoming, IterationPhiIncomingBinding,
    IterationPhiIncomingEnvironment, IterationPhiIncomingKind, IterationPhiIncomingOrigin,
    IterationPhiIncomingSource, IterationPhiIncomingValue, IterationPhiPresenceSource,
    IterationPhiRootSource, IterationPhiSelectorWrite,
};
pub use iteration_validation::{IterationFactError, validate_iteration_facts};
pub use model::{
    ClosureCaptureDescriptor, ClosureCaptureEffect, ClosureCaptureMode, ClosureCaptureSource,
    ClosureDescriptor, DropFact, DropPoint, DropTarget, ElementIndexIdentity, LoanEndFact,
    LoanEndPoint, LoanFact, LoanKind, LoanTarget, OwnershipBindingDescriptor, OwnershipBindingKind,
    OwnershipCheckedFile, OwnershipDeferredFact, OwnershipDeferredReason, OwnershipPlace,
    Transferability,
};
pub use non_null_assertion::{NonNullAssertionOwnershipPlan, NonNullAssertionTransferKind};
pub use nullable_when::{
    NullableWhenBranchFact, NullableWhenBranchOutcome, NullableWhenExtractionFact,
    NullableWhenExtractionKind, NullableWhenOwnershipPlan, NullableWhenProofView,
};
pub use rc::{RcOwnershipEffect, RcOwnershipEffectKind};
pub use string::{StringOwnershipEffect, UnitStringCloneLoanEndFact, UnitStringOwnershipEffect};

/// Historical file-local ownership oracle, never a production stage entry.
#[cfg(test)]
pub(crate) fn check_ownership(
    sources: &SourceMap,
    parsed: &ParsedFile,
    names: &NameResolution,
    typed: &TypedFile,
) -> Result<OwnershipCheckedFile, OwnershipCheckingError> {
    let source_id = parsed.source_id();
    match crate::type_checking::final_admission_kernel::classify_ownership_entry_identity_by(
        names.source_id() == source_id,
        typed.source_id() == source_id,
        || typed.is_compatible_with_names(names),
    ) {
        crate::type_checking::final_admission_kernel::OwnershipEntryIdentity::Valid => {}
        crate::type_checking::final_admission_kernel::OwnershipEntryIdentity::MismatchedNameSource => {
            return Err(OwnershipCheckingError::MismatchedNameSource);
        }
        crate::type_checking::final_admission_kernel::OwnershipEntryIdentity::MismatchedTypedSource => {
            return Err(OwnershipCheckingError::MismatchedTypedSource);
        }
        crate::type_checking::final_admission_kernel::OwnershipEntryIdentity::MismatchedAnalysisIdentity => {
            return Err(OwnershipCheckingError::MismatchedAnalysisIdentity);
        }
    }
    checker::check(sources, parsed, names, typed)
}

pub use ownership_primitive::{
    FieldReplaceOwnershipPlan, OwnershipPrimitiveOwnershipPlan, OwnershipPrimitiveValueTransfer,
    UnitFieldReplaceOwnershipPlan, UnitOwnershipPrimitiveOwnershipPlan,
};

#[cfg(feature = "loan-observation-test-support")]
pub use compilation_unit::loan_observation_test_support::{
    legacy_ownership_eq, with_loan_observation,
};
#[doc(hidden)]
pub use compilation_unit::{AlternativeOwnedTerminalPlan, ConditionalBreakInputs};
#[cfg(feature = "loan-observation-test-support")]
#[doc(hidden)]
pub use compilation_unit::{
    Brx04PrivateProjection, with_brx04_private_lowering_facts, with_brx04_private_projection,
};

#[cfg(feature = "loan-observation-test-support")]
#[doc(hidden)]
pub use compilation_unit::with_1498_private_lexical_facts;
#[cfg(feature = "loan-observation-test-support")]
#[doc(hidden)]
pub use compilation_unit::{Mbc02Observation, Mbc02Site, observe_mbc02_private};
#[cfg(feature = "loan-observation-test-support")]
pub use compilation_unit::{
    Row03EdgeObservation, Row03Observation, Row03Site, observe_row03_private,
};
#[doc(hidden)]
pub use compilation_unit::{UnitVpl01Receipt, Vpl01Site};
#[cfg(feature = "loan-observation-test-support")]
#[doc(hidden)]
pub use compilation_unit::{Vpl01Observation, observe_vpl01_private};

#[cfg(any(test, feature = "loan-observation-test-support"))]
mod research_borrow_frame;
#[cfg(any(test, feature = "loan-observation-test-support"))]
mod research_borrow_zero_loop;
#[cfg(any(test, feature = "loan-observation-test-support"))]
#[doc(hidden)]
pub use research_borrow_frame::{
    BorrowFrameChecker, BorrowFrameConsumerReturn, BorrowFrameObservation, capture_borrow_frames,
};
#[cfg(any(test, feature = "loan-observation-test-support"))]
pub use research_borrow_zero_loop::{
    BorrowZeroBodyFrame, BorrowZeroLoopObservation, capture_borrow_zero_loops,
};

#[cfg(any(test, feature = "loan-observation-test-support"))]
mod research_borrow_loop;
#[cfg(any(test, feature = "loan-observation-test-support"))]
#[doc(hidden)]
pub use research_borrow_loop::{
    BorrowLoopBinding, BorrowLoopConsumerReturn, BorrowLoopEdgeKind, BorrowLoopEdgeObservation,
    BorrowLoopExpression, capture_borrow_loop_edges,
};

#[cfg(any(test, feature = "loan-observation-test-support"))]
mod research_borrow_consumer_body;
#[cfg(any(test, feature = "loan-observation-test-support"))]
pub use research_borrow_consumer_body::{
    BorrowBodyConsumerReturn, BorrowConsumerBodyObservation, capture_borrow_consumer_bodies,
};

/// Opt-in experimental products, not normal lowering authority.
#[cfg(any(feature = "e2-two-source-test-support", feature = "two-source-unit"))]
pub mod two_source_experiment {
    pub use super::compilation_unit::loop_no_carry::two_source_candidate::{
        ArmSourceSpans, CalleeLeaf, CalleeLeafBody, EntryCallDescriptor, EntryDescriptor,
        EntryInitialization, EntryOwnerDescriptor, ExperimentalBinding, ExperimentalUnitHandoff,
        FunctionShell, OwnershipValidationFailure, TwoSourceAnalysisOutcome, TwoSourceCounterFact,
        TwoSourceExperiment, analyze_two_source_experiment, analyze_two_source_outcome,
    };
}

pub use compilation_unit::SameBackingRangeRetirement;

mod lowering_facts;
pub use lowering_facts::UnitLoweringFacts;
mod preflight;
pub use preflight::ContinuingRangePair;
pub use preflight::{ClosedRangeJoinControl, NamedRangeLoopReuseControl, UnitPreflightFacts};
pub use preflight::{DerivedNamedRangeReturn, NamedRangeLoopContinuation};

#[cfg(test)]
mod legacy_map_replacement_tests;

mod mixed_owned_break;
#[doc(hidden)]
pub use compilation_unit::{UnitSelectedOwnedLoop, UnitSelectedOwnedLoopRole};
pub use mixed_owned_break::UnitMixedOwnedBreak;
mod mixed_owned_wrapper;
pub use mixed_owned_wrapper::UnitMixedOwnedWrapper;
mod comma_when_cleanup;
pub use comma_when_cleanup::{UnitCommaWhenCleanup, UnitCommaWhenPath};

#[doc(hidden)]
pub use compilation_unit::{ConditionalRangeCustody, NestedRangeBinding};

pub use compilation_unit::{
    UnitRotationBody, UnitRotationDeclaration, UnitRotationDeclarationView,
};

#[doc(hidden)]
pub use compilation_unit::ScopedNestedCallableReceipt;

#[doc(hidden)]
pub use compilation_unit::SealedNullableLoop;

pub use compilation_unit::{UnitPendingOwnedCallable, UnitThinOwnedDelivery};

mod mixed_loop_cleanup;
pub(crate) use mixed_loop_cleanup::prepare_final_unit;
#[cfg(any(test, feature = "loan-observation-test-support"))]
#[doc(hidden)]
pub use mixed_loop_cleanup::prepare_mixed_loop_cleanup as check_with_mixed_loop_cleanup;
#[doc(hidden)]
pub use mixed_loop_cleanup::{
    MixedLoopCleanupProof, MixedLoopFacts, MixedLoopInvariantOuter, MixedLoopNestedBreak,
    MixedLoopOuterBorrow, MixedLoopPeerBirth, MixedLoopPlan, MixedLoopRetainedCallback,
    MixedLoopSameRoundPeers, MixedLoopTransfer, prepare_mixed_loop_cleanup,
};
