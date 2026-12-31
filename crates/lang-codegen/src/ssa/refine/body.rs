//! Slot-based refined CFG: every move, drop and loan is an explicit statement.
pub(super) mod holder_child;
#[path = "body/term.rs"]
mod term;
use lang_frontend::{
    ownership_checking::{
        UnitLoopBranchNoCarryFact, UnitLoopBreakBranchNoCarryFact, UnitLoopBreakPrefixFact,
        UnitLoopCounterBranchNoCarryFact, UnitLoopCounterBreakBranchNoCarryFact,
        UnitLoopPrefixCounterBreakFact,
    },
    source::Span,
};
pub(super) use term::{RAbort, RTerm};

use crate::ssa::model::{
    CheckedArithmeticOperator, ComparisonOperator, EntityType, FileCall, FunctionId,
    IntegerBitwiseOperator, LoanKind, MutableListMutationKind, NetCall, ScalarConstant, SsaTypeId,
};

/// A function-local variable; SSA construction gives it one entity per definition.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Slot(pub(super) usize);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct BlockRef(pub(super) usize);

#[derive(Clone, Copy, Debug)]
pub(super) enum RScopedOwningBody {
    Empty { callable: Slot },
    Capture { inner: Slot },
}

/// Operations with slot operands; each maps to exactly one SSA `Operation`.
#[derive(Clone, Debug)]
pub(super) enum ROp {
    /// SSA renaming: the result slot now names the source entity; no instruction.
    Alias {
        source: Slot,
    },
    Constant(ScalarConstant),
    StringLiteral {
        string: SsaTypeId,
        bytes: Vec<u8>,
    },
    StringFromScalar {
        scalar: Slot,
    },
    PrintString {
        value: Slot,
    },
    /// Consume the accumulator and borrow the next fragment.
    StringAppend {
        owner: Slot,
        fragment: Slot,
    },
    /// Operands are owned values or shared loans; neither is consumed.
    StringConcat {
        left: Slot,
        right: Slot,
    },
    StringEqual {
        left: Slot,
        right: Slot,
    },
    /// Guide 03 equality through two `Box<T>` or sequential container loans.
    StructuralEqual {
        left: Slot,
        right: Slot,
    },
    /// SPEC-0962：`<`/`<=`/`>`/`>=` over two String views by UTF-8 bytes; neither is consumed.
    StringCompare {
        operator: ComparisonOperator,
        left: Slot,
        right: Slot,
    },
    /// Copy a Copyable value out of a shared loan.
    ReadLoan {
        loan: Slot,
    },
    RootPlace {
        owner: Slot,
    },
    BorrowBegin {
        place: Slot,
        kind: LoanKind,
    },
    BorrowEnd {
        loan: Slot,
    },
    Drop {
        owner: Slot,
    },
    Compare {
        operator: ComparisonOperator,
        left: Slot,
        right: Slot,
    },
    BooleanNot {
        operand: Slot,
    },
    Binary {
        operator: crate::ssa::model::BinaryOperator,
        left: Slot,
        right: Slot,
    },
    IntegerNot {
        operand: Slot,
    },
    IntegerBitwise {
        operator: IntegerBitwiseOperator,
        left: Slot,
        right: Slot,
    },
    FloatArithmetic {
        operator: crate::ssa::model::FloatOperator,
        left: Slot,
        right: Option<Slot>,
    },
    CheckedArithmetic {
        operator: CheckedArithmeticOperator,
        left: Slot,
        right: Slot,
    },
    CheckedIntegerConvert {
        operand: Slot,
    },
    IntegerRangeConstruct {
        first: Slot,
        bound: Slot,
        inclusive: bool,
    },
    IntegerRangeContains {
        value: Slot,
        range: Slot,
    },
    IntegerRangeEqual {
        left: Slot,
        right: Slot,
    },
    IntegerRangeSize {
        range: Slot,
    },
    StringClone {
        source: Slot,
    },
    StringCopyBytes {
        source: Slot,
    },
    StringCopySlice {
        source: Slot,
        start: Slot,
        end: Slot,
    },
    Utf8ErrorOffset {
        source: Slot,
    },
    StringByteLength {
        source: Slot,
    },
    StdoutWrite {
        source: Slot,
    },
    StderrWrite {
        source: Slot,
    },
    /// Write a shared byte array to the selected standard stream.
    StreamWriteBytes {
        source: Slot,
        stderr: bool,
    },
    StringByteAt {
        source: Slot,
        index: Slot,
    },
    /// SPEC-0926：路径与字节为 shared loan slot，标量为值 slot。
    File(FileCall<Slot, Slot>),
    /// SPEC-0927：借用的 `NetHandle` 为 shared loan slot，其余为值 slot（`Close` 消费句柄）。
    Net(NetCall<Slot, Slot>),
    PackScopedOwningCallable {
        payload: Slot,
    },
    WrapScopedOwningCallable {
        body: RScopedOwningBody,
    },
    DirectCall {
        callee: FunctionId,
        /// The hidden zeroth operand of a member call.
        receiver: Option<Slot>,
        arguments: Vec<Slot>,
    },
    NullableWrap {
        nullable: SsaTypeId,
        owner: Slot,
    },
    NullableNull {
        nullable: SsaTypeId,
    },
    NullableIsNull {
        owner: Slot,
    },
    NullableLoanIsNull {
        source: Slot,
    },
    NullableTake {
        owner: Slot,
        proof: Slot,
    },
    /// Consumes `fields` (payload field order) into a class payload aggregate.
    AggregateConstruct {
        aggregate: SsaTypeId,
        fields: Vec<Slot>,
    },
    HeapAllocate {
        owner: SsaTypeId,
        payload: Slot,
    },
    /// Copies a Copyable field out through a shared loan of the owner.
    HeapFieldRead {
        receiver: Slot,
        field: usize,
    },
    /// Consumes `payload` into the `variant` of a tagged union.
    TaggedConstruct {
        tagged: SsaTypeId,
        variant: usize,
        payload: Slot,
    },
    TaggedTake {
        owner: Slot,
        variant: usize,
    },
    /// The `Int` discriminant of a tagged value.
    TaggedDiscriminant {
        owner: Slot,
    },
    /// The payload place of `variant`; the flow facts proved the owner holds it.
    TaggedPayloadPlace {
        owner: Slot,
        variant: usize,
    },
    FieldPlace {
        base: Slot,
        field: usize,
    },
    /// Copies a Copyable value out of a place.
    ReadPlace {
        place: Slot,
    },
    /// Replaces the Copyable target of an exclusive loan.
    LoanMutate {
        loan: Slot,
        value: Slot,
    },
    LoanReplace {
        loan: Slot,
        value: Slot,
    },
    /// Projects an active shared loan of an inline aggregate to one field's shared loan.
    SharedFieldLoan {
        base: Slot,
        field: usize,
    },
    /// Projects an active shared loan of a heap class owner to one field's shared loan.
    SharedHeapFieldLoan {
        base: Slot,
        field: usize,
    },
    /// Dereferences an environment field's shared loan of a shared capture to the target's loan.
    SharedReferenceFollow {
        source: Slot,
    },
    /// Copies a Copyable field out of an inline aggregate value.
    AggregateProject {
        aggregate: Slot,
        field: usize,
    },
    /// Copies all fields out of a Copyable inline aggregate value.
    AggregateCopyExplode {
        aggregate: Slot,
    },
    /// Consumes a MoveOnly inline aggregate value into its component values.
    AggregateExplode {
        aggregate: Slot,
    },
    /// Moves `payload` into a fresh `Rc` shared owner.
    SharedAllocate {
        owner: SsaTypeId,
        payload: Slot,
    },
    /// Retains a new strong owner of a shared owner (a value or a loan of one).
    SharedRetain {
        owner: Slot,
    },
    /// The payload place of a shared owner, valid while the owner lives.
    SharedPayloadPlace {
        owner: Slot,
    },
    /// Derive a shared payload loan through a live handle-slot loan.
    SharedPayloadLoan {
        source: Slot,
        boxed: bool,
    },
    /// ADR-0036：以 `value` 初始化一个根槽，结果是槽的根借用。
    SlotOpen {
        value: Slot,
    },
    /// 归还根借用并取出槽中的当前值。
    SlotClose {
        slot: Slot,
    },
    /// thunk 入口取得环境第 `field` 个独占捕获。
    SlotProject {
        environment: Slot,
        field: usize,
    },
    /// Temporary exclusive access to the entire storage of a declared Inout parameter.
    ExclusiveRootReborrow {
        source: Slot,
    },
    /// Narrows an active exclusive loan to a call-scoped shared loan.
    SharedReborrow {
        source: Slot,
    },
    /// 把投影得到的共享 loan 改挂到外层根 loan（SPEC-1381）。
    SharedLoanRebase {
        root: Slot,
        source: Slot,
    },
    /// ADR-0034: the address of a lambda thunk without captures (a function pointer).
    FunctionAddress {
        target: crate::ssa::model::FunctionId,
    },
    /// ADR-0034: a capturing lambda's closure value; captures are loans (shared) or values.
    ClosureConstruct {
        closure: crate::ssa::model::SsaTypeId,
        thunk: crate::ssa::model::FunctionId,
        captures: Vec<Slot>,
    },
    /// ADR-0034: re-borrows a callable loan as a callable view.
    CallableViewOf {
        source: Slot,
    },
    /// ADR-0034: calls through a callable view loan.
    CallableInvokeView {
        view: Slot,
        arguments: Vec<Slot>,
    },
    /// ADR-0034: calls a local callable binding through its shared loan.
    CallableInvoke {
        callable: Slot,
        arguments: Vec<Slot>,
    },
    /// Takes a MoveOnly owner back from its root place after its loans ended.
    RootPlaceTake {
        owner: Slot,
        place: Slot,
    },
    /// Copies a Copyable value into an independent SSA value identity.
    Copy {
        source: Slot,
    },
    /// Commits a new value into an exclusively borrowed root local, returning `[new_owner, old]`.
    RootReplace {
        owner: Slot,
        loan: Slot,
        replacement: Slot,
    },
    /// Swaps two exclusively borrowed root locals, returning `[new_left, new_right]`.
    RootSwap {
        left_owner: Slot,
        right_owner: Slot,
        left_loan: Slot,
        right_loan: Slot,
    },
    /// Replaces one payload field through an exclusive owner loan, dropping the old value.
    HeapFieldReplace {
        receiver: Slot,
        field: usize,
        value: Slot,
    },
    /// Replaces one inline aggregate field through an exclusive owner loan, dropping the old value.
    InlineFieldReplace {
        receiver: Slot,
        field: usize,
        value: Slot,
    },
    BoxUnbox {
        owner: Slot,
    },
    /// SPEC-0918：按值消费无参闭包，启动平台线程。
    ThreadSpawn {
        closure: Slot,
    },
    /// SPEC-0918：按值消费线程句柄并交付结果。
    ThreadJoin {
        thread: Slot,
    },
    /// SPEC-0919：分配共享 channel 状态，结果为 `Channel<T>` 聚合。
    ChannelOpen {
        channel: SsaTypeId,
    },
    /// SPEC-0919：借用发送端（值或借用），按值移入元素。
    ChannelSend {
        sender: Slot,
        value: Slot,
    },
    /// SPEC-0919：借用发送端，得到新的发送端。
    SenderClone {
        sender: Slot,
    },
    /// SPEC-0919：借用接收端，阻塞接收。
    ChannelReceive {
        receiver: Slot,
    },
    /// The heap payload place of a class owner.
    HeapPayloadPlace {
        owner: Slot,
    },
    /// Exchanges one heap class field through an exclusive field loan, returning the old field value.
    HeapFieldExchange {
        owner: Slot,
        field: usize,
        loan: Slot,
        replacement: Slot,
    },
    ExclusiveHeapFieldLoan {
        base: Slot,
        field: usize,
    },
    #[cfg(test)]
    VplInlineFieldLoan {
        base: Slot,
        field: usize,
    },
    /// Store the replacement and return the previous value under a temporary Inout loan.
    InoutExchange {
        loan: Slot,
        replacement: Slot,
    },
    HeapReceiverFieldExchange {
        loan: Slot,
        replacement: Slot,
    },
    /// Consumes `elements` into a sequential container (`Array<T>`, `List<T>`, `MutableList<T>`).
    ContainerConstruct {
        container: SsaTypeId,
        elements: Vec<Slot>,
    },
    /// Reads the element count of a sequential container through a loan or owned value.
    ContainerLength {
        owner: Slot,
    },
    /// Projects the element place at `index` of a sequential container owner or loan.
    ContainerElementPlace {
        owner: Slot,
        index: Slot,
    },
    /// Consumes `owner` and `element`, returning the updated `MutableList<T>` owner.
    ProjectedSwap {
        root: Option<Slot>,
        loans: [Slot; 2],
    },
    ContainerAppend {
        owner: Slot,
        element: Slot,
    },
    /// Consumes the element and writes the updated header through the Inout loan.
    ContainerAppendInout {
        loan: Slot,
        element: Slot,
    },
    /// Mutates an `inout MutableList<T>` header in place through its exclusive loan.
    ContainerMutateInout {
        loan: Slot,
        kind: MutableListMutationKind,
        index: Option<Slot>,
        element: Option<Slot>,
    },
    /// Consumes `owner` and clears all elements, returning the updated `MutableList<T>` owner.
    ContainerClear {
        owner: Slot,
    },
    /// Consumes `owner` and `index`, returning `[removed_element, updated_owner]`.
    ContainerRemoveAt {
        owner: Slot,
        index: Slot,
    },
    /// Consumes `owner`, returning `[first_element, updated_owner]`.
    ContainerRemoveFirst {
        owner: Slot,
    },
    /// Consumes `owner`, returning `[last_element, updated_owner]`.
    ContainerRemoveLast {
        owner: Slot,
    },
    /// Consumes `owner`, `index`, and `element`, returning the updated `MutableList<T>` owner.
    ContainerInsertAt {
        owner: Slot,
        index: Slot,
        element: Slot,
    },
    /// Replaces the element at `index` of a mutable container `owner` with `value`.
    ContainerReplace {
        owner: Slot,
        index: Slot,
        value: Slot,
    },
    /// Swaps elements at `first_index` and `second_index` of a mutable container `owner`.
    ContainerSwap {
        owner: Slot,
        first_index: Slot,
        second_index: Slot,
    },
    /// Statically dispatched synchronous initializer with an explicit loan prefix.
    ContainerGenerate {
        container: SsaTypeId,
        length: Slot,
        initializer: FunctionId,
        arguments: Vec<Slot>,
    },
    /// Generates a runtime-length `Array<T>` or `List<T>` of `length` from `initializer`.
    ContainerGenerateBorrowed {
        container: SsaTypeId,
        length: Slot,
        initializer: Slot,
    },
    /// Constructs an empty `Map<K, V>` or `MutableMap<K, V>`.
    MapConstruct {
        map_type: SsaTypeId,
    },
    /// Consumes a `MutableMap<K, V>` owner into a readonly `Map<K, V>` owner.
    MapConsume {
        owner: Slot,
        map_type: SsaTypeId,
    },
    /// Reads the entry count of a `Map<K, V>` or `MutableMap<K, V>`.
    MapSize {
        owner: Slot,
    },
    /// Tests whether `owner` contains `key`.
    MapContains {
        owner: Slot,
        key: Slot,
    },
    /// Looks up `key` in `owner`, returning a Copyable `$map.result.tX` value.
    MapGet {
        owner: Slot,
        key: Slot,
    },
    /// Extracts the Copyable payload from a `$map.result.tX`, aborting when absent.
    MapResultUnwrap {
        result: Slot,
    },
    /// Consumes `owner`, `key`, and `value`, returning the updated `MutableMap<K, V>`.
    MapPut {
        owner: Slot,
        key: Slot,
        value: Slot,
    },
    /// Consumes `key` and `value`, updating the `MutableMap<K, V>` header through `loan`.
    MapPutInout {
        loan: Slot,
        key: Slot,
        value: Slot,
    },
    /// Consumes `owner` and reads `key`, returning `[updated_owner, removed_result]`.
    MapRemove {
        owner: Slot,
        key: Slot,
    },
    /// Reads `key`, updates the `MutableMap<K, V>` header through `loan`, returning `removed_result`.
    MapRemoveInout {
        loan: Slot,
        key: Slot,
    },
    /// Invokes `action` with a shared loan of the value mapped to `key`, returning a Boolean.
    MapWithValue {
        source: Slot,
        key: Slot,
        action: Slot,
    },
    /// Borrows the value slot mapped to `key` in `source`, aborting when absent.
    MapRequireValue {
        source: Slot,
        key: Slot,
    },
    /// Acquires the initial opaque cursor (`u64`) for iterating `source`.
    MapIterationFirst {
        source: Slot,
    },
    /// Tests whether `cursor` points to a valid entry in `source`.
    MapIterationHasNext {
        source: Slot,
        cursor: Slot,
    },
    /// Advances `cursor` to the next entry in `source`.
    MapIterationNext {
        source: Slot,
        cursor: Slot,
    },
    /// Borrows the key at `cursor` in `source`.
    MapIterationKeyLoan {
        source: Slot,
        cursor: Slot,
    },
    /// Borrows the value at `cursor` in `source`.
    MapIterationValueLoan {
        source: Slot,
        cursor: Slot,
    },
    /// Constructs a `RangeView` `[begin, end)` from `source`, returning `[view, protecting_loan]`.
    RangeConstruct {
        view: SsaTypeId,
        source: Slot,
        begin: Slot,
        end: Slot,
    },
    /// Calls a carrier-returning `RangeView` function, returning `[view, protecting_loan]`.
    RangeCall {
        callee: FunctionId,
        arguments: Vec<Slot>,
        source: Slot,
    },
    /// Reads the element count of a `RangeView` value or shared loan.
    RangeLength {
        view: Slot,
    },
    /// Projects the element place at `index` of a shared `RangeView` loan.
    RangeElementPlace {
        view: Slot,
        index: Slot,
    },
    /// Ends a `RangeView` descriptor `view` and its `source` protecting loan.
    RangeEnd {
        view: Slot,
        source: Slot,
    },
    /// Calls a borrow-returning function, returning its shared result loan.
    BorrowCall {
        callee: FunctionId,
        arguments: Vec<Slot>,
        source: Slot,
    },
}

