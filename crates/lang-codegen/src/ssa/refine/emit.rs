//! SSA construction: slot liveness decides block parameters; operands map mechanically.
#[path = "folding.rs"]
mod folding;
mod heap_fields;
pub(super) mod scoped_snapshot_origin;
#[cfg(test)]
pub(super) mod vpl01;
use super::body::{BlockRef, RAbort, ROp, RTerm, RefinedBody, Slot};
use crate::ssa::{
    debug_locals::DebugLocalUpdate,
    lowering_support::{LoweringError, LoweringErrorKind, error},
    model::{
        AbortReason, BlockId, Edge, EntityId, Function, LoanId, Operation, Origin, PlaceId,
        TerminatorKind, ValueId,
    },
};
use folding::{merge_straight_lines, reachable};
use lang_frontend::source::Span;
use std::collections::{BTreeMap, BTreeSet};

mod shape;
use shape::{Shape, shape};

fn value(entity: EntityId, span: Span) -> Result<ValueId, LoweringError> {
    match entity {
        EntityId::Value(value) => Ok(value),
        _ => Err(error(LoweringErrorKind::InvalidModel, span)),
    }
}

fn loan(entity: EntityId, span: Span) -> Result<LoanId, LoweringError> {
    match entity {
        EntityId::Loan(loan) => Ok(loan),
        _ => Err(error(LoweringErrorKind::InvalidModel, span)),
    }
}

fn place(entity: EntityId, span: Span) -> Result<PlaceId, LoweringError> {
    match entity {
        EntityId::Place(place) => Ok(place),
        _ => Err(error(LoweringErrorKind::InvalidModel, span)),
    }
}

pub(in crate::ssa::refine) struct Emitter<'f> {
    pub(in crate::ssa::refine) function: &'f mut Function,
    pub(in crate::ssa::refine) current: BTreeMap<Slot, EntityId>,
    pub(in crate::ssa::refine) defined: BTreeMap<Slot, EntityId>,
    pub(in crate::ssa::refine) slot_defs: BTreeMap<Slot, Vec<DebugLocalUpdate>>,
    // First logical definitions emitted by Alias with no preceding physical
    // instruction in the continuation block.
    pub(in crate::ssa::refine) first_instructionless_alias_defs: BTreeSet<Slot>,
    pub(in crate::ssa::refine) scoped_snapshots: scoped_snapshot_origin::Emitted,
    #[cfg(test)]
    pub(in crate::ssa::refine) vpl_formations: vpl01::Emitted,
}

