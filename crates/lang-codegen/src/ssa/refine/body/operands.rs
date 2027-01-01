//! Slot operands and their lifetime effects.
use super::*;

impl ROp {
    pub(in crate::ssa::refine) fn operands(&self) -> Vec<Slot> {
        match self {
            Self::VplInlineFieldLoan { base, .. } => vec![*base],
            Self::FloatArithmetic { left, right, .. } => {
                std::iter::once(*left).chain(*right).collect()
            }
            Self::Net(call) => call.loans().into_iter().chain(call.values()).collect(),
            Self::File(call) => call.loans().into_iter().chain(call.values()).collect(),
            Self::Constant(_)
            | Self::StringLiteral { .. }
            | Self::NullableNull { .. }
            | Self::ChannelOpen { .. }
            | Self::FunctionAddress { .. }
            | Self::MapConstruct { .. } => Vec::new(),
            Self::PackScopedOwningCallable { payload }
            | Self::WrapScopedOwningCallable {
                body: RScopedOwningBody::Empty { callable: payload },
            }
            | Self::WrapScopedOwningCallable {
                body: RScopedOwningBody::Capture { inner: payload },
            } => vec![*payload],
            Self::CallableViewOf { source }
            | Self::SharedReferenceFollow { source }
            | Self::SharedPayloadLoan { source, .. } => {
                vec![*source]
            }
            Self::ClosureConstruct { captures, .. } => captures.clone(),
            Self::ContainerGenerate {
                length, arguments, ..
            } => std::iter::once(*length)
                .chain(arguments.iter().copied())
                .collect(),
            Self::CallableInvokeView { view, arguments } => std::iter::once(*view)
                .chain(arguments.iter().copied())
                .collect(),
            Self::CallableInvoke {
                callable,
                arguments,
            } => std::iter::once(*callable)
                .chain(arguments.iter().copied())
                .collect(),
            Self::Alias { source: slot }
            | Self::Copy { source: slot }
            | Self::StringFromScalar { scalar: slot }
            | Self::PrintString { value: slot }
            | Self::ReadLoan { loan: slot }
            | Self::RootPlace { owner: slot }
            | Self::BorrowBegin { place: slot, .. }
            | Self::BorrowEnd { loan: slot }
            | Self::Drop { owner: slot }
            | Self::BooleanNot { operand: slot }
            | Self::IntegerNot { operand: slot }
            | Self::CheckedIntegerConvert { operand: slot }
            | Self::StringClone { source: slot }
            | Self::StringCopyBytes { source: slot }
            | Self::Utf8ErrorOffset { source: slot }
            | Self::StringByteLength { source: slot }
            | Self::StdoutWrite { source: slot }
            | Self::StderrWrite { source: slot }
            | Self::StreamWriteBytes { source: slot, .. }
            | Self::NullableWrap { owner: slot, .. }
            | Self::NullableIsNull { owner: slot }
            | Self::NullableLoanIsNull { source: slot }
            | Self::HeapAllocate { payload: slot, .. }
            | Self::HeapPayloadPlace { owner: slot }
            | Self::BoxUnbox { owner: slot }
            | Self::ThreadSpawn { closure: slot }
            | Self::ThreadJoin { thread: slot }
            | Self::SenderClone { sender: slot }
            | Self::ChannelReceive { receiver: slot }
            | Self::HeapFieldRead { receiver: slot, .. }
            | Self::TaggedConstruct { payload: slot, .. }
            | Self::TaggedDiscriminant { owner: slot }
            | Self::TaggedPayloadPlace { owner: slot, .. }
            | Self::TaggedTake { owner: slot, .. }
            | Self::FieldPlace { base: slot, .. }
            | Self::ReadPlace { place: slot }
            | Self::SharedReborrow { source: slot }
            | Self::ExclusiveRootReborrow { source: slot }
            | Self::SlotOpen { value: slot }
            | Self::SlotClose { slot }
            | Self::SlotProject {
                environment: slot, ..
            }
            | Self::SharedAllocate { payload: slot, .. }
            | Self::SharedRetain { owner: slot }
            | Self::SharedPayloadPlace { owner: slot }
            | Self::AggregateProject {
                aggregate: slot, ..
            }
            | Self::AggregateCopyExplode { aggregate: slot }
            | Self::AggregateExplode { aggregate: slot }
            | Self::SharedFieldLoan { base: slot, .. }
            | Self::SharedHeapFieldLoan { base: slot, .. }
            | Self::ExclusiveHeapFieldLoan { base: slot, .. }
            | Self::ContainerLength { owner: slot }
            | Self::ContainerClear { owner: slot }
            | Self::ContainerRemoveFirst { owner: slot }
            | Self::ContainerRemoveLast { owner: slot }
            | Self::MapConsume { owner: slot, .. }
            | Self::MapSize { owner: slot }
            | Self::MapResultUnwrap { result: slot }
            | Self::MapIterationFirst { source: slot }
            | Self::RangeLength { view: slot }
            | Self::IntegerRangeSize { range: slot } => vec![*slot],
            Self::Compare { left, right, .. }
            | Self::SharedLoanRebase {
                root: left,
                source: right,
            }
            | Self::Binary { left, right, .. }
            | Self::IntegerBitwise { left, right, .. }
            | Self::CheckedArithmetic { left, right, .. }
            | Self::IntegerRangeConstruct {
                first: left,
                bound: right,
                ..
            }
            | Self::IntegerRangeContains {
                value: left,
                range: right,
            }
            | Self::IntegerRangeEqual { left, right }
            | Self::StringByteAt {
                source: left,
                index: right,
            }
            | Self::StringAppend {
                owner: left,
                fragment: right,
            }
            | Self::StringConcat { left, right }
            | Self::StringEqual { left, right }
            | Self::StructuralEqual { left, right }
            | Self::StringCompare { left, right, .. }
            | Self::LoanMutate {
                loan: left,
                value: right,
            }
            | Self::LoanReplace {
                loan: left,
                value: right,
            }
            | Self::HeapFieldReplace {
                receiver: left,
                value: right,
                ..
            }
            | Self::InlineFieldReplace {
                receiver: left,
                value: right,
                ..
            }
            | Self::RootPlaceTake {
                owner: left,
                place: right,
            }
            | Self::ContainerElementPlace {
                owner: left,
                index: right,
            }
            | Self::ContainerAppend {
                owner: left,
                element: right,
            }
            | Self::ChannelSend {
                sender: left,
                value: right,
            }
            | Self::ContainerAppendInout {
                loan: left,
                element: right,
            }
            | Self::ContainerRemoveAt {
                owner: left,
                index: right,
            }
            | Self::ContainerGenerateBorrowed {
                length: left,
                initializer: right,
                ..
            }
            | Self::MapContains {
                owner: left,
                key: right,
            }
            | Self::MapGet {
                owner: left,
                key: right,
            }
            | Self::MapRemove {
                owner: left,
                key: right,
            }
            | Self::MapRemoveInout {
                loan: left,
                key: right,
            }
            | Self::MapRequireValue {
                source: left,
                key: right,
            }
            | Self::MapIterationHasNext {
                source: left,
                cursor: right,
            }
            | Self::MapIterationNext {
                source: left,
                cursor: right,
            }
            | Self::MapIterationKeyLoan {
                source: left,
                cursor: right,
            }
            | Self::MapIterationValueLoan {
                source: left,
                cursor: right,
            }
            | Self::RangeElementPlace {
                view: left,
                index: right,
            }
            | Self::RangeEnd {
                view: left,
                source: right,
            } => {
                vec![*left, *right]
            }
            Self::StringCopySlice { source, start, end }
            | Self::RootReplace {
                owner: source,
                loan: start,
                replacement: end,
            }
            | Self::ContainerInsertAt {
                owner: source,
                index: start,
                element: end,
            }
            | Self::ContainerReplace {
                owner: source,
                index: start,
                value: end,
            }
            | Self::ContainerSwap {
                owner: source,
                first_index: start,
                second_index: end,
            }
            | Self::MapPut {
                owner: source,
                key: start,
                value: end,
            }
            | Self::MapPutInout {
                loan: source,
                key: start,
                value: end,
            }
            | Self::MapWithValue {
                source,
                key: start,
                action: end,
            }
            | Self::RangeConstruct {
                source,
                begin: start,
                end,
                ..
            }
            | Self::HeapFieldExchange {
                owner: source,
                loan: start,
                replacement: end,
                ..
            } => vec![*source, *start, *end],
            Self::ProjectedSwap { root, loans } => root.iter().chain(loans).copied().collect(),
            Self::HeapReceiverFieldExchange { loan, replacement }
            | Self::InoutExchange { loan, replacement } => vec![*loan, *replacement],
            Self::RootSwap {
                left_owner,
                right_owner,
                left_loan,
                right_loan,
            } => vec![*left_owner, *right_owner, *left_loan, *right_loan],
            Self::NullableTake { owner, proof } => vec![*owner, *proof],
            Self::DirectCall {
                receiver,
                arguments,
                ..
            } => receiver.iter().chain(arguments).copied().collect(),
            Self::RangeCall {
                arguments, source, ..
            }
            | Self::BorrowCall {
                arguments, source, ..
            } => arguments
                .iter()
                .copied()
                .chain(std::iter::once(*source))
                .collect(),
            Self::ContainerMutateInout {
                loan,
                index,
                element,
                ..
            } => std::iter::once(*loan)
                .chain(*index)
                .chain(*element)
                .collect(),
            Self::AggregateConstruct {
                fields: arguments, ..
            }
            | Self::ContainerConstruct {
                elements: arguments,
                ..
            } => arguments.clone(),
        }
    }

