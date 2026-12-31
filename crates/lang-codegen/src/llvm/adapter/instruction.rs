//! Instruction lowering dispatch by operation family.
//!
//! Invariant: the groups below partition every `Operation` variant, and each family module matches
//! exactly its own group. The compiler enforces the partition; the family wildcard exists only to
//! report an internal dispatch violation, never a user-source path.
mod aggregate;
mod call;
mod channel;
mod container;
mod file;
mod heap;
mod net;
mod numeric_conversion;
mod place;
mod scalar;
mod text;
mod thread;

use super::*;

impl<'ctx, 'llvm, 'ssa, 'functions, 'sources>
    FunctionLowerer<'ctx, 'llvm, 'ssa, 'functions, 'sources>
{
    pub(super) fn lower_instruction(
        &mut self,
        instruction: &Instruction,
    ) -> Result<(), LlvmAdapterError> {
        if self.scoped_slots[0].is_some()
            && !matches!(
                instruction.operation,
                Operation::PackScopedOwningCallable { .. }
                    | Operation::DirectCall { receiver: None, .. }
            )
        {
            return Err(unsupported(
                "scoped packs must immediately feed a direct call",
            ));
        }
        #[cfg(test)]
        if matches!(
            instruction.operation,
            Operation::PrivateExclusiveInlineFieldLoan(_)
        ) {
            return self.lower_instruction_place(instruction, Vec::new());
        }
        let results = if matches!(
            instruction.operation,
            Operation::SharedTaggedPayloadLoan { .. }
                | Operation::TaggedPayloadPlace { .. }
                | Operation::SharedHeapPayloadLoan { .. }
                | Operation::HeapPayloadPlace { .. }
                | Operation::SharedPayloadPlace { .. }
                | Operation::SharedPayloadLoan { .. }
                | Operation::FieldPlace { .. }
                | Operation::SharedFieldLoan { .. }
                | Operation::SharedHeapFieldLoan { .. }
                | Operation::ExclusiveHeapFieldLoan { .. }
                | Operation::SharedReborrow { .. }
                | Operation::SharedLoanRebase { .. }
                | Operation::ExclusiveRootReborrow { .. }
                | Operation::CallableViewOf { .. }
                | Operation::SharedReferenceFollow { .. }
                | Operation::ContainerElementPlace { .. }
                | Operation::RangeElementPlace { .. }
                | Operation::RootPlace { .. }
                | Operation::CaptureSlot(_)
                | Operation::BorrowBegin { .. }
                | Operation::RangeConstruct { .. }
                | Operation::RangeCall { .. }
                | Operation::BorrowCall { .. }
                | Operation::MapRequireValue { .. }
                | Operation::MapIterationKeyLoan { .. }
                | Operation::MapIterationValueLoan { .. }
        ) {
            Vec::new()
        } else {
            value_results(instruction)?
        };
        match &instruction.operation {
            Operation::PackScopedOwningCallable { payload } => {
                let [result] = results.as_slice() else {
                    return Err(unsupported("missing scoped pack result"));
                };
                self.lower_scoped_pack(*payload, *result)?;
            }
            Operation::WrapScopedOwningCallable { body } => {
                let [result] = results.as_slice() else {
                    return Err(unsupported("missing verified scoped wrap result"));
                };
                self.lower_scoped_wrap(*body, *result)?;
            }
            Operation::DirectCall {
                receiver: None,
                callee,
                arguments,
            } => {
                if self.scoped_slots[0].is_some() {
                    self.lower_scoped_direct_call(*callee, arguments, &results)?;
                } else if let Some(owner) = self.dependencies.copy_relays.owner(instruction.id) {
                    self.lower_scoped_copy_relay_call(*callee, arguments, &results, owner)?;
                } else {
                    self.lower_instruction_call(instruction, results)?;
                }
            }
            Operation::CallableInvoke { callable, .. } if self.is_scoped_owner(*callable) => {
                self.lower_scoped_worker_use(*callable, false)?;
            }
            Operation::Drop { owner } if self.is_scoped_owner(*owner) => {
                self.lower_scoped_worker_use(*owner, true)?;
            }
            Operation::PrintLiteral { .. }
            | Operation::PrintString { .. }
            | Operation::StdoutWrite { .. }
            | Operation::StderrWrite { .. }
            | Operation::StreamWriteBytes { .. }
            | Operation::StringLiteral { .. }
            | Operation::StringConcat { .. }
            | Operation::StringAppend { .. }
            | Operation::StringFromScalar { .. }
            | Operation::StringClone { .. }
            | Operation::StringCopyBytes { .. }
            | Operation::StringCopySlice { .. }
            | Operation::StringByteLength { .. }
            | Operation::StringByteAt { .. }
            | Operation::Utf8ErrorOffset { .. }
            | Operation::StringEqual { .. }
            | Operation::StructuralEqual(_)
            | Operation::StringCompare { .. } => {
                self.lower_instruction_text(instruction, results)?
            }
            Operation::File(call) => self.lower_instruction_file(*call, &results)?,
            Operation::Net(call) => self.lower_instruction_net(*call, &results)?,
            Operation::Constant(..)
            | Operation::FloatArithmetic { .. }
            | Operation::Binary { .. }
            | Operation::CheckedArithmetic { .. }
            | Operation::IntegerRangeConstruct { .. }
            | Operation::IntegerRangeContains { .. }
            | Operation::IntegerRangeEqual { .. }
            | Operation::IntegerRangeSize { .. }
            | Operation::CheckedIntegerConvert { .. }
            | Operation::IntegerBitwise { .. }
            | Operation::Compare { .. }
            | Operation::BooleanNot { .. }
            | Operation::IntegerNot { .. } => {
                self.lower_instruction_scalar(instruction, results)?
            }
            Operation::DirectCall { .. }
            | Operation::FunctionAddress { .. }
            | Operation::BorrowCall { .. }
            | Operation::RangeConstruct { .. }
            | Operation::RangeCall { .. }
            | Operation::RangeLength { .. }
            | Operation::RangeElementPlace { .. }
            | Operation::RangeEnd { .. }
            | Operation::ClosureConstruct { .. }
            | Operation::CallableInvoke { .. }
            | Operation::CallableViewOf { .. }
            | Operation::CallableInvokeView { .. } => {
                self.lower_instruction_call(instruction, results)?
            }
            Operation::AggregateConstruct { .. }
            | Operation::AggregateProject { .. }
            | Operation::AggregateExplode { .. }
            | Operation::AggregateCopyExplode { .. }
            | Operation::TaggedConstruct { .. }
            | Operation::TaggedPayloadPlace { .. }
            | Operation::TaggedTake { .. }
            | Operation::TaggedDiscriminant { .. }
            | Operation::SharedTaggedPayloadLoan { .. }
            | Operation::BorrowedTaggedDiscriminant { .. } => {
                self.lower_instruction_aggregate(instruction, results)?
            }
            Operation::HeapAllocate { .. }
            | Operation::BoxUnbox { .. }
            | Operation::SharedHeapPayloadLoan { .. }
            | Operation::HeapPayloadPlace { .. }
            | Operation::HeapFieldRead { .. }
            | Operation::HeapFieldReplace { .. }
            | Operation::HeapFieldExchange { .. }
            | Operation::HeapReceiverFieldExchange { .. }
            | Operation::InoutExchange { .. }
            | Operation::InlineFieldReplace { .. }
            | Operation::SharedAllocate { .. }
            | Operation::SharedRetain { .. }
            | Operation::SharedPayloadPlace { .. }
            | Operation::SharedReferenceFollow { .. }
            | Operation::SharedPayloadLoan { .. } => {
                self.lower_instruction_heap(instruction, results)?
            }
            Operation::ThreadSpawn { .. } | Operation::ThreadJoin { .. } => {
                self.lower_instruction_thread(instruction, results)?
            }
            Operation::ChannelOpen { .. }
            | Operation::ChannelSend { .. }
            | Operation::SenderClone { .. }
            | Operation::ChannelReceive { .. } => {
                self.lower_instruction_channel(instruction, results)?
            }
            Operation::ContainerConstruct { .. }
            | Operation::ContainerGenerate { .. }
            | Operation::ContainerGenerateBorrowed { .. }
            | Operation::ContainerLength { .. }
            | Operation::ContainerElementPlace { .. }
            | Operation::ProjectedSwap { .. }
            | Operation::ContainerAppend { .. }
            | Operation::ContainerAppendInout { .. }
            | Operation::ContainerMutateInout { .. }
            | Operation::ContainerClear { .. }
            | Operation::ContainerRemoveAt { .. }
            | Operation::ContainerRemoveFirst { .. }
            | Operation::ContainerRemoveLast { .. }
            | Operation::ContainerInsertAt { .. }
            | Operation::ContainerReplace { .. }
            | Operation::ContainerSwap { .. }
            | Operation::MapIterationFirst { .. }
            | Operation::MapIterationHasNext { .. }
            | Operation::MapIterationNext { .. }
            | Operation::MapIterationKeyLoan { .. }
            | Operation::MapIterationValueLoan { .. }
            | Operation::MapRequireValue { .. }
            | Operation::MapWithValue { .. }
            | Operation::MapConstruct { .. }
            | Operation::MapConsume { .. }
            | Operation::MapSize { .. }
            | Operation::MapContains { .. }
            | Operation::MapGet { .. }
            | Operation::MapResultUnwrap { .. }
            | Operation::MapPut { .. }
            | Operation::MapPutInout { .. }
            | Operation::MapRemove { .. }
            | Operation::MapRemoveInout { .. } => {
                self.lower_instruction_container(instruction, results)?
            }
            Operation::CaptureSlot(slot) => self.lower_capture_slot(instruction, *slot)?,
            #[cfg(test)]
            Operation::PrivateExclusiveInlineFieldLoan(_) => {
                unreachable!("private inline loan dispatched above")
            }
            Operation::FieldPlace { .. }
            | Operation::SharedFieldLoan { .. }
            | Operation::SharedHeapFieldLoan { .. }
            | Operation::ExclusiveHeapFieldLoan { .. }
            | Operation::SharedReborrow { .. }
            | Operation::SharedLoanRebase { .. }
            | Operation::ExclusiveRootReborrow { .. }
            | Operation::NullableWrap { .. }
            | Operation::NullableNull { .. }
            | Operation::NullableIsNull { .. }
            | Operation::NullableLoanIsNull { .. }
            | Operation::NullableTake { .. }
            | Operation::Copy { .. }
            | Operation::Consume { .. }
            | Operation::Drop { .. }
            | Operation::RootPlace { .. }
            | Operation::RootPlaceTake { .. }
            | Operation::RootReplace { .. }
            | Operation::RootSwap { .. }
            | Operation::BorrowBegin { .. }
            | Operation::BorrowEnd { .. }
            | Operation::Read { .. }
            | Operation::Mutate { .. }
            | Operation::LoanMutate { .. }
            | Operation::LoanReplace { .. } => {
                self.lower_instruction_place(instruction, results)?
            }
        }
        Ok(())
    }
}
