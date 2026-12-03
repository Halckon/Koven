//! 单个 Unit 返回函数的中立输入。Own 槽可对应具名绑定，也可承接调用表达式的返回值。
//! 类型来自类型化输入，槽按输入表顺序编号，字节区间相对同一份输入源。
pub type LocalId = usize;
pub type BlockId = usize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TypeClass {
    LexicalResource,
    PureMoveOnly,
    Copyable,
    Unknown,
    Error,
}

#[derive(Clone, Debug)]
pub struct Local {
    pub ty: usize,
    pub mutable: bool,
    /// 根槽从入口开放；显式寿命槽由 StorageLive 开启、StorageDead 关闭。
    pub scoped: bool,
}

/// Phase 2 已解析的形参传递模式。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Shared,
    Inout,
    Own,
}

/// 已选值形参。类型索引属于当前中立输入，诊断区间涵盖整个形参声明。
#[derive(Clone, Copy, Debug)]
pub struct ValueParameter {
    pub ty: usize,
    pub mode: Mode,
    pub span: Span,
}

#[derive(Clone, Copy, Debug)]
pub struct Parameter {
    pub ty: usize,
    pub mode: Mode,
}

#[derive(Clone, Copy, Debug)]
pub struct Field {
    /// 所属的实例化类型与字段实例化后的类型，均为 types 中的索引。
    pub owner: usize,
    pub ty: usize,
    pub span: Span,
}

/// 已解析操作数的根局部与表达式区间；字段调用另含字段身份。
#[derive(Clone, Copy, Debug)]
pub struct Argument {
    pub local: LocalId,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub enum Op {
    StorageLive(LocalId),
    StorageDead(LocalId),
    Init(LocalId),
    /// RHS 已正常交付该点构造的新实例。回收可变槽仍持有的旧值，再安装新实例。
    ReplaceFresh(LocalId),
    /// 移交 RHS 实例，回收目标剩余的旧值，再写入同一实例；允许同槽赋值。
    ReplaceFrom {
        source: Argument,
        to: LocalId,
    },
    Move(LocalId),
    Transfer {
        from: LocalId,
        to: LocalId,
    },
    /// 调用边界的整值交付。目标是刚开放的不可变 Own 形参槽或返回值槽。
    /// 只有交付成功才继续执行另一侧。
    BindOwn {
        from: LocalId,
        to: LocalId,
    },
    /// 同步二元 Unit 调用。位置 0 共享借用根的一级字段，位置 1 按值交付整个局部。
    CallSharedFieldOwn {
        callee: usize,
        arguments: [Argument; 2],
        field: Field,
    },
    CallUnit {
        callee: usize,
        arguments: Vec<Argument>,
    },
}

#[derive(Clone, Debug)]
pub struct Statement {
    pub op: Op,
    pub span: Span,
}

#[derive(Clone, Copy, Debug)]
pub enum Edge {
    Return,
    Goto(BlockId),
    Branch(BlockId, BlockId),
}

#[derive(Clone, Debug)]
pub struct Block {
    pub statements: Vec<Statement>,
    pub edge: Edge,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct Input {
    pub source_len: usize,
    pub types: Vec<TypeClass>,
    pub locals: Vec<Local>,
    /// Phase 2 已解析的直接同步、无失败、返回 Unit 的函数签名，按形参顺序排列。
    pub callees: Vec<Vec<Parameter>>,
    pub entry: BlockId,
    pub blocks: Vec<Block>,
}
