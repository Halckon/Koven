use std::{
    collections::BTreeMap,
    fmt,
    sync::atomic::{AtomicU64, Ordering},
};

use lang_frontend::source::Span;

static NEXT_PROGRAM_OWNER: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct ProgramOwner(u64);

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct ModuleId {
    owner: ProgramOwner,
    index: usize,
}

impl ModuleId {
    pub(crate) const fn index(self) -> usize {
        self.index
    }
}

impl fmt::Debug for ModuleId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Program owner identity only prevents cross-program ID mixing and is not stable output.
        formatter
            .debug_tuple("ModuleId")
            .field(&self.index)
            .finish()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct FunctionId {
    pub(crate) module: ModuleId,
    pub(crate) index: usize,
}

impl FunctionId {
    pub(crate) const fn module(self) -> ModuleId {
        self.module
    }
    pub(crate) const fn index(self) -> usize {
        self.index
    }
}

macro_rules! function_id {
    ($name:ident) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub(crate) struct $name {
            pub(crate) function: FunctionId,
            pub(crate) index: usize,
        }

        impl $name {
            pub(crate) const fn function(self) -> FunctionId {
                self.function
            }

            pub(crate) const fn index(self) -> usize {
                self.index
            }
        }
    };
}

function_id!(BlockId);
function_id!(InstructionId);
function_id!(ValueId);
function_id!(PlaceId);
function_id!(LoanId);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct SsaTypeId {
    pub(crate) module: ModuleId,
    pub(crate) index: usize,
}

/// 源码 lowering 创建的存储类型对应的使用位置与声明位置。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct TypeOrigin {
    pub(crate) primary: Span,
    pub(crate) declaration: Span,
}

impl SsaTypeId {
    pub(crate) const fn module(self) -> ModuleId {
        self.module
    }

