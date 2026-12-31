//! SSA operation 与显式 operand 枚举合同。
use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Operation {
    Constant(ScalarConstant),
    /// 编译器封闭的 UTF-8 stdout 行输出；bytes 必须以 `\n` 结尾。
    #[allow(dead_code, reason = "retained verifier operation and fixture contract")]
    PrintLiteral {
        bytes: Vec<u8>,
    },
    /// 以已解码 UTF-8 bytes 创建普通 String owner。
    StringLiteral {
        string: SsaTypeId,
        bytes: Vec<u8>,
    },
    /// Format a Boolean, Char, or supported integer into an independent String owner.
    StringFromScalar {
        scalar: ValueId,
    },
    /// Consumes the interpolation accumulator while borrowing the next fragment.
    StringAppend {
        owner: ValueId,
        fragment: EntityId,
    },
    /// 读取两个 String view 并创建新的唯一 owner，不消费具名 operand。
    StringConcat {
        left: EntityId,
        right: EntityId,
    },
    /// 深拷贝 active shared String loan，产生独立的唯一 owner。
    StringClone {
        source: LoanId,
    },
    /// Read the byte count from an active shared String loan as a Koven Int.
    StringByteLength {
        source: LoanId,
    },
    /// Write an active shared String loan to stdout and return the internal status as Int.
    StdoutWrite {
        source: LoanId,
    },
    /// SPEC-0878: write an active shared String loan to stderr; same status contract as stdout.
    StderrWrite {
        source: LoanId,
    },
    /// Write a shared byte array to the selected standard stream.
    StreamWriteBytes {
        source: LoanId,
        stderr: bool,
    },
    /// Read one byte after checking the signed Int index; invalid indices Abort.
    StringByteAt {
        source: LoanId,
        index: ValueId,
    },
    /// SPEC-0926: `koven.io.File` host primitive; String/bytes operands are shared loans.
    File(FileCall<LoanId, ValueId>),
    /// SPEC-0927: `koven.net` host primitive; a borrowed `NetHandle` is a shared loan,
    /// `Close` consumes its handle value.
    Net(NetCall<LoanId, ValueId>),
    /// Strictly scan an active shared Array<UByte> loan; -1 means valid UTF-8.
    Utf8ErrorOffset {
        source: LoanId,
    },
    /// Validate and copy a shared Array<UByte> into an independent String owner.
    StringCopyBytes {
        source: LoanId,
    },
    /// Copy a checked half-open scalar-aligned String byte range into a fresh owner.
    StringCopySlice {
        source: LoanId,
        start: ValueId,
        end: ValueId,
    },
    /// Compare String views by UTF-8 bytes. Nullable String views compare equal
    /// without reading bytes only when both are absent.
    StringEqual {
        left: EntityId,
        right: EntityId,
    },
    /// Guide 03 equality through two `Box<T>` or sequential container loans.
    StructuralEqual([LoanId; 2]),
    /// SPEC-0962：按 UTF-8 字节序列字典序比较两个非空 String view（Guide 03），只承载
    /// `<`/`<=`/`>`/`>=`，结果为 Boolean。
    StringCompare {
        operator: ComparisonOperator,
        left: EntityId,
        right: EntityId,
    },
    /// 读取 active shared loan，输出全部 String bytes 后追加换行。
    PrintString {
        value: LoanId,
    },
    /// SPEC-0033 的低层 primitive；算术变体只允许在范围证明后使用。
    /// 源语言 `+`/`-`/`*` 必须先 lower 为 `CheckedArithmetic`。
    Binary {
        operator: BinaryOperator,
        left: ValueId,
        right: ValueId,
    },
    /// Width-preserving IEEE floating arithmetic. Negation has no right operand.
    FloatArithmetic {
        operator: crate::ssa::model::FloatOperator,
        left: ValueId,
        right: Option<ValueId>,
    },
    /// 返回算术结果与失败标志。失败边不得交付该结果，默认运算符转入
    /// `Abort`，可恢复运算交付空值。
    CheckedArithmetic {
        operator: CheckedArithmeticOperator,
        left: ValueId,
        right: ValueId,
    },
    /// Returns target-typed value and Boolean failure. Failed values have no semantic value.
    /// Bounds use the original mathematical operand; the caller handles the failure flag.
    CheckedIntegerConvert {
        operand: ValueId,
    },
    /// Pure registered numeric Range value; inclusive or half-open upper endpoint.
    IntegerRangeConstruct {
        first: ValueId,
        bound: ValueId,
        inclusive: bool,
    },
    IntegerRangeContains {
        value: ValueId,
        range: ValueId,
    },
    IntegerRangeEqual {
        left: ValueId,
        right: ValueId,
    },
    /// SPEC-1407: element count of an `IntRange` or `LongRange`; aborts on endpoint-width overflow.
    IntegerRangeSize {
        range: ValueId,
    },
    /// Exact-width integer operations; shift counts are masked by width - 1.
    IntegerBitwise {
        operator: IntegerBitwiseOperator,
        left: ValueId,
        right: ValueId,
    },
    /// Bitwise inversion within the integer operand/result width.
    IntegerNot {
        operand: ValueId,
    },
    Compare {
        operator: ComparisonOperator,
        left: ValueId,
        right: ValueId,
    },
    BooleanNot {
        operand: ValueId,
    },
    DirectCall {
        callee: FunctionId,
        /// instance call 的隐藏第零操作数；普通函数调用为 `None`。
        receiver: Option<EntityId>,
        arguments: Vec<EntityId>,
    },
    FunctionAddress {
        target: FunctionId,
    },
    /// 普通只读借用调用，结果依赖唯一的 shared 来源。
    BorrowCall {
        callee: FunctionId,
        arguments: Vec<EntityId>,
        source: LoanId,
    },
    RangeConstruct {
        view: SsaTypeId,
        source: LoanId,
        begin: ValueId,
        end: ValueId,
    },
    RangeCall {
        callee: FunctionId,
        arguments: Vec<EntityId>,
        source: LoanId,
    },
    RangeLength {
        view: EntityId,
    },
    /// A read-only element place depends on the actual descriptor metadata loan.
    RangeElementPlace {
        view: LoanId,
        index: ValueId,
    },
    RangeEnd {
        view: ValueId,
        source: LoanId,
    },
    ClosureConstruct {
        closure: SsaTypeId,
        thunk: FunctionId,
        captures: Vec<ClosureCaptureOperand>,
    },
    PackScopedOwningCallable {
        payload: ValueId,
    },
    WrapScopedOwningCallable {
        body: ScopedOwningBody,
    },
    CallableInvoke {
        callable: ValueId,
        arguments: Vec<EntityId>,
    },
    /// SPEC-0918：按值消费无参闭包（或函数指针），在新的平台线程上执行（ADR-0045 第 2 层）。
    ThreadSpawn {
        closure: ValueId,
    },
    /// SPEC-0918：按值消费线程句柄，等待其结束并交付结果（结果为 Unit 时无 SSA 结果）。
    ThreadJoin {
        thread: ValueId,
    },
    /// SPEC-0919：分配共享 channel 状态，结果为 `Channel<T>` 聚合 `{Sender<T>, Receiver<T>}`。
    ChannelOpen {
        channel: SsaTypeId,
    },
    /// SPEC-0919：借用发送端，按值移入 `value`；接收端已析构时析构 `value` 并得到 false。
    ChannelSend {
        sender: EntityId,
        value: ValueId,
    },
    /// SPEC-0919：借用发送端，增加发送端计数并得到新的发送端。
    SenderClone {
        sender: EntityId,
    },
    /// SPEC-0919：借用接收端，阻塞到收到值，或全部发送端已析构且队列为空时得到 null。
    ChannelReceive {
        receiver: EntityId,
    },
    /// Re-borrows a shared loan of a function pointer or concrete closure as a callable view
    /// loan (ADR-0034); the view depends on `source` like a shared reborrow.
    CallableViewOf {
        source: LoanId,
    },
    /// Calls through a callable view loan; reads, never consumes, the borrowed callable.
    CallableInvokeView {
        view: LoanId,
        arguments: Vec<EntityId>,
    },
    AggregateConstruct {
        aggregate: SsaTypeId,
        fields: Vec<ValueId>,
    },
    AggregateProject {
        aggregate: ValueId,
        field: usize,
    },
    AggregateExplode {
        aggregate: ValueId,
    },
    AggregateCopyExplode {
        aggregate: ValueId,
    },
    TaggedConstruct {
        tagged: SsaTypeId,
        variant: usize,
        payload: ValueId,
    },
    TaggedPayloadPlace {
        owner: ValueId,
        variant: usize,
    },
    TaggedTake {
        owner: ValueId,
        variant: usize,
    },
    TaggedDiscriminant {
        owner: ValueId,
    },
    /// Shared payload loan from the exact true discriminant edge.
    SharedTaggedPayloadLoan {
        base: LoanId,
        variant: usize,
    },
    /// Observe the discriminant in existing shared tagged storage without copying its payload.
    BorrowedTaggedDiscriminant {
        source: LoanId,
    },
    HeapAllocate {
        owner: SsaTypeId,
        payload: ValueId,
    },
    HeapPayloadPlace {
        owner: ValueId,
    },
    /// Transfers the payload out of an intrinsic Box and frees the outer allocation.
    BoxUnbox {
        owner: ValueId,
    },
    /// Read one Copyable payload field through an active heap-owner receiver loan.
    HeapFieldRead {
        receiver: LoanId,
        field: usize,
    },
    /// Replace one payload field through an active exclusive heap-owner receiver loan.
    /// MoveOnly fields implicitly drop the old value before committing the replacement.
    HeapFieldReplace {
        receiver: LoanId,
        field: usize,
        value: ValueId,
    },
    /// Exchange one direct payload field under its exact exclusive field loan.
    /// Consumes the loan and replacement, returns the old field value, and preserves owner.
    /// No drop or observable uninitialized state occurs during this ownership commit.
    HeapFieldExchange {
        owner: ValueId,
        field: usize,
        loan: LoanId,
        replacement: ValueId,
    },
    /// Exchange through an exclusive loan of a direct field of the current receiver.
    /// Ends the field loan, consumes the replacement, and yields the previous field value.
    /// Store the replacement and return the previous value under a temporary Inout loan.
    InoutExchange {
        loan: LoanId,
        replacement: ValueId,
    },
    HeapReceiverFieldExchange {
        loan: LoanId,
        replacement: ValueId,
    },
    /// Replace one field of an inline aggregate through an active exclusive receiver loan.
    /// MoveOnly fields implicitly drop the old value before committing the replacement.
    InlineFieldReplace {
        receiver: LoanId,
        field: usize,
        value: ValueId,
    },
    SharedAllocate {
        owner: SsaTypeId,
        payload: ValueId,
    },
    SharedRetain {
        owner: EntityId,
    },
    SharedPayloadPlace {
        owner: EntityId,
    },
    /// Borrow a Box payload through a live shared loan to its handle slot.
    SharedHeapPayloadLoan {
        source: LoanId,
    },
    /// Borrow a shared owner's payload through the live handle-slot loan.
    SharedPayloadLoan {
        source: LoanId,
    },
    NullableWrap {
        nullable: SsaTypeId,
        owner: ValueId,
    },
    NullableNull {
        nullable: SsaTypeId,
    },
    NullableIsNull {
        owner: ValueId,
    },
    NullableLoanIsNull {
        source: LoanId,
    },
    NullableTake {
        owner: ValueId,
        proof: LoanId,
    },
    ContainerConstruct {
        container: SsaTypeId,
        elements: Vec<ValueId>,
    },
    /// Static initializer. A nonempty loan prefix is followed by a borrowed Int
    /// index. The capture-free form retains its original by-value index.
    ContainerGenerate {
        container: SsaTypeId,
        length: ValueId,
        initializer: FunctionId,
        arguments: Vec<EntityId>,
    },
    /// Synchronously read a shared callable loan without transferring its owner.
    ContainerGenerateBorrowed {
        container: SsaTypeId,
        length: ValueId,
        initializer: LoanId,
    },
    ContainerLength {
        owner: EntityId,
    },
    ContainerElementPlace {
        owner: EntityId,
        index: ValueId,
    },
    /// Atomically exchange two projected places, or one projection and a local root.
    /// With a root, the first loan covers that exact root and the sole result is its new value.
    ProjectedSwap {
        root: Option<ValueId>,
        loans: [LoanId; 2],
    },
    ContainerAppend {
        owner: ValueId,
        element: ValueId,
    },
    /// Append an owned element and write the updated header through an Inout parameter loan.
    ContainerAppendInout {
        loan: LoanId,
        element: ValueId,
    },
    /// Mutate an `inout MutableList<T>` header in place through its exclusive parameter loan.
    ContainerMutateInout {
        loan: LoanId,
        kind: MutableListMutationKind,
        index: Option<ValueId>,
        element: Option<ValueId>,
    },
    ContainerClear {
        owner: ValueId,
    },
    ContainerRemoveAt {
        owner: ValueId,
        index: ValueId,
    },
    ContainerRemoveFirst {
        owner: ValueId,
    },
    ContainerRemoveLast {
        owner: ValueId,
    },
    ContainerInsertAt {
        owner: ValueId,
        index: ValueId,
        element: ValueId,
    },
    ContainerReplace {
        owner: ValueId,
        index: ValueId,
        value: ValueId,
    },
    ContainerSwap {
        owner: EntityId,
        first_index: ValueId,
        second_index: ValueId,
    },
    /// Snapshot the first insertion-chain slot as a target-independent unsigned 64-bit cursor.
    MapIterationFirst {
        source: LoanId,
    },
    MapIterationHasNext {
        source: LoanId,
        cursor: ValueId,
    },
    /// Advance only after both component loans and their descendants have ended.
    MapIterationNext {
        source: LoanId,
        cursor: ValueId,
    },
    MapIterationKeyLoan {
        source: LoanId,
        cursor: ValueId,
    },
    MapIterationValueLoan {
        source: LoanId,
        cursor: ValueId,
    },
    MapConstruct {
        map_type: SsaTypeId,
    },
    /// Transfer a MutableMap owner into the same-K/V readonly Map owner.
    MapConsume {
        owner: ValueId,
        map_type: SsaTypeId,
    },
    MapSize {
        owner: EntityId,
    },
    MapContains {
        owner: EntityId,
        key: EntityId,
    },
    /// 返回真实 V 槽位的 shared loan；缺失 Abort，不复制或移动 V。
    MapRequireValue {
        source: LoanId,
        key: EntityId,
    },
    /// 同步 scoped callback；真实 receiver/key/action loan 仅活过该调用。
    MapWithValue {
        source: LoanId,
        key: EntityId,
        action: LoanId,
    },
    MapGet {
        owner: EntityId,
        key: EntityId,
    },
    /// Copyable 查询结果的受检提取；缺失时 Abort，不发布第二个 owner。
    MapResultUnwrap {
        result: ValueId,
    },
    MapPut {
        owner: ValueId,
        key: ValueId,
        value: ValueId,
    },
    MapPutInout {
        loan: LoanId,
        key: ValueId,
        value: ValueId,
    },
    MapRemove {
        owner: ValueId,
        key: EntityId,
    },
    MapRemoveInout {
        loan: LoanId,
        key: EntityId,
    },
    FieldPlace {
        base: PlaceId,
        field: usize,
    },
    /// Project an active shared aggregate loan to one shared field loan.
    SharedFieldLoan {
        base: LoanId,
        field: usize,
    },
    #[cfg(test)]
    PrivateExclusiveInlineFieldLoan(definition::PrivateInlineProjection),
    /// Project a shared heap-owner loan, or the current Inout receiver, to a shared field.
    SharedHeapFieldLoan {
        base: LoanId,
        field: usize,
    },
    /// Project one exclusive field loan from the current Inout heap receiver.
    ExclusiveHeapFieldLoan {
        base: LoanId,
        field: usize,
    },
    /// ADR-0036：独占闭包捕获的持久根槽。
    CaptureSlot(CaptureSlot),
    /// Temporary exclusive access to the entire storage of a declared Inout parameter.
    ExclusiveRootReborrow {
        source: LoanId,
    },
    /// Reborrow the same storage as shared. A String may also use its niche String? view.
    SharedReborrow {
        source: LoanId,
    },
    /// Re-attach a shared projection to the enclosing shared loan it was derived from (SPEC-1381).
    /// The result names the same storage as `source` but depends only on `root`.
    #[allow(dead_code, reason = "SPEC-1381 lowering is a later step")]
    SharedLoanRebase {
        root: LoanId,
        source: LoanId,
    },
    /// Follow a shared reference slot to a shared target view within its parent loan's extent.
    SharedReferenceFollow {
        source: LoanId,
    },
    Copy {
        source: ValueId,
    },
    #[allow(dead_code, reason = "retained verifier operation and fixture contract")]
    Consume {
        owner: ValueId,
    },
    RootPlace {
        owner: ValueId,
    },
    /// Take one MoveOnly owner back from its direct root place after all loans end.
    RootPlaceTake {
        owner: ValueId,
        place: PlaceId,
    },
    /// Atomically replace an owned root under its active exclusive loan.
    /// Results are the new root identity followed by the detached old value; the loan ends.
    RootReplace {
        owner: ValueId,
        loan: LoanId,
        replacement: ValueId,
    },
    /// Atomically exchange two disjoint owned roots and end both exclusive loans.
    /// Results are the new identities in the same order as `owners`.
    RootSwap {
        owners: [ValueId; 2],
        loans: [LoanId; 2],
    },
    BorrowBegin {
        place: PlaceId,
        kind: LoanKind,
    },
    BorrowEnd {
        loan: LoanId,
    },
    Read {
        source: PlaceAccess,
    },
    #[allow(dead_code, reason = "retained verifier operation and fixture contract")]
    Mutate {
        place: PlaceId,
        value: ValueId,
    },
    /// Replace the whole Copyable target of an active exclusive loan (an `Inout` binding);
    /// ADR-0016 lets the loan holder modify the target through `PlaceAccess::Loan`.
    LoanMutate {
        loan: LoanId,
        value: ValueId,
    },
    /// Drop the old MoveOnly value and install the replacement under an exclusive loan.
    /// The loan remains active and the caller's place remains initialized.
    LoanReplace {
        loan: LoanId,
        value: ValueId,
    },
    Drop {
        owner: ValueId,
    },
}

