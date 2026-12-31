//! Read-only closure and call facts feeding local ownership dataflow.
use super::{
    Transferability, UnitCallArgumentOwnershipContract, UnitCallReceiverOwnershipContract,
    UnitClosureCaptureDescriptor, UnitClosureDescriptor,
};

pub(in crate::ownership_checking::compilation_unit) struct ClosureInputs<'a> {
    pub(super) captures: &'a [UnitClosureCaptureDescriptor],
    pub(super) closures: &'a [UnitClosureDescriptor],
    pub(super) transferabilities: &'a [Transferability],
    pub(super) named_direct: bool,
    pub(super) conditional_slots: bool,
    pub(super) mixed_loop: Option<&'a crate::ownership_checking::mixed_loop_cleanup::Capture>,
    pub(super) indexed_local_probe: bool,
    pub(super) publish_checked_indexed_local: bool,
    pub(super) factory_pair: Option<[crate::source::SourceId; 2]>,
    pub(super) rotation: Option<super::rotation_candidate::Request>,

    pub(super) nullable_recurrence: Option<&'a super::drop_planner::nullable_recurrence::Request>,
    pub(super) marker_reader: Option<super::drop_planner::nested_shared::Request>,
}

pub(in crate::ownership_checking::compilation_unit) struct CallInputs<'a> {
    pub(super) arguments: &'a [UnitCallArgumentOwnershipContract],
    pub(super) receivers: &'a [UnitCallReceiverOwnershipContract],
}

impl<'a> CallInputs<'a> {
    pub(in crate::ownership_checking::compilation_unit) const fn new(
        arguments: &'a [UnitCallArgumentOwnershipContract],
        receivers: &'a [UnitCallReceiverOwnershipContract],
    ) -> Self {
        Self {
            arguments,
            receivers,
        }
    }
}

impl<'a> ClosureInputs<'a> {
    pub(in crate::ownership_checking::compilation_unit) const fn new(
        captures: &'a [UnitClosureCaptureDescriptor],
        closures: &'a [UnitClosureDescriptor],
        transferabilities: &'a [Transferability],
    ) -> Self {
        Self {
            captures,
            closures,
            transferabilities,
            rotation: None,
            named_direct: false,
            conditional_slots: false,
            mixed_loop: None,
            indexed_local_probe: false,
            publish_checked_indexed_local: false,
            factory_pair: None,

            nullable_recurrence: None,
            marker_reader: None,
        }
    }
}

impl<'a> ClosureInputs<'a> {
    pub(in crate::ownership_checking::compilation_unit) const fn with_factory_pair(
        mut self,
        pair: Option<[crate::source::SourceId; 2]>,
    ) -> Self {
        self.factory_pair = pair;
        self
    }

    pub(in crate::ownership_checking::compilation_unit) const fn with_mixed_loop(
        mut self,
        capture: Option<&'a crate::ownership_checking::mixed_loop_cleanup::Capture>,
    ) -> Self {
        self.mixed_loop = capture;
        self
    }

    pub(in crate::ownership_checking::compilation_unit) const fn with_indexed_local_probe(
        mut self,
        enable: bool,
    ) -> Self {
        self.indexed_local_probe = enable;
        self
    }

    pub(in crate::ownership_checking::compilation_unit) const fn with_indexed_local_publication(
        mut self,
        enabled: bool,
    ) -> Self {
        self.indexed_local_probe |= enabled;
        self.publish_checked_indexed_local = enabled;
        self
    }

    pub(in crate::ownership_checking::compilation_unit) const fn with_named_direct(
        mut self,
        enable: bool,
    ) -> Self {
        self.named_direct = enable;
        self
    }

    pub(in crate::ownership_checking::compilation_unit) const fn with_conditional_slots(
        mut self,
        enable: bool,
    ) -> Self {
        self.conditional_slots = enable;
        self
    }

    pub(in crate::ownership_checking::compilation_unit) const fn with_rotation(
        mut self,
        request: Option<super::rotation_candidate::Request>,
    ) -> Self {
        self.rotation = request;
        self
    }
}

#[derive(Clone, Copy)]
pub(super) struct Codes {
    pub(super) use_after_move: super::DiagnosticCode,
    pub(super) partial_move: super::DiagnosticCode,
    pub(super) borrowed_move: super::DiagnosticCode,
    pub(super) loan_conflict: super::DiagnosticCode,
    pub(super) immutable_inout: super::DiagnosticCode,
    pub(super) container_element_move: super::DiagnosticCode,
    pub(super) borrowed_closure_escape: super::DiagnosticCode,
    pub(super) illegal_owned_capture: super::DiagnosticCode,
    pub(super) non_transferable_delivery: super::DiagnosticCode,
}

impl ClosureInputs<'_> {
    pub(in crate::ownership_checking::compilation_unit) fn with_marker_reader(
        mut self,
        request: Option<super::drop_planner::nested_shared::Request>,
    ) -> Self {
        self.marker_reader = request;
        self
    }
}

impl<'a> ClosureInputs<'a> {
    pub(in crate::ownership_checking::compilation_unit) fn with_nullable_recurrence(
        mut self,
        request: Option<&'a super::drop_planner::nullable_recurrence::Request>,
    ) -> Self {
        self.nullable_recurrence = request;
        self
    }
}