mod operands;

#[derive(Clone, Copy, Debug)]
pub(super) enum LoanTag {
    Consumer(super::loan_receipt::Tag),
    Receiver(super::receiver_receipt::Tag),
    Named(super::named_receipt::Tag),
    Temporary(super::temporary_receipt::Tag),
    Binding(super::binding_receipt::Tag),
    AuxBinding(super::aux_binding_receipt::Tag),
    DistinctAux(super::distinct_aux_receipt::Tag),
    LaterAux(super::later_aux_receipt::Tag),
    AuxiliarySequence(super::auxiliary_sequence_receipt::Tag),
    InterleavedAux(super::interleaved_aux_receipt::Tag),
    MultiBinding(super::multi_binding_receipt::Tag),
    Child(super::child_receipt::Tag),
    Forward(super::forward_receipt::Tag),
    Branch(super::branch_receipt::Tag),
    Nested(super::nested_receipt::Tag),
    Bounded(super::bounded_receipt::Tag),
    Single(super::single_receipt::Tag),
    Multi(super::multi_receipt::Tag),
}

#[derive(Clone, Debug)]
pub(super) struct RStmt {
    pub(super) loop_tag: Option<super::loop_receipt::Tag>,
    pub(super) fresh_loop_tag: Option<(usize, super::fresh_loop_receipt::Tag)>,
    pub(super) loan_tag: Option<LoanTag>,
    pub(super) op: ROp,
    pub(super) results: Vec<Slot>,
    pub(super) span: Span,
}