impl Operation {
    pub(crate) fn entities(&self) -> Vec<EntityId> {
        match self {
            Self::FloatArithmetic { left, right, .. } => std::iter::once(*left)
                .chain(*right)
                .map(EntityId::Value)
                .collect(),
            Self::Constant(_)
            | Self::PrintLiteral { .. }
            | Self::StringLiteral { .. }
            | Self::NullableNull { .. }
            | Self::ChannelOpen { .. } => Vec::new(),
            Self::ChannelSend { sender, value } => vec![*sender, EntityId::Value(*value)],
            Self::SenderClone { sender: endpoint }
            | Self::ChannelReceive { receiver: endpoint } => {
                vec![*endpoint]
            }
            Self::StringFromScalar { scalar } => vec![EntityId::Value(*scalar)],
            Self::StringAppend { owner, fragment } => vec![EntityId::Value(*owner), *fragment],
            Self::StringConcat { left, right }
            | Self::StringEqual { left, right }
            | Self::StringCompare { left, right, .. } => {
                vec![*left, *right]
            }
            Self::StructuralEqual(loans) => loans.map(EntityId::Loan).to_vec(),
            Self::StringCopySlice { source, start, end } => vec![
                EntityId::Loan(*source),
                EntityId::Value(*start),
                EntityId::Value(*end),
            ],
            Self::PrintString { value } => vec![EntityId::Loan(*value)],
            Self::StringClone { source }
            | Self::StringByteLength { source }
            | Self::StdoutWrite { source }
            | Self::StderrWrite { source }
            | Self::StreamWriteBytes { source, .. }
            | Self::Utf8ErrorOffset { source }
            | Self::StringCopyBytes { source } => {
                vec![EntityId::Loan(*source)]
            }
            Self::StringByteAt { source, index } => {
                vec![EntityId::Loan(*source), EntityId::Value(*index)]
            }
            Self::File(call) => call
                .path()
                .into_iter()
                .chain(call.bytes())
                .map(EntityId::Loan)
                .chain(call.values().into_iter().map(EntityId::Value))
                .collect(),
            Self::Net(call) => call
                .loans()
                .into_iter()
                .map(EntityId::Loan)
                .chain(call.values().into_iter().map(EntityId::Value))
                .collect(),
            Self::Binary { left, right, .. }
            | Self::CheckedArithmetic { left, right, .. }
            | Self::IntegerBitwise { left, right, .. }
            | Self::Compare { left, right, .. } => {
                vec![EntityId::Value(*left), EntityId::Value(*right)]
            }
            Self::IntegerRangeConstruct { first, bound, .. } => {
                vec![EntityId::Value(*first), EntityId::Value(*bound)]
            }
            Self::IntegerRangeContains { value, range } => {
                vec![EntityId::Value(*value), EntityId::Value(*range)]
            }
            Self::IntegerRangeEqual { left, right } => {
                vec![EntityId::Value(*left), EntityId::Value(*right)]
            }
            Self::IntegerRangeSize { range } => vec![EntityId::Value(*range)],
            Self::DirectCall {
                receiver,
                arguments,
                ..
            } => receiver
                .iter()
                .copied()
                .chain(arguments.iter().copied())
                .collect(),
            Self::FunctionAddress { .. } => Vec::new(),
            Self::CaptureSlot(slot) => vec![slot.operand()],
            Self::BorrowCall {
                arguments, source, ..
            }
            | Self::RangeCall {
                arguments, source, ..
            } => {
                let mut entities = arguments.clone();
                entities.push(EntityId::Loan(*source));
                entities
            }
            Self::RangeConstruct {
                source, begin, end, ..
            } => vec![
                EntityId::Loan(*source),
                EntityId::Value(*begin),
                EntityId::Value(*end),
            ],
            Self::RangeLength { view } => vec![*view],
            Self::RangeElementPlace { view, index } => {
                vec![EntityId::Loan(*view), EntityId::Value(*index)]
            }
            Self::RangeEnd { view, source } => {
                vec![EntityId::Value(*view), EntityId::Loan(*source)]
            }
            Self::ClosureConstruct { captures, .. } => captures
                .iter()
                .map(|capture| match capture {
                    ClosureCaptureOperand::Shared(loan)
                    | ClosureCaptureOperand::Exclusive(loan) => EntityId::Loan(*loan),
                    ClosureCaptureOperand::Owned(value) => EntityId::Value(*value),
                })
                .collect(),
            Self::PackScopedOwningCallable { payload } => vec![EntityId::Value(*payload)],
            Self::WrapScopedOwningCallable { body } => vec![EntityId::Value(body.payload())],
            Self::CallableInvoke {
                callable,
                arguments,
            } => {
                let mut entities = vec![EntityId::Value(*callable)];
                entities.extend(arguments.iter().copied());
                entities
            }
            Self::CallableViewOf { source } => vec![EntityId::Loan(*source)],
            Self::CallableInvokeView { view, arguments } => {
                let mut entities = vec![EntityId::Loan(*view)];
                entities.extend(arguments.iter().copied());
                entities
            }
            Self::AggregateConstruct { fields, .. } => {
                fields.iter().copied().map(EntityId::Value).collect()
            }
            Self::AggregateProject { aggregate, .. }
            | Self::AggregateExplode { aggregate }
            | Self::AggregateCopyExplode { aggregate }
            | Self::HeapPayloadPlace { owner: aggregate }
            | Self::BoxUnbox { owner: aggregate }
            | Self::ThreadSpawn { closure: aggregate }
            | Self::ThreadJoin { thread: aggregate } => {
                vec![EntityId::Value(*aggregate)]
            }
            Self::HeapFieldRead { receiver, .. } => vec![EntityId::Loan(*receiver)],
            Self::HeapFieldReplace {
                receiver, value, ..
            }
            | Self::InlineFieldReplace {
                receiver, value, ..
            } => vec![EntityId::Loan(*receiver), EntityId::Value(*value)],
            Self::HeapFieldExchange {
                owner,
                loan,
                replacement,
                ..
            } => vec![
                EntityId::Value(*owner),
                EntityId::Loan(*loan),
                EntityId::Value(*replacement),
            ],
            Self::HeapReceiverFieldExchange { loan, replacement }
            | Self::InoutExchange { loan, replacement } => {
                vec![EntityId::Loan(*loan), EntityId::Value(*replacement)]
            }
            Self::SharedRetain { owner } | Self::SharedPayloadPlace { owner } => vec![*owner],
            Self::NullableWrap { owner, .. } | Self::NullableIsNull { owner } => {
                vec![EntityId::Value(*owner)]
            }
            Self::NullableLoanIsNull { source } => vec![EntityId::Loan(*source)],
            Self::NullableTake { owner, proof } => {
                vec![EntityId::Value(*owner), EntityId::Loan(*proof)]
            }
            Self::TaggedConstruct { payload, .. } => vec![EntityId::Value(*payload)],
            Self::TaggedPayloadPlace { owner, .. }
            | Self::TaggedTake { owner, .. }
            | Self::TaggedDiscriminant { owner } => vec![EntityId::Value(*owner)],
            Self::BorrowedTaggedDiscriminant { source } => vec![EntityId::Loan(*source)],
            Self::HeapAllocate { payload, .. } => vec![EntityId::Value(*payload)],
            Self::SharedAllocate { payload, .. } => vec![EntityId::Value(*payload)],
            Self::ContainerConstruct { elements, .. } => {
                elements.iter().copied().map(EntityId::Value).collect()
            }
            Self::ContainerGenerate {
                length, arguments, ..
            } => std::iter::once(EntityId::Value(*length))
                .chain(arguments.iter().copied())
                .collect(),
            Self::ContainerGenerateBorrowed {
                length,
                initializer,
                ..
            } => {
                vec![EntityId::Value(*length), EntityId::Loan(*initializer)]
            }
            Self::ContainerLength { owner } => vec![*owner],
            Self::ProjectedSwap { root, loans } => root
                .iter()
                .copied()
                .map(EntityId::Value)
                .chain(loans.map(EntityId::Loan))
                .collect(),
            Self::ContainerElementPlace { owner, index } => vec![*owner, EntityId::Value(*index)],
            Self::ContainerAppend { owner, element } => {
                vec![EntityId::Value(*owner), EntityId::Value(*element)]
            }
            Self::ContainerAppendInout { loan, element } => {
                vec![EntityId::Loan(*loan), EntityId::Value(*element)]
            }
            Self::ContainerMutateInout {
                loan,
                index,
                element,
                ..
            } => std::iter::once(EntityId::Loan(*loan))
                .chain(index.iter().copied().map(EntityId::Value))
                .chain(element.iter().copied().map(EntityId::Value))
                .collect(),
            Self::ContainerClear { owner } => vec![EntityId::Value(*owner)],
            Self::ContainerRemoveAt { owner, index } => {
                vec![EntityId::Value(*owner), EntityId::Value(*index)]
            }
            Self::ContainerRemoveFirst { owner } => vec![EntityId::Value(*owner)],
            Self::ContainerRemoveLast { owner } => vec![EntityId::Value(*owner)],
            Self::ContainerInsertAt {
                owner,
                index,
                element,
            } => vec![
                EntityId::Value(*owner),
                EntityId::Value(*index),
                EntityId::Value(*element),
            ],
            Self::ContainerReplace {
                owner,
                index,
                value,
            } => vec![
                EntityId::Value(*owner),
                EntityId::Value(*index),
                EntityId::Value(*value),
            ],
            Self::ContainerSwap {
                owner,
                first_index,
                second_index,
            } => vec![
                *owner,
                EntityId::Value(*first_index),
                EntityId::Value(*second_index),
            ],
            Self::MapIterationFirst { source } => vec![EntityId::Loan(*source)],
            Self::MapIterationHasNext { source, cursor }
            | Self::MapIterationNext { source, cursor }
            | Self::MapIterationKeyLoan { source, cursor }
            | Self::MapIterationValueLoan { source, cursor } => {
                vec![EntityId::Loan(*source), EntityId::Value(*cursor)]
            }
            Self::MapConstruct { .. } => Vec::new(),
            Self::MapConsume { owner, .. } => vec![EntityId::Value(*owner)],
            Self::MapSize { owner } => vec![*owner],
            Self::MapContains { owner, key } => vec![*owner, *key],
            Self::MapWithValue {
                source,
                key,
                action,
            } => vec![EntityId::Loan(*source), *key, EntityId::Loan(*action)],
            Self::MapGet { owner, key } => vec![*owner, *key],
            Self::MapRequireValue { source, key } => vec![EntityId::Loan(*source), *key],
            Self::MapResultUnwrap { result } => vec![EntityId::Value(*result)],
            Self::MapPut { owner, key, value } => vec![
                EntityId::Value(*owner),
                EntityId::Value(*key),
                EntityId::Value(*value),
            ],
            Self::MapPutInout { loan, key, value } => vec![
                EntityId::Loan(*loan),
                EntityId::Value(*key),
                EntityId::Value(*value),
            ],
            Self::MapRemove { owner, key } => {
                vec![EntityId::Value(*owner), *key]
            }
            Self::MapRemoveInout { loan, key } => vec![EntityId::Loan(*loan), *key],
            Self::FieldPlace { base, .. } => vec![EntityId::Place(*base)],
            Self::SharedTaggedPayloadLoan { base, .. }
            | Self::SharedFieldLoan { base, .. }
            | Self::SharedHeapFieldLoan { base, .. }
            | Self::ExclusiveHeapFieldLoan { base, .. } => {
                vec![EntityId::Loan(*base)]
            }
            #[cfg(test)]
            Self::PrivateExclusiveInlineFieldLoan(projection) => projection.entities(),
            Self::SharedLoanRebase { root, source } => {
                vec![EntityId::Loan(*root), EntityId::Loan(*source)]
            }
            Self::SharedReborrow { source }
            | Self::ExclusiveRootReborrow { source }
            | Self::SharedReferenceFollow { source }
            | Self::SharedHeapPayloadLoan { source }
            | Self::SharedPayloadLoan { source } => {
                vec![EntityId::Loan(*source)]
            }
            Self::BooleanNot { operand }
            | Self::IntegerNot { operand }
            | Self::CheckedIntegerConvert { operand } => {
                vec![EntityId::Value(*operand)]
            }
            Self::Copy { source } => vec![EntityId::Value(*source)],
            Self::Consume { owner } | Self::RootPlace { owner } | Self::Drop { owner } => {
                vec![EntityId::Value(*owner)]
            }
            Self::RootPlaceTake { owner, place } => {
                vec![EntityId::Value(*owner), EntityId::Place(*place)]
            }
            Self::RootReplace {
                owner,
                loan,
                replacement,
            } => vec![
                EntityId::Value(*owner),
                EntityId::Loan(*loan),
                EntityId::Value(*replacement),
            ],
            Self::RootSwap { owners, loans } => vec![
                EntityId::Value(owners[0]),
                EntityId::Loan(loans[0]),
                EntityId::Value(owners[1]),
                EntityId::Loan(loans[1]),
            ],
            Self::BorrowBegin { place, .. } => vec![EntityId::Place(*place)],
            Self::BorrowEnd { loan } => vec![EntityId::Loan(*loan)],
            Self::Read { source } => vec![match source {
                PlaceAccess::Place(place) => EntityId::Place(*place),
                PlaceAccess::Loan(loan) => EntityId::Loan(*loan),
            }],
            Self::Mutate { place, value } => {
                vec![EntityId::Place(*place), EntityId::Value(*value)]
            }
            Self::LoanMutate { loan, value } | Self::LoanReplace { loan, value } => {
                vec![EntityId::Loan(*loan), EntityId::Value(*value)]
            }
        }
    }
}

/// Scalar constants; synthetic zero exists solely in internal test SSA.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ScalarConstant {
    #[cfg(test)]
    SyntheticZero,
    Unit,
    Boolean(bool),
    /// Verifier rejects surrogate and out-of-range codepoints.
    Char(u32),
    Float32(u32),
    Float64(u64),
    Integer(i128),
}

#[cfg(test)]
#[path = "operation/map_with_tests.rs"]
mod map_with_tests;

#[cfg(test)]
#[path = "operation/map_callback_field_receipt_tests.rs"]
mod map_callback_field_receipt_tests;

#[path = "operation/file.rs"]
mod file;
pub(crate) use file::FileCall;

#[path = "operation/net.rs"]
mod net;
pub(crate) use net::NetCall;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MutableListMutationKind {
    Clear,
    RemoveAt,
    RemoveFirst,
    RemoveLast,
    InsertAt,
}
