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

#[derive(Clone, Copy, Debug)]
pub struct Parameter {
    pub ty: usize,
    pub mode: Mode,
}

/// 直接局部操作数及其在所属表达式中的源码区间。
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
    /// 正常进入被调函数时，把调用方的整值实参移入刚开放的 Own 形参槽。
    BindOwn {
        from: LocalId,
        to: LocalId,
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