    /// If this operation is a direct call, function value invocation, or borrow/range call,
    /// returns the optional receiver and argument slots whose value arguments are consumed.
    pub(in crate::ssa::refine) fn call_operands(&self) -> Option<(Option<Slot>, &[Slot])> {
        match self {
            Self::DirectCall {
                receiver,
                arguments,
                ..
            } => Some((*receiver, arguments.as_slice())),
            Self::CallableInvoke { arguments, .. }
            | Self::CallableInvokeView { arguments, .. }
            | Self::BorrowCall { arguments, .. }
            | Self::RangeCall { arguments, .. } => Some((None, arguments.as_slice())),
            _ => None,
        }
    }

    /// Every slot consumed by value or whose loan ended at this operation.
    pub(in crate::ssa::refine) fn retired_slots(&self, slots: &[EntityType]) -> Vec<Slot> {
        let is_value = |s: &Slot| matches!(slots.get(s.0), Some(EntityType::Value(_)));

        if let Some((receiver, arguments)) = self.call_operands() {
            let mut consumed = Vec::new();
            if let Some(r) = receiver
                && is_value(&r)
            {
                consumed.push(r);
            }
            consumed.extend(arguments.iter().copied().filter(is_value));
            return consumed;
        }

        match self {
            Self::PackScopedOwningCallable { payload }
            | Self::WrapScopedOwningCallable {
                body: RScopedOwningBody::Empty { callable: payload },
            }
            | Self::WrapScopedOwningCallable {
                body: RScopedOwningBody::Capture { inner: payload },
            } => vec![*payload],
            Self::Drop { owner }
            | Self::BorrowEnd { loan: owner }
            | Self::SlotOpen { value: owner }
            | Self::SlotClose { slot: owner }
            | Self::StringAppend { owner, .. }
            | Self::AggregateExplode { aggregate: owner }
            | Self::HeapAllocate { payload: owner, .. }
            | Self::BoxUnbox { owner }
            | Self::ThreadSpawn { closure: owner }
            | Self::ThreadJoin { thread: owner }
            | Self::TaggedConstruct { payload: owner, .. }
            | Self::TaggedTake { owner, .. }
            | Self::SharedAllocate { payload: owner, .. }
            | Self::ContainerClear { owner }
            | Self::ContainerRemoveFirst { owner }
            | Self::ContainerRemoveLast { owner }
            | Self::MapConsume { owner, .. }
            | Self::MapResultUnwrap { result: owner }
            | Self::NullableWrap { owner, .. } => vec![*owner],

            Self::NullableTake { owner, proof } => vec![*owner, *proof],
            Self::RootPlaceTake { owner, place } => vec![*owner, *place],

            Self::RangeEnd { view, source } => vec![*view, *source],

            Self::AggregateConstruct { fields, .. } => fields.clone(),
            Self::ContainerConstruct { elements, .. } => elements.clone(),

            Self::ContainerAppend { owner, element }
            | Self::ContainerRemoveAt {
                owner,
                index: element,
            }
            | Self::MapRemove {
                owner,
                key: element,
            } => vec![*owner, *element],

            Self::ContainerInsertAt {
                owner,
                index,
                element,
            }
            | Self::ContainerReplace {
                owner,
                index,
                value: element,
            }
            | Self::MapPut {
                owner,
                key: index,
                value: element,
            } => vec![*owner, *index, *element],

            Self::HeapFieldReplace { value, .. }
            | Self::InlineFieldReplace { value, .. }
            | Self::LoanMutate { value, .. }
            | Self::LoanReplace { value, .. }
            | Self::ContainerAppendInout { element: value, .. }
            | Self::ChannelSend { value, .. } => vec![*value],
            Self::ContainerMutateInout { index, element, .. } => index
                .iter()
                .copied()
                .chain(element.iter().copied())
                .collect(),

            Self::MapPutInout { key, value, .. } => vec![*key, *value],
            Self::MapRemoveInout { key, .. } => {
                if is_value(key) {
                    vec![*key]
                } else {
                    Vec::new()
                }
            }

            Self::ProjectedSwap { root, loans } => root.iter().chain(loans).copied().collect(),
            Self::HeapReceiverFieldExchange { loan, replacement }
            | Self::InoutExchange { loan, replacement } => vec![*loan, *replacement],
            Self::HeapFieldExchange {
                owner,
                loan,
                replacement,
                ..
            } => vec![*owner, *loan, *replacement],

            Self::RootReplace {
                owner,
                loan,
                replacement,
            } => vec![*owner, *loan, *replacement],

            Self::RootSwap {
                left_owner,
                right_owner,
                left_loan,
                right_loan,
            } => vec![*left_owner, *right_owner, *left_loan, *right_loan],

            Self::ClosureConstruct { captures, .. } => {
                captures.iter().copied().filter(is_value).collect()
            }

            Self::Net(call) => call.consumed_handle().into_iter().collect(),
            Self::File(call) => call.consumed_handle().into_iter().collect(),

            _ => Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retired_slots_include_closed_net_and_file_handles() {
        let handle = Slot(0);
        assert_eq!(
            ROp::Net(crate::ssa::model::NetCall::Close { handle }).retired_slots(&[]),
            vec![handle]
        );
        assert_eq!(
            ROp::File(crate::ssa::model::FileCall::Close { handle }).retired_slots(&[]),
            vec![handle]
        );
        assert!(
            ROp::Net(crate::ssa::model::NetCall::Adopt { descriptor: handle })
                .retired_slots(&[])
                .is_empty()
        );
    }
}