#[derive(Clone, Debug, Default)]
pub(super) struct RBlock {
    pub(super) has_predecessor: bool,
    pub(super) statements: Vec<RStmt>,
    pub(super) terminator: Option<(RTerm, Span)>,
    /// A source condition folded into a single-successor terminator.
    pub(super) folded_condition: bool,
    /// Set for a `NullBranch` non-null target: the proof view defined on entry.
    pub(super) view: Option<Slot>,
    /// Source of the construct this block joins; the function span when unset.
    pub(super) origin: Option<Span>,
    /// Carrier slots pinned as live-in on entry to this block.
    pub(super) pinned: Vec<Slot>,
    /// These two nullable When successors retain one common carried-column layout.
    pub(super) carry_sibling: Option<BlockRef>,
    /// Keep a loop header block separate from its single entry predecessor.
    pub(super) preserve_header: bool,
}

/// Block 0 is the function entry; `parameters` are defined there.
#[derive(Clone, Debug, Default)]
pub(super) struct RefinedBody {
    pub(super) narrow_writer: super::narrow_writer_wrapper::Slots,
    #[cfg(test)]
    pub(super) vpl_formations: std::collections::BTreeMap<Slot, super::emit::vpl01::Planned>,
    #[cfg(test)]
    pub(super) vpl_issued: std::collections::BTreeMap<
        lang_frontend::type_checking::UnitExpressionId,
        super::emit::vpl01::IssuedSlots,
    >,
    pub(super) scoped_snapshot_formations:
        std::collections::BTreeMap<Slot, super::emit::scoped_snapshot_origin::Planned>,
    pub(super) child_cycle_plans: super::child_cycle_receipt::Plans,
    pub(super) nested_body_plans: super::nested_body_receipt::Plans,
    pub(super) nested_resume_plans: super::nested_resume_receipt::Plans,
    pub(super) nested_exit_plans: super::nested_exit_receipt::Plans,
    pub(super) owner_bridge_plans: super::control_bridge_receipt::Plans,
    pub(super) loop_plans: super::loop_receipt::Plans,
    pub(super) fresh_loop_plans: super::fresh_loop_receipt::Plans,
    pub(super) arm_loop_plans: super::arm_loop_receipt::Plans,
    pub(super) arm_loop_required: Vec<UnitLoopBranchNoCarryFact>,
    pub(super) arm_composed_prefix_required: Vec<UnitLoopPrefixCounterBreakFact>,
    pub(super) arm_prefix_required: Vec<UnitLoopBreakPrefixFact>,
    pub(super) arm_break_required: Vec<UnitLoopBreakBranchNoCarryFact>,
    pub(super) arm_counter_break_required: Vec<UnitLoopCounterBreakBranchNoCarryFact>,
    pub(super) arm_counter_required: Vec<UnitLoopCounterBranchNoCarryFact>,
    pub(super) loan_plans: super::loan_receipt::Plans,
    pub(super) receiver_plans: super::receiver_receipt::Plans,
    pub(super) named_plans: super::named_receipt::Plans,
    pub(super) temporary_plans: super::temporary_receipt::Plans,
    pub(super) binding_plans: super::binding_receipt::Plans,
    pub(super) aux_binding_plans: super::aux_binding_receipt::Plans,
    pub(super) distinct_aux_plans: super::distinct_aux_receipt::Plans,
    pub(super) later_aux_plans: super::later_aux_receipt::Plans,
    pub(super) auxiliary_sequence_plans: super::auxiliary_sequence_receipt::Plans,
    pub(super) interleaved_aux_plans: super::interleaved_aux_receipt::Plans,
    pub(super) multi_binding_plans: super::multi_binding_receipt::Plans,
    pub(super) forward_plans: super::forward_receipt::Plans,
    pub(super) branch_plans: super::branch_receipt::Plans,
    pub(super) nested_plans: super::nested_receipt::Plans,
    pub(super) bounded_plans: super::bounded_receipt::Plans,
    pub(super) single_plans: super::single_receipt::Plans,
    pub(super) multi_plans: super::multi_receipt::Plans,
    pub(super) child_plans: super::child_receipt::Plans,
    pub(super) slots: Vec<EntityType>,
    pub(super) blocks: Vec<RBlock>,
    pub(super) parameters: Vec<Slot>,
    pub(super) debug_locals: Vec<(String, Slot, Option<u32>, Span)>,
}