impl Emitter<'_> {
    pub(in crate::ssa::refine) fn record_alias_debug_definition(
        &mut self,
        slot: Slot,
        update: DebugLocalUpdate,
    ) {
        let definitions = self.slot_defs.entry(slot).or_default();
        // enter_block records actual carried definitions first. A later
        // Alias must never reclassify such a transport as a declaration.
        if definitions.is_empty() && update.after_instruction.is_none() {
            self.first_instructionless_alias_defs.insert(slot);
        }
        definitions.push(update);
    }

    pub(in crate::ssa::refine) fn get(
        &self,
        slot: Slot,
        span: Span,
    ) -> Result<EntityId, LoweringError> {
        self.current
            .get(&slot)
            .copied()
            .ok_or_else(|| error(LoweringErrorKind::InvalidModel, span))
    }

    fn value(&self, slot: Slot, span: Span) -> Result<ValueId, LoweringError> {
        value(self.get(slot, span)?, span)
    }

    fn entities(&self, slots: &[Slot], span: Span) -> Result<Vec<EntityId>, LoweringError> {
        slots.iter().map(|slot| self.get(*slot, span)).collect()
    }

    fn values(&self, slots: &[Slot], span: Span) -> Result<Vec<ValueId>, LoweringError> {
        slots.iter().map(|slot| self.value(*slot, span)).collect()
    }

    fn abort_divisor(&self, slot: Slot, span: Span) -> Result<ValueId, LoweringError> {
        let entity = self
            .current
            .get(&slot)
            .or_else(|| self.defined.get(&slot))
            .copied()
            .ok_or_else(|| error(LoweringErrorKind::InvalidModel, span))?;
        value(entity, span)
    }

    pub(in crate::ssa::refine) fn operation(
        &self,
        op: &ROp,
        span: Span,
    ) -> Result<Operation, LoweringError> {
        Ok(match op {
            ROp::Alias { .. } => return Err(error(LoweringErrorKind::InvalidModel, span)),
            ROp::Constant(constant) => Operation::Constant(constant.clone()),
            ROp::StringLiteral { string, bytes } => Operation::StringLiteral {
                string: *string,
                bytes: bytes.clone(),
            },
            ROp::StringFromScalar { scalar } => Operation::StringFromScalar {
                scalar: self.value(*scalar, span)?,
            },
            ROp::PrintString { value } => Operation::PrintString {
                value: loan(self.get(*value, span)?, span)?,
            },
            ROp::ReadLoan { loan: slot } => Operation::Read {
                source: crate::ssa::model::PlaceAccess::Loan(loan(self.get(*slot, span)?, span)?),
            },
            ROp::StringAppend { owner, fragment } => Operation::StringAppend {
                owner: self.value(*owner, span)?,
                fragment: self.get(*fragment, span)?,
            },
            ROp::StringConcat { left, right } => Operation::StringConcat {
                left: self.get(*left, span)?,
                right: self.get(*right, span)?,
            },
            ROp::StringEqual { left, right } => Operation::StringEqual {
                left: self.get(*left, span)?,
                right: self.get(*right, span)?,
            },
            ROp::StructuralEqual { left, right } => Operation::StructuralEqual([
                loan(self.get(*left, span)?, span)?,
                loan(self.get(*right, span)?, span)?,
            ]),
            ROp::StringCompare {
                operator,
                left,
                right,
            } => Operation::StringCompare {
                operator: *operator,
                left: self.get(*left, span)?,
                right: self.get(*right, span)?,
            },
            ROp::RootPlace { owner } => Operation::RootPlace {
                owner: self.value(*owner, span)?,
            },
            ROp::BorrowBegin { place: slot, kind } => Operation::BorrowBegin {
                place: place(self.get(*slot, span)?, span)?,
                kind: *kind,
            },
            ROp::BorrowEnd { loan: slot } => Operation::BorrowEnd {
                loan: loan(self.get(*slot, span)?, span)?,
            },
            ROp::Drop { owner } => Operation::Drop {
                owner: self.value(*owner, span)?,
            },
            ROp::Compare {
                operator,
                left,
                right,
            } => Operation::Compare {
                operator: *operator,
                left: self.value(*left, span)?,
                right: self.value(*right, span)?,
            },
            ROp::BooleanNot { operand } => Operation::BooleanNot {
                operand: self.value(*operand, span)?,
            },
            ROp::Binary {
                operator,
                left,
                right,
            } => Operation::Binary {
                operator: *operator,
                left: self.value(*left, span)?,
                right: self.value(*right, span)?,
            },
            ROp::IntegerNot { operand } => Operation::IntegerNot {
                operand: self.value(*operand, span)?,
            },
            ROp::IntegerBitwise {
                operator,
                left,
                right,
            } => Operation::IntegerBitwise {
                operator: *operator,
                left: self.value(*left, span)?,
                right: self.value(*right, span)?,
            },
            ROp::FloatArithmetic {
                operator,
                left,
                right,
            } => Operation::FloatArithmetic {
                operator: *operator,
                left: self.value(*left, span)?,
                right: right.map(|value| self.value(value, span)).transpose()?,
            },
            ROp::CheckedArithmetic {
                operator,
                left,
                right,
            } => Operation::CheckedArithmetic {
                operator: *operator,
                left: self.value(*left, span)?,
                right: self.value(*right, span)?,
            },
            ROp::CheckedIntegerConvert { operand } => Operation::CheckedIntegerConvert {
                operand: self.value(*operand, span)?,
            },
            ROp::IntegerRangeConstruct {
                first,
                bound,
                inclusive,
            } => Operation::IntegerRangeConstruct {
                first: self.value(*first, span)?,
                bound: self.value(*bound, span)?,
                inclusive: *inclusive,
            },
            ROp::IntegerRangeContains { value, range } => Operation::IntegerRangeContains {
                value: self.value(*value, span)?,
                range: self.value(*range, span)?,
            },
            ROp::IntegerRangeEqual { left, right } => Operation::IntegerRangeEqual {
                left: self.value(*left, span)?,
                right: self.value(*right, span)?,
            },
            ROp::IntegerRangeSize { range } => Operation::IntegerRangeSize {
                range: self.value(*range, span)?,
            },
            ROp::StringClone { source } => Operation::StringClone {
                source: loan(self.get(*source, span)?, span)?,
            },
            ROp::StringCopyBytes { source } => Operation::StringCopyBytes {
                source: loan(self.get(*source, span)?, span)?,
            },
            ROp::StringCopySlice { source, start, end } => Operation::StringCopySlice {
                source: loan(self.get(*source, span)?, span)?,
                start: self.value(*start, span)?,
                end: self.value(*end, span)?,
            },
            ROp::Utf8ErrorOffset { source } => Operation::Utf8ErrorOffset {
                source: loan(self.get(*source, span)?, span)?,
            },
            ROp::StringByteLength { source } => Operation::StringByteLength {
                source: loan(self.get(*source, span)?, span)?,
            },
            ROp::StdoutWrite { source } => Operation::StdoutWrite {
                source: loan(self.get(*source, span)?, span)?,
            },
            ROp::StderrWrite { source } => Operation::StderrWrite {
                source: loan(self.get(*source, span)?, span)?,
            },
            ROp::StreamWriteBytes { source, stderr } => Operation::StreamWriteBytes {
                source: loan(self.get(*source, span)?, span)?,
                stderr: *stderr,
            },
            ROp::StringByteAt { source, index } => Operation::StringByteAt {
                source: loan(self.get(*source, span)?, span)?,
                index: self.value(*index, span)?,
            },
            ROp::File(call) => Operation::File(call.try_map(
                |slot| loan(self.get(slot, span)?, span),
                |slot| self.value(slot, span),
            )?),
            ROp::Net(call) => Operation::Net(call.try_map(
                |slot| loan(self.get(slot, span)?, span),
                |slot| self.value(slot, span),
            )?),
            ROp::PackScopedOwningCallable { payload } => Operation::PackScopedOwningCallable {
                payload: self.value(*payload, span)?,
            },
            ROp::WrapScopedOwningCallable { body } => {
                use super::body::RScopedOwningBody;
                use crate::ssa::model::ScopedOwningBody;
                Operation::WrapScopedOwningCallable {
                    body: match body {
                        RScopedOwningBody::Empty { callable } => ScopedOwningBody::Empty {
                            callable: self.value(*callable, span)?,
                        },
                        RScopedOwningBody::Capture { inner } => ScopedOwningBody::Capture {
                            inner: self.value(*inner, span)?,
                        },
                    },
                }
            }
            ROp::DirectCall {
                callee,
                receiver,
                arguments,
            } => Operation::DirectCall {
                callee: *callee,
                receiver: receiver.map(|slot| self.get(slot, span)).transpose()?,
                arguments: self.entities(arguments, span)?,
            },
            ROp::NullableWrap { nullable, owner } => Operation::NullableWrap {
                nullable: *nullable,
                owner: self.value(*owner, span)?,
            },
            ROp::NullableNull { nullable } => Operation::NullableNull {
                nullable: *nullable,
            },
            ROp::NullableIsNull { owner } => Operation::NullableIsNull {
                owner: self.value(*owner, span)?,
            },
            ROp::NullableLoanIsNull { source } => Operation::NullableLoanIsNull {
                source: loan(self.get(*source, span)?, span)?,
            },
            ROp::NullableTake { owner, proof } => Operation::NullableTake {
                owner: self.value(*owner, span)?,
                proof: loan(self.get(*proof, span)?, span)?,
            },
            ROp::AggregateConstruct { aggregate, fields } => Operation::AggregateConstruct {
                aggregate: *aggregate,
                fields: self.values(fields, span)?,
            },
            ROp::HeapAllocate { owner, payload } => Operation::HeapAllocate {
                owner: *owner,
                payload: self.value(*payload, span)?,
            },
            ROp::HeapFieldRead { receiver, field } => Operation::HeapFieldRead {
                receiver: loan(self.get(*receiver, span)?, span)?,
                field: *field,
            },
            ROp::TaggedConstruct {
                tagged,
                variant,
                payload,
            } => Operation::TaggedConstruct {
                tagged: *tagged,
                variant: *variant,
                payload: self.value(*payload, span)?,
            },
            ROp::TaggedTake { owner, variant } => Operation::TaggedTake {
                owner: self.value(*owner, span)?,
                variant: *variant,
            },
            ROp::TaggedDiscriminant { owner } => match self.get(*owner, span)? {
                EntityId::Value(owner) => Operation::TaggedDiscriminant { owner },
                EntityId::Loan(source) => Operation::BorrowedTaggedDiscriminant { source },
                _ => return Err(error(LoweringErrorKind::InvalidModel, span)),
            },
            ROp::TaggedPayloadPlace { owner, variant } => match self.get(*owner, span)? {
                EntityId::Value(owner) => Operation::TaggedPayloadPlace {
                    owner,
                    variant: *variant,
                },
                EntityId::Loan(base) => Operation::SharedTaggedPayloadLoan {
                    base,
                    variant: *variant,
                },
                _ => return Err(error(LoweringErrorKind::InvalidModel, span)),
            },
            ROp::FieldPlace { base, field } => Operation::FieldPlace {
                base: place(self.get(*base, span)?, span)?,
                field: *field,
            },
            #[cfg(test)]
            ROp::VplInlineFieldLoan { base, field } => Operation::PrivateExclusiveInlineFieldLoan(
                crate::ssa::model::definition::PrivateInlineProjection {
                    base: loan(self.get(*base, span)?, span)?,
                    field: *field,
                },
            ),
            ROp::SharedFieldLoan { base, field } => Operation::SharedFieldLoan {
                base: loan(self.get(*base, span)?, span)?,
                field: *field,
            },
            ROp::SharedHeapFieldLoan { .. } | ROp::ExclusiveHeapFieldLoan { .. } => {
                self.heap_field_operation(op, span)?
            }
            ROp::SharedReferenceFollow { source } => Operation::SharedReferenceFollow {
                source: loan(self.get(*source, span)?, span)?,
            },
            ROp::AggregateProject { aggregate, field } => Operation::AggregateProject {
                aggregate: self.value(*aggregate, span)?,
                field: *field,
            },
            ROp::AggregateCopyExplode { aggregate } => Operation::AggregateCopyExplode {
                aggregate: self.value(*aggregate, span)?,
            },
            ROp::AggregateExplode { aggregate } => Operation::AggregateExplode {
                aggregate: self.value(*aggregate, span)?,
            },
            ROp::SharedAllocate { owner, payload } => Operation::SharedAllocate {
                owner: *owner,
                payload: self.value(*payload, span)?,
            },
            ROp::SharedRetain { owner } => Operation::SharedRetain {
                owner: self.get(*owner, span)?,
            },
            ROp::SharedPayloadPlace { owner } => Operation::SharedPayloadPlace {
                owner: self.get(*owner, span)?,
            },
            ROp::SharedPayloadLoan { source, boxed } => {
                let source = loan(self.get(*source, span)?, span)?;
                if *boxed {
                    Operation::SharedHeapPayloadLoan { source }
                } else {
                    Operation::SharedPayloadLoan { source }
                }
            }
            ROp::SharedReborrow { source } => Operation::SharedReborrow {
                source: loan(self.get(*source, span)?, span)?,
            },
            ROp::SharedLoanRebase { root, source } => Operation::SharedLoanRebase {
                root: loan(self.get(*root, span)?, span)?,
                source: loan(self.get(*source, span)?, span)?,
            },
            ROp::FunctionAddress { target } => Operation::FunctionAddress { target: *target },
            ROp::ClosureConstruct {
                closure,
                thunk,
                captures,
            } => Operation::ClosureConstruct {
                closure: *closure,
                thunk: *thunk,
                captures: captures
                    .iter()
                    .map(|slot| {
                        Ok(match self.get(*slot, span)? {
                            EntityId::Loan(loan) => super::capture_slot::operand(
                                loan,
                                self.function.entity(EntityId::Loan(loan)),
                            ),
                            EntityId::Value(value) => {
                                crate::ssa::model::ClosureCaptureOperand::Owned(value)
                            }
                            EntityId::Place(_) => {
                                return Err(error(LoweringErrorKind::InvalidModel, span));
                            }
                        })
                    })
                    .collect::<Result<_, LoweringError>>()?,
            },
            ROp::CallableViewOf { source } => Operation::CallableViewOf {
                source: loan(self.get(*source, span)?, span)?,
            },
            ROp::CallableInvokeView { view, arguments } => Operation::CallableInvokeView {
                view: loan(self.get(*view, span)?, span)?,
                arguments: self.entities(arguments, span)?,
            },
            ROp::CallableInvoke {
                callable,
                arguments,
            } => Operation::CallableInvoke {
                callable: self.value(*callable, span)?,
                arguments: self.entities(arguments, span)?,
            },
            ROp::RootPlaceTake { owner, place: slot } => Operation::RootPlaceTake {
                owner: self.value(*owner, span)?,
                place: place(self.get(*slot, span)?, span)?,
            },
            ROp::Copy { source } => Operation::Copy {
                source: self.value(*source, span)?,
            },
            ROp::RootReplace {
                owner,
                loan: slot,
                replacement,
            } => Operation::RootReplace {
                owner: self.value(*owner, span)?,
                loan: loan(self.get(*slot, span)?, span)?,
                replacement: self.value(*replacement, span)?,
            },
            ROp::RootSwap {
                left_owner,
                right_owner,
                left_loan,
                right_loan,
            } => Operation::RootSwap {
                owners: [
                    self.value(*left_owner, span)?,
                    self.value(*right_owner, span)?,
                ],
                loans: [
                    loan(self.get(*left_loan, span)?, span)?,
                    loan(self.get(*right_loan, span)?, span)?,
                ],
            },
            ROp::HeapFieldReplace {
                receiver,
                field,
                value,
            } => Operation::HeapFieldReplace {
                receiver: loan(self.get(*receiver, span)?, span)?,
                field: *field,
                value: self.value(*value, span)?,
            },
            ROp::InlineFieldReplace {
                receiver,
                field,
                value,
            } => Operation::InlineFieldReplace {
                receiver: loan(self.get(*receiver, span)?, span)?,
                field: *field,
                value: self.value(*value, span)?,
            },
            ROp::BoxUnbox { owner } => Operation::BoxUnbox {
                owner: self.value(*owner, span)?,
            },
            ROp::ThreadSpawn { closure } => Operation::ThreadSpawn {
                closure: self.value(*closure, span)?,
            },
            ROp::ThreadJoin { thread } => Operation::ThreadJoin {
                thread: self.value(*thread, span)?,
            },
            ROp::ChannelOpen { channel } => Operation::ChannelOpen { channel: *channel },
            ROp::ChannelSend { sender, value } => Operation::ChannelSend {
                sender: self.get(*sender, span)?,
                value: self.value(*value, span)?,
            },
            ROp::SenderClone { sender } => Operation::SenderClone {
                sender: self.get(*sender, span)?,
            },
            ROp::ChannelReceive { receiver } => Operation::ChannelReceive {
                receiver: self.get(*receiver, span)?,
            },
            ROp::HeapPayloadPlace { owner } => Operation::HeapPayloadPlace {
                owner: self.value(*owner, span)?,
            },
            ROp::HeapFieldExchange { .. }
            | ROp::HeapReceiverFieldExchange { .. }
            | ROp::InoutExchange { .. }
            | ROp::SlotOpen { .. }
            | ROp::SlotClose { .. }
            | ROp::SlotProject { .. }
            | ROp::ExclusiveRootReborrow { .. } => self.heap_field_operation(op, span)?,
            ROp::ContainerConstruct {
                container,
                elements,
            } => Operation::ContainerConstruct {
                container: *container,
                elements: self.values(elements, span)?,
            },
            ROp::ContainerLength { owner } => Operation::ContainerLength {
                owner: self.get(*owner, span)?,
            },
            ROp::ProjectedSwap {
                root,
                loans: [left, right],
            } => Operation::ProjectedSwap {
                root: root.map(|slot| self.value(slot, span)).transpose()?,
                loans: [
                    loan(self.get(*left, span)?, span)?,
                    loan(self.get(*right, span)?, span)?,
                ],
            },
            ROp::ContainerElementPlace { owner, index } => Operation::ContainerElementPlace {
                owner: self.get(*owner, span)?,
                index: self.value(*index, span)?,
            },
            ROp::ContainerAppend { owner, element } => Operation::ContainerAppend {
                owner: self.value(*owner, span)?,
                element: self.value(*element, span)?,
            },
            ROp::ContainerAppendInout {
                loan: slot,
                element,
            } => Operation::ContainerAppendInout {
                loan: loan(self.get(*slot, span)?, span)?,
                element: self.value(*element, span)?,
            },
            ROp::ContainerMutateInout {
                loan: slot,
                kind,
                index,
                element,
            } => Operation::ContainerMutateInout {
                loan: loan(self.get(*slot, span)?, span)?,
                kind: *kind,
                index: index.map(|s| self.value(s, span)).transpose()?,
                element: element.map(|s| self.value(s, span)).transpose()?,
            },
            ROp::ContainerClear { owner } => Operation::ContainerClear {
                owner: self.value(*owner, span)?,
            },
            ROp::ContainerRemoveAt { owner, index } => Operation::ContainerRemoveAt {
                owner: self.value(*owner, span)?,
                index: self.value(*index, span)?,
            },
            ROp::ContainerRemoveFirst { owner } => Operation::ContainerRemoveFirst {
                owner: self.value(*owner, span)?,
            },
            ROp::ContainerRemoveLast { owner } => Operation::ContainerRemoveLast {
                owner: self.value(*owner, span)?,
            },
            ROp::ContainerInsertAt {
                owner,
                index,
                element,
            } => Operation::ContainerInsertAt {
                owner: self.value(*owner, span)?,
                index: self.value(*index, span)?,
                element: self.value(*element, span)?,
            },
            ROp::ContainerReplace {
                owner,
                index,
                value,
            } => Operation::ContainerReplace {
                owner: self.value(*owner, span)?,
                index: self.value(*index, span)?,
                value: self.value(*value, span)?,
            },
            ROp::ContainerSwap {
                owner,
                first_index,
                second_index,
            } => Operation::ContainerSwap {
                owner: self.get(*owner, span)?,
                first_index: self.value(*first_index, span)?,
                second_index: self.value(*second_index, span)?,
            },
            ROp::ContainerGenerate {
                container,
                length,
                initializer,
                arguments,
            } => Operation::ContainerGenerate {
                container: *container,
                length: self.value(*length, span)?,
                initializer: *initializer,
                arguments: arguments
                    .iter()
                    .map(|&s| self.get(s, span))
                    .collect::<Result<_, _>>()?,
            },
            ROp::ContainerGenerateBorrowed {
                container,
                length,
                initializer,
            } => Operation::ContainerGenerateBorrowed {
                container: *container,
                length: self.value(*length, span)?,
                initializer: loan(self.get(*initializer, span)?, span)?,
            },
            ROp::MapConstruct { map_type } => Operation::MapConstruct {
                map_type: *map_type,
            },
            ROp::MapConsume { owner, map_type } => Operation::MapConsume {
                owner: self.value(*owner, span)?,
                map_type: *map_type,
            },
            ROp::MapSize { owner } => Operation::MapSize {
                owner: self.get(*owner, span)?,
            },
            ROp::MapContains { owner, key } => Operation::MapContains {
                owner: self.get(*owner, span)?,
                key: self.get(*key, span)?,
            },
            ROp::MapGet { owner, key } => Operation::MapGet {
                owner: self.get(*owner, span)?,
                key: self.get(*key, span)?,
            },
            ROp::MapResultUnwrap { result } => Operation::MapResultUnwrap {
                result: self.value(*result, span)?,
            },
            ROp::MapPut { owner, key, value } => Operation::MapPut {
                owner: self.value(*owner, span)?,
                key: self.value(*key, span)?,
                value: self.value(*value, span)?,
            },
            ROp::MapPutInout {
                loan: slot,
                key,
                value,
            } => Operation::MapPutInout {
                loan: loan(self.get(*slot, span)?, span)?,
                key: self.value(*key, span)?,
                value: self.value(*value, span)?,
            },
            ROp::MapRemove { owner, key } => Operation::MapRemove {
                owner: self.value(*owner, span)?,
                key: self.get(*key, span)?,
            },
            ROp::MapRemoveInout { loan: slot, key } => Operation::MapRemoveInout {
                loan: loan(self.get(*slot, span)?, span)?,
                key: self.get(*key, span)?,
            },
            ROp::MapWithValue {
                source,
                key,
                action,
            } => Operation::MapWithValue {
                source: loan(self.get(*source, span)?, span)?,
                key: EntityId::Loan(loan(self.get(*key, span)?, span)?),
                action: loan(self.get(*action, span)?, span)?,
            },
            ROp::MapRequireValue { source, key } => Operation::MapRequireValue {
                source: loan(self.get(*source, span)?, span)?,
                key: EntityId::Loan(loan(self.get(*key, span)?, span)?),
            },
            ROp::MapIterationFirst { source } => Operation::MapIterationFirst {
                source: loan(self.get(*source, span)?, span)?,
            },
            ROp::MapIterationHasNext { source, cursor } => Operation::MapIterationHasNext {
                source: loan(self.get(*source, span)?, span)?,
                cursor: self.value(*cursor, span)?,
            },
            ROp::MapIterationNext { source, cursor } => Operation::MapIterationNext {
                source: loan(self.get(*source, span)?, span)?,
                cursor: self.value(*cursor, span)?,
            },
            ROp::MapIterationKeyLoan { source, cursor } => Operation::MapIterationKeyLoan {
                source: loan(self.get(*source, span)?, span)?,
                cursor: self.value(*cursor, span)?,
            },
            ROp::MapIterationValueLoan { source, cursor } => Operation::MapIterationValueLoan {
                source: loan(self.get(*source, span)?, span)?,
                cursor: self.value(*cursor, span)?,
            },
            ROp::RangeConstruct {
                view,
                source,
                begin,
                end,
            } => Operation::RangeConstruct {
                view: *view,
                source: loan(self.get(*source, span)?, span)?,
                begin: self.value(*begin, span)?,
                end: self.value(*end, span)?,
            },
            ROp::RangeCall {
                callee,
                arguments,
                source,
            } => Operation::RangeCall {
                callee: *callee,
                arguments: self.entities(arguments, span)?,
                source: loan(self.get(*source, span)?, span)?,
            },
            ROp::RangeLength { view } => Operation::RangeLength {
                view: self.get(*view, span)?,
            },
            ROp::RangeElementPlace { view, index } => Operation::RangeElementPlace {
                view: loan(self.get(*view, span)?, span)?,
                index: self.value(*index, span)?,
            },
            ROp::RangeEnd { view, source } => Operation::RangeEnd {
                view: self.value(*view, span)?,
                source: loan(self.get(*source, span)?, span)?,
            },
            ROp::BorrowCall {
                callee,
                arguments,
                source,
            } => Operation::BorrowCall {
                callee: *callee,
                arguments: self.entities(arguments, span)?,
                source: loan(self.get(*source, span)?, span)?,
            },
            ROp::LoanMutate { loan: slot, value } => Operation::LoanMutate {
                loan: loan(self.get(*slot, span)?, span)?,
                value: self.value(*value, span)?,
            },
            ROp::LoanReplace { loan: slot, value } => Operation::LoanReplace {
                loan: loan(self.get(*slot, span)?, span)?,
                value: self.value(*value, span)?,
            },
            ROp::ReadPlace { place: slot } => Operation::Read {
                source: crate::ssa::model::PlaceAccess::Place(place(self.get(*slot, span)?, span)?),
            },
        })
    }
}