    pub(crate) const fn index(self) -> usize {
        self.index
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Origin {
    Source(Span),
    #[allow(dead_code, reason = "retained typed SSA verifier and fixture contract")]
    Synthetic {
        anchor: Span,
        reason: String,
    },
}

impl Origin {
    pub(crate) const fn span(&self) -> Span {
        match self {
            Self::Source(span) | Self::Synthetic { anchor: span, .. } => *span,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Ownership {
    Copyable,
    MoveOnly,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum SequentialContainerKind {
    Array,
    List,
    MutableList,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum MapContainerKind {
    Map,
    MutableMap,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct CallableSignature {
    pub(crate) parameters: Vec<EntityType>,
    pub(crate) returns: Vec<SsaTypeId>,
    pub(crate) never_returns: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum ClosureCaptureMode {
    Shared,
    Owned,
    Exclusive,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct ClosureCaptureType {
    pub(crate) mode: ClosureCaptureMode,
    pub(crate) ty: SsaTypeId,
}

impl SequentialContainerKind {
    pub(crate) const fn elements_are_mutable(self) -> bool {
        matches!(self, Self::Array | Self::MutableList)
    }
}

/// SPEC-0919：channel 端点的一侧。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum ChannelEnd {
    Sender,
    Receiver,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum SsaTypeKind {
    Unit,
    /// Layout of the impossible payload of `Nothing?`, never an SSA entity type.
    Uninhabited,
    Boolean,
    /// Unicode scalar, distinct from an unsigned 32-bit integer.
    Char,
    Float32,
    Float64,
    Integer {
        bits: u16,
        signed: bool,
    },
    #[allow(dead_code, reason = "retained typed SSA verifier and fixture contract")]
    Opaque {
        name: String,
        ownership: Ownership,
    },
    #[allow(dead_code, reason = "retained typed SSA verifier and fixture contract")]
    ZeroSized {
        name: String,
        ownership: Ownership,
    },
    Aggregate {
        name: String,
        fields: Vec<SsaTypeId>,
        ownership: Ownership,
    },
    TaggedUnion {
        name: String,
        variants: Vec<SsaTypeId>,
        ownership: Ownership,
    },
    HeapOwner {
        name: String,
        payload: Option<SsaTypeId>,
        boxed: bool,
    },
    SharedOwner {
        name: String,
        payload: Option<SsaTypeId>,
    },
    /// 不透明布局的 UTF-8 唯一 owner；具体 `{ptr, length, capacity}` ABI 属于 LLVM 边界。
    StringOwner,
    NullableHandle {
        inner: SsaTypeId,
    },
    /// ADR-0033 non-pointer `T?`: `{present, payload}`, or `inner`'s own layout with a null
    /// data pointer when `niche` (String, sequential containers).
    InlineNullable {
        inner: SsaTypeId,
        niche: bool,
    },
    SequentialContainer {
        kind: SequentialContainerKind,
        element: SsaTypeId,
    },
    /// Inline non-owning descriptor; source is the exact stable List storage type.
    RangeView {
        source: SsaTypeId,
    },
    MapContainer {
        kind: MapContainerKind,
        key: SsaTypeId,
        value: SsaTypeId,
    },
    SharedReference {
        target: SsaTypeId,
    },
    /// ADR-0036：独占捕获字段，保存根槽指针；只出现在具体闭包环境里。
    ExclusiveReference {
        target: SsaTypeId,
    },
    FunctionPointer {
        signature: CallableSignature,
    },
    /// ADR-0034 Borrow callable view: only ever the target of a shared loan, whose LLVM
    /// pointer addresses a caller-frame `{code, environment}` descriptor. Never a value.
    CallableView {
        signature: CallableSignature,
    },
    ScopedOwningCallable,
    /// SPEC-0918 `Thread<T>`：`{平台句柄, 启动包指针}`，布局只依赖 `result`（ADR-0045 第 2 层）。
    /// 启动包 `{T 结果槽, C 闭包}` 的结果槽在偏移 0，join 与 drop 不需要具体闭包类型。
    Thread {
        result: SsaTypeId,
    },
    /// SPEC-0919 `Sender<T>`/`Receiver<T>`：指向共享 channel 状态的指针，元素类型决定队列与析构代码
    /// （ADR-0045 切片 3）。
    ChannelEndpoint {
        element: SsaTypeId,
        end: ChannelEnd,
    },
    NetHandle,  // SPEC-0927 socket 描述符（i64，MoveOnly）；析构安静关闭，Close 取结果。
    FileHandle, // SPEC-1593 文件描述符（i64，MoveOnly）；析构安静关闭，Close 取结果。
    ConcreteClosure {
        name: String,
        signature: CallableSignature,
        environment: SsaTypeId,
        captures: Vec<ClosureCaptureType>,
    },
}

impl SsaTypeKind {
    pub(crate) fn is_null_only(&self, types: &[Self]) -> bool {
        matches!(self, Self::InlineNullable { inner, niche: false }
            if types.get(inner.index()) == Some(&Self::Uninhabited))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum LoanKind {
    Shared,
    Exclusive,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum EntityType {
    Value(SsaTypeId),
    Place(SsaTypeId),
    Loan { kind: LoanKind, target: SsaTypeId },
}

impl EntityType {
    pub(crate) const fn semantic_type(self) -> SsaTypeId {
        match self {
            Self::Value(ty) | Self::Place(ty) | Self::Loan { target: ty, .. } => ty,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum EntityId {
    Value(ValueId),
    Place(PlaceId),
    Loan(LoanId),
}

impl EntityId {
    pub(crate) const fn function(self) -> FunctionId {
        match self {
            Self::Value(id) => id.function(),
            Self::Place(id) => id.function(),
            Self::Loan(id) => id.function(),
        }
    }
}

pub(in crate::ssa) mod definition;
pub(crate) use definition::{Definition, EntityData, ScopedSnapshotOrigin};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BinaryOperator {
    Add,
    #[allow(dead_code, reason = "retained typed SSA verifier and fixture contract")]
    Subtract,
    #[allow(dead_code, reason = "retained typed SSA verifier and fixture contract")]
    Multiply,
    #[allow(dead_code, reason = "retained typed SSA verifier and fixture contract")]
    Equal,
    #[allow(dead_code, reason = "retained typed SSA verifier and fixture contract")]
    LessThan,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum IntegerBitwiseOperator {
    And,
    Or,
    Xor,
    Shl,
    Shr,
    Ushr,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FloatOperator {
    Negate,
    Add,
    Subtract,
    Multiply,
    Divide,
    Remainder,
    /// SPEC-0879 `koven.math`：清除符号位。
    Abs,
    /// IEEE 754 正确舍入开方。
    Sqrt,
    Floor,
    Ceil,
    /// 取最近整数，恰在中间时取偶数（同 kotlin.math.round）。
    RoundHalfEven,
    /// IEEE 754-2019 minimum/maximum：NaN 传播，`-0.0 < 0.0`。
    Minimum,
    Maximum,
    /// SPEC-0974：C11 附录 F `pow`（宿主 libm `pow`/`powf`），同位宽二元运算。
    Pow,
}

impl FloatOperator {
    /// 一元运算没有右操作数；其余运算要求同位宽右操作数。
    pub(crate) const fn is_unary(self) -> bool {
        matches!(
            self,
            Self::Negate | Self::Abs | Self::Sqrt | Self::Floor | Self::Ceil | Self::RoundHalfEven
        )
    }
}

impl From<CheckedArithmeticOperator> for FloatOperator {
    fn from(operator: CheckedArithmeticOperator) -> Self {
        match operator {
            CheckedArithmeticOperator::Add => Self::Add,
            CheckedArithmeticOperator::Subtract => Self::Subtract,
            CheckedArithmeticOperator::Multiply => Self::Multiply,
            CheckedArithmeticOperator::Divide => Self::Divide,
            CheckedArithmeticOperator::Remainder => Self::Remainder,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CheckedArithmeticOperator {
    Add,
    Subtract,
    Multiply,
    Divide,
    Remainder,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ComparisonOperator {
    Equal,
    NotEqual,
    LessThan,
    LessThanOrEqual,
    GreaterThan,
    GreaterThanOrEqual,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PlaceAccess {
    Place(PlaceId),
    Loan(LoanId),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ClosureCaptureOperand {
    Shared(LoanId),
    Owned(ValueId),
    Exclusive(LoanId),
}

mod error;
pub(crate) use error::ModelError;
#[path = "model/operation.rs"]
mod operation;
pub(crate) use super::capture_slot::CaptureSlot;
pub(crate) use operation::{FileCall, MutableListMutationKind, NetCall, Operation, ScalarConstant};
#[path = "model/scoped_owning_body.rs"]
mod scoped_owning_body;
pub(crate) use scoped_owning_body::ScopedOwningBody;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Instruction {
    pub(crate) id: InstructionId,
    pub(crate) block: BlockId,
    pub(crate) operation: Operation,
    pub(crate) results: Vec<EntityId>,
    pub(crate) origin: Origin,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Edge {
    pub(crate) target: BlockId,
    pub(crate) arguments: Vec<EntityId>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum TerminatorKind {
    Branch(Edge),
    Conditional {
        condition: ValueId,
        when_true: Edge,
        when_false: Edge,
    },
    NullableBranch {
        owner: ValueId,
        when_null: Edge,
        when_non_null: Edge,
        view: LoanId,
    },
    /// Create a shared payload loan on the proven non-null edge of a nullable source loan.
    NullableLoanBranch {
        source: LoanId,
        when_null: Edge,
        when_non_null: Edge,
        view: LoanId,
    },
    Return {
        values: Vec<ValueId>,
    },
    BorrowReturn {
        loan: LoanId,
    },
    RangeReturn {
        view: ValueId,
        source: LoanId,
    },
    Abort,
    /// The final instruction calls a function without a normal return edge.
    Unreachable,
}

impl TerminatorKind {
    pub(crate) fn entities(&self) -> Vec<EntityId> {
        match self {
            Self::Branch(edge) => edge.arguments.clone(),
            Self::Conditional {
                condition,
                when_true,
                when_false,
            } => {
                let mut entities = vec![EntityId::Value(*condition)];
                entities.extend(when_true.arguments.iter().copied());
                entities.extend(when_false.arguments.iter().copied());
                entities
            }
            Self::NullableBranch {
                owner,
                when_null,
                when_non_null,
                ..
            } => {
                let mut entities = vec![EntityId::Value(*owner)];
                entities.extend(when_null.arguments.iter().copied());
                entities.extend(when_non_null.arguments.iter().copied());
                entities
            }
            Self::NullableLoanBranch {
                source,
                when_null,
                when_non_null,
                ..
            } => {
                let mut entities = vec![EntityId::Loan(*source)];
                entities.extend(when_null.arguments.iter().copied());
                entities.extend(when_non_null.arguments.iter().copied());
                entities
            }
            Self::Return { values } => values.iter().copied().map(EntityId::Value).collect(),
            Self::BorrowReturn { loan } => vec![EntityId::Loan(*loan)],
            Self::RangeReturn { view, source } => {
                vec![EntityId::Value(*view), EntityId::Loan(*source)]
            }
            Self::Abort | Self::Unreachable => Vec::new(),
        }
    }

    pub(crate) fn targets(&self) -> Vec<BlockId> {
        match self {
            Self::Branch(edge) => vec![edge.target],
            Self::Conditional {
                when_true,
                when_false,
                ..
            } => vec![when_true.target, when_false.target],
            Self::NullableBranch {
                when_null,
                when_non_null,
                ..
            }
            | Self::NullableLoanBranch {
                when_null,
                when_non_null,
                ..
            } => vec![when_null.target, when_non_null.target],
            Self::Return { .. }
            | Self::BorrowReturn { .. }
            | Self::RangeReturn { .. }
            | Self::Abort
            | Self::Unreachable => Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Terminator {
    pub(crate) kind: TerminatorKind,
    pub(crate) origin: Origin,
    /// Guide v0.46 abort output for an `Abort` terminator; `None` prints a generic message.
    pub(crate) abort: Option<AbortReason>,
}

/// The `abort: <message>` line of the Guide v0.46 abort output contract (SPEC-0355).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum AbortReason {
    /// `error(message)`: the borrowed String argument, written verbatim.
    Error { message: LoanId },
    /// A failed checked integer operation; `/` and `%` report division by zero when
    /// `divisor` is zero at run time.
    CheckedArithmetic {
        operator: CheckedArithmeticOperator,
        divisor: ValueId,
    },
    /// A failed checked integer conversion to the `target` integer type.
    CheckedConversion { target: SsaTypeId },
    /// Fixed compiler text.
    Text(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Block {
    pub(crate) id: BlockId,
    pub(crate) parameters: Vec<EntityId>,
    pub(crate) instructions: Vec<InstructionId>,
    pub(crate) terminator: Option<Terminator>,
    pub(crate) origin: Origin,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Function {
    pub(crate) id: FunctionId,
    pub(crate) name: String,
    pub(crate) return_types: Vec<SsaTypeId>,
    /// A source Nothing result uses a void ABI and has no normal return.
    pub(crate) never_returns: bool,
    /// 唯一参数来源；返回 ABI 为指向 return_types[0] storage 的 shared pointer。
    pub(crate) borrow_return: Option<usize>,
    /// Range result returns inline metadata and continues this caller source loan.
    pub(crate) carrier_return: Option<usize>,
    /// instance callable 的隐藏 receiver 参数类型；它必须是 entry block 的首个参数。
    pub(crate) receiver: Option<EntityType>,
    pub(crate) blocks: Vec<Block>,
    pub(crate) instructions: Vec<Instruction>,
    pub(crate) values: Vec<EntityData>,
    pub(crate) places: Vec<EntityData>,
    pub(crate) loans: Vec<EntityData>,
    pub(crate) debug_locals: Vec<super::debug_locals::DebugLocal>,
    pub(crate) scoped_snapshot_origins: BTreeMap<InstructionId, ScopedSnapshotOrigin>,
    pub(in crate::ssa) narrow_writer: Option<definition::NarrowWriterReceipt>,
    #[cfg(test)]
    pub(crate) private_inline_receipts: BTreeMap<LoanId, definition::PrivateInlineAuthorization>,
    pub(crate) origin: Origin,
}

impl Function {
    pub(crate) const fn id(&self) -> FunctionId {
        self.id
    }

    #[cfg(test)]
    pub(crate) const fn receiver(&self) -> Option<EntityType> {
        self.receiver
    }

    pub(crate) fn entry_block(&self) -> Option<BlockId> {
        self.blocks.first().map(|block| block.id)
    }

    pub(crate) fn block(&self, id: BlockId) -> Option<&Block> {
        (id.function() == self.id)
            .then(|| self.blocks.get(id.index()))
            .flatten()
    }

    pub(crate) fn instruction(&self, id: InstructionId) -> Option<&Instruction> {
        (id.function() == self.id)
            .then(|| self.instructions.get(id.index()))
            .flatten()
    }

    pub(crate) fn entity(&self, id: EntityId) -> Option<&EntityData> {
        if id.function() != self.id {
            return None;
        }
        match id {
            EntityId::Value(id) => self.values.get(id.index()),
            EntityId::Place(id) => self.places.get(id.index()),
            EntityId::Loan(id) => self.loans.get(id.index()),
        }
    }

    pub(crate) fn add_block(
        &mut self,
        parameter_types: Vec<EntityType>,
        origin: Origin,
    ) -> Result<BlockId, ModelError> {
        for ty in &parameter_types {
            self.check_type_owner(*ty)?;
        }
        let id = BlockId {
            function: self.id,
            index: self.blocks.len(),
        };
        let parameters = parameter_types
            .into_iter()
            .enumerate()
            .map(|(index, ty)| {
                self.allocate_entity(
                    ty,
                    Definition::BlockParameter { block: id, index },
                    origin.clone(),
                )
            })
            .collect();
        self.blocks.push(Block {
            id,
            parameters,
            instructions: Vec::new(),
            terminator: None,
            origin,
        });
        Ok(id)
    }

    pub(crate) fn append_instruction(
        &mut self,
        block: BlockId,
        operation: Operation,
        result_types: Vec<EntityType>,
        origin: Origin,
    ) -> Result<(InstructionId, Vec<EntityId>), ModelError> {
        self.check_block(block)?;
        if self.blocks[block.index()].terminator.is_some() {
            return Err(ModelError::BlockAlreadyTerminated { block });
        }
        for entity in operation.entities() {
            self.check_entity(entity)?;
        }
        for ty in &result_types {
            self.check_type_owner(*ty)?;
        }
        let id = InstructionId {
            function: self.id,
            index: self.instructions.len(),
        };
        let results = result_types
            .into_iter()
            .enumerate()
            .map(|(index, ty)| {
                self.allocate_entity(
                    ty,
                    Definition::InstructionResult {
                        instruction: id,
                        index,
                    },
                    origin.clone(),
                )
            })
            .collect::<Vec<_>>();
        self.instructions.push(Instruction {
            id,
            block,
            operation,
            results: results.clone(),
            origin,
        });
        self.blocks[block.index()].instructions.push(id);
        Ok((id, results))
    }

    pub(crate) fn set_terminator(
        &mut self,
        block: BlockId,
        kind: TerminatorKind,
        origin: Origin,
    ) -> Result<(), ModelError> {
        self.check_block(block)?;
        if self.blocks[block.index()].terminator.is_some() {
            return Err(ModelError::TerminatorAlreadySet { block });
        }
        for target in kind.targets() {
            self.check_block(target)?;
        }
        for entity in kind.entities() {
            self.check_entity(entity)?;
        }
        if let TerminatorKind::NullableBranch { view, .. }
        | TerminatorKind::NullableLoanBranch { view, .. } = kind
        {
            self.check_entity(EntityId::Loan(view))?;
        }
        self.blocks[block.index()].terminator = Some(Terminator {
            kind,
            origin,
            abort: None,
        });
        Ok(())
    }

    /// Sets an `Abort` terminator together with its Guide v0.46 output message.
    pub(crate) fn set_abort_terminator(
        &mut self,
        block: BlockId,
        reason: AbortReason,
        origin: Origin,
    ) -> Result<(), ModelError> {
        match &reason {
            AbortReason::Error { message } => self.check_entity(EntityId::Loan(*message))?,
            AbortReason::CheckedArithmetic { divisor, .. } => {
                self.check_entity(EntityId::Value(*divisor))?;
            }
            AbortReason::CheckedConversion { .. } | AbortReason::Text(_) => {}
        }
        self.set_terminator(block, TerminatorKind::Abort, origin)?;
        if let Some(terminator) = self.blocks[block.index()].terminator.as_mut() {
            terminator.abort = Some(reason);
        }
        Ok(())
    }

    fn allocate_entity(
        &mut self,
        ty: EntityType,
        definition: Definition,
        origin: Origin,
    ) -> EntityId {
        let data = EntityData {
            ty,
            definition,
            origin,
        };
        match ty {
            EntityType::Value(_) => {
                let id = ValueId {
                    function: self.id,
                    index: self.values.len(),
                };
                self.values.push(data);
                EntityId::Value(id)
            }
            EntityType::Place(_) => {
                let id = PlaceId {
                    function: self.id,
                    index: self.places.len(),
                };
                self.places.push(data);
                EntityId::Place(id)
            }
            EntityType::Loan { .. } => {
                let id = LoanId {
                    function: self.id,
                    index: self.loans.len(),
                };
                self.loans.push(data);
                EntityId::Loan(id)
            }
        }
    }

    fn check_type_owner(&self, ty: EntityType) -> Result<(), ModelError> {
        let ty = ty.semantic_type();
        if ty.module() == self.id.module() {
            Ok(())
        } else {
            Err(ModelError::WrongTypeOwner {
                expected: self.id.module(),
                actual: ty.module(),
            })
        }
    }

    fn check_block(&self, block: BlockId) -> Result<(), ModelError> {
        if block.function() != self.id {
            return Err(ModelError::WrongFunctionOwner {
                expected: self.id,
                actual: block.function(),
            });
        }
        self.blocks
            .get(block.index())
            .map(|_| ())
            .ok_or(ModelError::UnknownBlock { block })
    }

    fn check_entity(&self, entity: EntityId) -> Result<(), ModelError> {
        if entity.function() != self.id {
            return Err(ModelError::WrongFunctionOwner {
                expected: self.id,
                actual: entity.function(),
            });
        }
        self.entity(entity)
            .map(|_| ())
            .ok_or(ModelError::UnknownEntity { entity })
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Module {
    pub(crate) id: ModuleId,
    pub(crate) name: String,
    pub(crate) types: Vec<SsaTypeKind>,
    pub(super) type_ids: BTreeMap<SsaTypeKind, SsaTypeId>,
    pub(super) named_type_ids: BTreeMap<String, SsaTypeId>,
    pub(super) type_origins: BTreeMap<SsaTypeId, TypeOrigin>,
    pub(crate) functions: Vec<Function>,
    pub(super) deinits: BTreeMap<SsaTypeId, FunctionId>,
    pub(super) map_results: BTreeMap<SsaTypeId, SsaTypeId>,
    pub(super) nullable_maps: BTreeMap<SsaTypeId, SsaTypeId>,
    pub(super) integer_ranges: BTreeMap<SsaTypeId, SsaTypeId>,
}

impl Module {
    pub(crate) fn is_null_only(&self, ty: SsaTypeId) -> bool {
        self.type_kind(ty)
            .is_some_and(|kind| kind.is_null_only(&self.types))
    }

    pub(crate) fn scoped_owning_callable_type(&self) -> Option<SsaTypeId> {
        self.type_ids
            .get(&SsaTypeKind::ScopedOwningCallable)
            .copied()
            .filter(|&id| self.type_kind(id) == Some(&SsaTypeKind::ScopedOwningCallable))
    }

    pub(crate) fn intern_type(&mut self, kind: SsaTypeKind) -> SsaTypeId {
        if let Some(id) = self.type_ids.get(&kind).copied() {
            return id;
        }
        let id = SsaTypeId {
            module: self.id,
            index: self.types.len(),
        };
        self.types.push(kind.clone());
        self.type_ids.insert(kind, id);
        id
    }

    pub(crate) fn add_function(
        &mut self,
        name: impl Into<String>,
        return_types: Vec<SsaTypeId>,
        origin: Origin,
    ) -> Result<FunctionId, ModelError> {
        self.add_function_with_receiver(name, None, return_types, origin)
    }

    /// 新增具有显式隐藏 receiver 契约的 instance callable。
    pub(crate) fn add_instance_function(
        &mut self,
        name: impl Into<String>,
        receiver: EntityType,
        return_types: Vec<SsaTypeId>,
        origin: Origin,
    ) -> Result<FunctionId, ModelError> {
        self.add_function_with_receiver(name, Some(receiver), return_types, origin)
    }

    fn add_function_with_receiver(
        &mut self,
        name: impl Into<String>,
        receiver: Option<EntityType>,
        return_types: Vec<SsaTypeId>,
        origin: Origin,
    ) -> Result<FunctionId, ModelError> {
        if let Some(receiver) = receiver {
            let ty = receiver.semantic_type();
            if ty.module() != self.id {
                return Err(ModelError::WrongTypeOwner {
                    expected: self.id,
                    actual: ty.module(),
                });
            }
            if self.type_kind(ty).is_none() {
                return Err(ModelError::UnknownType { ty });
            }
        }
        for ty in &return_types {
            if ty.module() != self.id {
                return Err(ModelError::WrongTypeOwner {
                    expected: self.id,
                    actual: ty.module(),
                });
            }
            if self.type_kind(*ty).is_none() {
                return Err(ModelError::UnknownType { ty: *ty });
            }
        }
        let id = FunctionId {
            module: self.id,
            index: self.functions.len(),
        };
        self.functions.push(Function {
            id,
            name: name.into(),
            return_types,
            never_returns: false,
            receiver,
            borrow_return: None,
            carrier_return: None,
            blocks: Vec::new(),
            instructions: Vec::new(),
            values: Vec::new(),
            places: Vec::new(),
            loans: Vec::new(),
            debug_locals: Vec::new(),
            scoped_snapshot_origins: BTreeMap::new(),
            narrow_writer: None,
            #[cfg(test)]
            private_inline_receipts: BTreeMap::new(),
            origin,
        });
        Ok(id)
    }

    pub(crate) fn function(&self, id: FunctionId) -> Option<&Function> {
        (id.module() == self.id)
            .then(|| self.functions.get(id.index()))
            .flatten()
    }

    pub(crate) fn function_mut(&mut self, id: FunctionId) -> Option<&mut Function> {
        (id.module() == self.id)
            .then(|| self.functions.get_mut(id.index()))
            .flatten()
    }

    pub(crate) fn set_type_origin(&mut self, ty: SsaTypeId, origin: TypeOrigin) {
        self.type_origins.entry(ty).or_insert(origin);
    }

    pub(crate) fn type_origin(&self, ty: SsaTypeId) -> Option<TypeOrigin> {
        (ty.module() == self.id)
            .then(|| self.type_origins.get(&ty).copied())
            .flatten()
    }
}

mod program;
pub(crate) use program::Program;