impl RefinedBody {
    pub(super) fn slot(&mut self, ty: EntityType) -> Slot {
        self.slots.push(ty);
        Slot(self.slots.len() - 1)
    }

    pub(super) fn block(&mut self) -> BlockRef {
        self.blocks.push(RBlock::default());
        BlockRef(self.blocks.len() - 1)
    }
}

impl ROp {
    /// SPEC-0962：String 排序运算符的 refined operation；其余运算符不属于 String 排序。
    pub(super) fn string_order(
        operator: lang_frontend::parser::BinaryOperator,
        left: Slot,
        right: Slot,
        span: Span,
    ) -> Result<Self, crate::ssa::LoweringError> {
        use lang_frontend::parser::BinaryOperator;
        let operator = match operator {
            BinaryOperator::Less => ComparisonOperator::LessThan,
            BinaryOperator::LessEqual => ComparisonOperator::LessThanOrEqual,
            BinaryOperator::Greater => ComparisonOperator::GreaterThan,
            BinaryOperator::GreaterEqual => ComparisonOperator::GreaterThanOrEqual,
            _ => {
                return Err(crate::ssa::lowering_support::error(
                    crate::ssa::LoweringErrorKind::UnsupportedNode,
                    span,
                ));
            }
        };
        Ok(Self::StringCompare {
            operator,
            left,
            right,
        })
    }
}