/// Emits `body` into `function`, whose `entry` block already holds `entry_parameters`.
pub(super) fn emit(
    body: &RefinedBody,
    function: &mut Function,
    entry: BlockId,
    entry_parameters: &[EntityId],
    span: Span,
) -> Result<(), LoweringError> {
    let invalid = |_| error(LoweringErrorKind::InvalidModel, span);
    let merged = merge_straight_lines(body, span)?;
    let body = &merged;
    let Shape { reachable, live_in } = shape(body, span)?;
    if entry_parameters.len() != body.parameters.len() {
        return Err(error(LoweringErrorKind::InvalidModel, span));
    }
    // Parameter order: live slots by number, then the non-null proof view.
    let mut parameters: BTreeMap<BlockRef, Vec<Slot>> = BTreeMap::new();
    let mut blocks: BTreeMap<BlockRef, BlockId> = BTreeMap::new();
    let mut entities: BTreeMap<BlockRef, Vec<EntityId>> = BTreeMap::new();
    for block in &reachable {
        if block.0 == 0 {
            parameters.insert(*block, body.parameters.clone());
            blocks.insert(*block, entry);
            entities.insert(*block, entry_parameters.to_vec());
            continue;
        }
        let view = body.blocks[block.0].view;
        let mut slots: Vec<Slot> = live_in[block]
            .iter()
            .copied()
            .filter(|slot| Some(*slot) != view)
            .collect();
        slots.extend(view);
        let types = slots.iter().map(|slot| body.slots[slot.0]).collect();
        let origin = body.blocks[block.0].origin.unwrap_or(span);
        let id = function
            .add_block(types, Origin::Source(origin))
            .map_err(invalid)?;
        let block_parameters = function
            .block(id)
            .map(|data| data.parameters.clone())
            .ok_or_else(|| error(LoweringErrorKind::InvalidModel, span))?;
        entities.insert(*block, block_parameters);
        parameters.insert(*block, slots);
        blocks.insert(*block, id);
    }
    let mut receipts = super::statements::LoanReceipts::new(body, function, span)?;
    receipts.layout(body, function, &blocks, &parameters, &entities, span)?;
    let mut emitter = folding::new_emitter(function);
    for block in &reachable {
        let target = blocks[block];
        folding::enter_block(
            &mut emitter,
            body,
            *block,
            target,
            &parameters[block],
            &entities[block],
            span,
        );
        emitter.statements(body, *block, target, &mut receipts)?;
        let (terminator, term_span) = body.blocks[block.0].terminator.as_ref().expect("reachable");
        let origin = Origin::Source(*term_span);
        let edge = |emitter: &Emitter<'_>, successor: BlockRef| -> Result<Edge, LoweringError> {
            let view = body.blocks[successor.0].view;
            Ok(Edge {
                target: blocks[&successor],
                arguments: parameters[&successor]
                    .iter()
                    .filter(|slot| Some(**slot) != view)
                    .map(|slot| emitter.get(*slot, *term_span))
                    .collect::<Result<_, _>>()?,
            })
        };
        let model_error = |_| error(LoweringErrorKind::InvalidModel, *term_span);
        if let RTerm::Abort(reason) = terminator {
            let reason = match reason {
                RAbort::CheckedArithmetic { operator, divisor } => AbortReason::CheckedArithmetic {
                    operator: *operator,
                    divisor: emitter.abort_divisor(*divisor, *term_span)?,
                },
                RAbort::Error { message } => AbortReason::Error {
                    message: loan(emitter.get(*message, *term_span)?, *term_span)?,
                },
                RAbort::CheckedConversion { target: converted } => {
                    AbortReason::CheckedConversion { target: *converted }
                }
                RAbort::NullAssertion => AbortReason::Text(
                    crate::ssa::lowering_support::NULL_ASSERTION_MESSAGE.to_owned(),
                ),
                RAbort::NegativeSize => AbortReason::Text("negative size".to_owned()),
                RAbort::UnmatchedWhen => {
                    AbortReason::Text("internal error: when subject matched no branch".to_owned())
                }
            };
            emitter
                .function
                .set_abort_terminator(target, reason, origin)
                .map_err(model_error)?;
            emitter.owner_terminator(body, *block, &mut receipts, *term_span)?;
            receipts.child_cycle_abort(
                body,
                emitter.function,
                target,
                &emitter.current,
                *term_span,
            )?;
            continue;
        }
        let kind = match terminator {
            RTerm::Abort(_) => unreachable!(),
            RTerm::Unreachable => TerminatorKind::Unreachable,
            RTerm::Goto(successor) => TerminatorKind::Branch(edge(&emitter, *successor)?),
            RTerm::Branch {
                condition,
                when_true,
                when_false,
            } => TerminatorKind::Conditional {
                condition: emitter.value(*condition, *term_span)?,
                when_true: edge(&emitter, *when_true)?,
                when_false: edge(&emitter, *when_false)?,
            },
            RTerm::NullBranch {
                owner,
                when_null,
                when_non_null,
            } => {
                let view = entities[when_non_null]
                    .last()
                    .copied()
                    .ok_or_else(|| error(LoweringErrorKind::InvalidModel, *term_span))?;
                let view = loan(view, *term_span)?;
                let when_null = edge(&emitter, *when_null)?;
                let when_non_null = edge(&emitter, *when_non_null)?;
                match emitter.get(*owner, *term_span)? {
                    EntityId::Value(owner) => TerminatorKind::NullableBranch {
                        owner,
                        when_null,
                        when_non_null,
                        view,
                    },
                    EntityId::Loan(source) => TerminatorKind::NullableLoanBranch {
                        source,
                        when_null,
                        when_non_null,
                        view,
                    },
                    EntityId::Place(_) => {
                        return Err(error(LoweringErrorKind::InvalidModel, *term_span));
                    }
                }
            }
            RTerm::Return(result) => TerminatorKind::Return {
                values: result
                    .map(|slot| emitter.value(slot, *term_span))
                    .transpose()?
                    .into_iter()
                    .collect(),
            },
            RTerm::BorrowReturn { loan: slot } => TerminatorKind::BorrowReturn {
                loan: loan(emitter.get(*slot, *term_span)?, *term_span)?,
            },
            RTerm::RangeReturn { view, source: slot } => TerminatorKind::RangeReturn {
                view: emitter.value(*view, *term_span)?,
                source: loan(emitter.get(*slot, *term_span)?, *term_span)?,
            },
        };
        emitter
            .function
            .set_terminator(target, kind, origin)
            .map_err(model_error)?;
        emitter.owner_terminator(body, *block, &mut receipts, *term_span)?;
        receipts.terminator(body, emitter.function, target, &emitter.current, *term_span)?;
    }
    #[cfg(test)]
    super::statements::inject_owner_final(body, emitter.function, &mut receipts);
    receipts.finish(body, emitter.function, span)?;
    #[cfg(test)]
    emitter
        .vpl_formations
        .finish(body, emitter.function, span)?;
    emitter
        .scoped_snapshots
        .finish(emitter.function, &emitter.defined)?;
    body.narrow_writer
        .finish(emitter.function, &emitter.defined)?;
    folding::emit_debug_locals(
        body,
        &emitter.defined,
        &emitter.slot_defs,
        &emitter.first_instructionless_alias_defs,
        emitter.function,
    );
    Ok(())
}
