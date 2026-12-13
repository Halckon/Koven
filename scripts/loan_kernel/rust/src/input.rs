//! 单个 Unit 返回函数的中立输入。Own 槽可对应具名绑定，也可承接调用表达式的返回值。
//! 类型表来自类型化输入；槽按输入表顺序编号，字节区间相对同一份输入源。

pub type LocalId = usize;
pub type BlockId = usize;
/// 借用局部的编号。借用局部不拥有值，不进入可用性表与析构计划；每个编号恰有一处 BorrowOpen。
pub type BorrowId = usize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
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
    pub root: Root,
}

/// 局部作为 place 根的能力。Inout 与 Borrow 形参槽绑定调用者的 place：入口已初始化（由宿主在入口
/// 块发出 `Init`，内核不另行检查）、不由本函数析构，都不能移出其中的 MoveOnly 值（Guide 10，前端
/// L0133）。只有 `check_flow` 接受这两类根，清理计划等其余分析报告不支持。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Root {
    /// 局部与 Own 形参：拥有其值。
    Owned,
    /// Inout 形参槽：可整值替换与独占再借，必须可变。
    Exclusive,
    /// Borrow 形参槽：只能共享使用，不可变。
    Shared,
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

/// 调用实参所借的一级字段及其可写规则。
#[derive(Clone, Copy, Debug)]
pub struct FieldPlace {
    pub field: Field,
    pub access: FieldAccess,
}

/// 字段的可写规则（前端 L0134），由字段声明与其所属类型决定；同一声明在一份输入中只有一种规则。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum FieldAccess {
    /// `val` 字段：不可写。
    ReadOnly,
    /// 普通 class 的 `var` 字段：独占的是 payload，根能力不是 `Shared` 即可写，不要求根可变。
    Payload,
    /// 内联 value、enum 等其余类型的 `var` 字段：根本身可变时可写。
    Inline,
}

pub(crate) enum DuplicateFields {
    Reject,
    AllowIdentical,
}

/// 一张表的声明均来自同一文件。附加标志在同一声明的各实例化间必须一致，
/// 字段重借与调用实参交付可写性，返回来源交付稳定性，值用途无需该标志。
pub(crate) fn validate_field_table<F: Copy + Ord>(
    source_len: usize,
    type_count: usize,
    duplicates: DuplicateFields,
    fields: impl ExactSizeIterator<Item = (Field, Option<F>)>,
) -> Result<(), &'static str> {
    let mut declarations = Vec::with_capacity(fields.len());
    for (field, flag) in fields {
        let span = field.span;
        if field.owner >= type_count
            || field.ty >= type_count
            || span.start >= span.end
            || span.end > source_len
        {
            return Err("invalid field declaration");
        }
        declarations.push((span, field.owner, field.ty, flag));
    }
    // 仅在临时表中合并完全相同的行，证明仍引用输入中实际选中的下标。
    declarations.sort_unstable();
    if matches!(duplicates, DuplicateFields::AllowIdentical) {
        declarations.dedup();
    }
    for pair in declarations.windows(2) {
        let (left, owner, _, flag) = pair[0];
        let (right, other_owner, _, other_flag) = pair[1];
        if left.end > right.start && (left != right || owner == other_owner || flag != other_flag) {
            return Err("inconsistent field declaration identity or mutability");
        }
    }
    Ok(())
}

/// 已解析操作数的根局部与表达式区间；字段调用另含字段身份。
#[derive(Clone, Copy, Debug)]
pub struct Argument {
    pub local: LocalId,
    pub span: Span,
    /// 操作数落在的根局部一级字段；`None` 为整个根局部。只允许出现在 `CallUnit` 的 Shared 与
    /// Inout 实参、写入与借用局部的来源上，其余操作数一律交付整根。Inout 字段的可写性按字段的
    /// 可写规则与根判定。
    pub field: Option<FieldPlace>,
    /// 普通 class handle 的 Inout receiver（Guide 08）：callee 独占的是 payload，只要求根能力不是
    /// `Shared`，不要求根可变。只允许出现在调用的第一个实参上，形参为 Inout，实参为整根；其余
    /// receiver 与显式 `&handle` 不带标志，按整根可变性判定。
    pub receiver: bool,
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
    /// 同步二元 Unit 调用。Shared 操作数借用一级字段，Own 操作数交付整个局部。两者按源码顺序排列。
    CallSharedFieldOwn {
        callee: usize,
        arguments: [Argument; 2],
        field: Field,
    },
    CallUnit {
        callee: usize,
        arguments: Vec<Argument>,
        /// 第一个实参是方法的 Inout receiver，按 Guide 10 两阶段借用：实参求值期间 Reserved，之后的
        /// 复制不与之冲突；激活时与仍存活的实参借用和移出冲突。只允许整根的 Inout 实参；与
        /// `Argument::receiver`（不可变 handle 的可写性）独立。
        reserved_receiver: bool,
    },
    /// 建立借用局部：对 `source` 根（或其一级字段）的借用持续到 BorrowClose。派生借用由宿主折算到
    /// 同一根与字段。共享持有期间，与之重叠的排他访问都与之冲突：整根的移动、替换、Own 或 Inout
    /// 实参与关闭存储，以及同一字段（借整根时为任一字段）的 Inout 字段实参与字段写入；独占持有见
    /// `exclusive`。
    BorrowOpen {
        borrow: BorrowId,
        source: Argument,
        /// 独占持有（闭包捕获提案 L0，Guide 07 mutating closure 绑定到局部）：持有期间与之重叠的一切
        /// 访问都冲突，包括读取、复制与开启借用局部；只借本函数局部（`Root::Owned`）的整根，否则输入
        /// 无效；要求根可写（同 Inout 实参）。
        exclusive: bool,
    },
    /// 读取借用局部，要求其仍被持有；用于发现宿主过早放置的关闭。
    BorrowUse(BorrowId),
    /// 结束借用局部的持有。终止点由宿主按前端规则放置，内核只校验开闭序列。
    BorrowClose(BorrowId),
    /// 对 Copyable place（根的一级字段，或 Copyable 根整值）的一次写入：瞬时独占访问，要求可写、
    /// 与持有中的借用局部无冲突、根可用，不改变可用性。字段的可写性同 Inout 字段实参；整值按根
    /// 是否可变。不带 receiver 标志。只由 `check_flow` 检查。
    Write(Argument),
    /// 从移动专属聚合中移出分量（字段或元素）的尝试（剩余分组 6）。Guide 08、12 禁止部分移动：先判定
    /// 与持有中借用局部的冲突（前端 L0135），再要求根可用（L0131），最后拒绝：元素报 MOVE_ELEMENT
    /// （L0136，不论根），Inout 与 Borrow 根的字段报 MOVE_BORROWED（L0133），拥有根的字段报
    /// MOVE_COMPONENT（L0132）。被拒绝的移出视为未发生，不改变可用性。`place.field` 只标出一级字段的
    /// 身份供冲突判定，未逐项投影的成员链按整根给出。只由 `check_flow` 检查。
    MoveComponent {
        place: Argument,
        element: bool,
    },
    /// 携带借用捕获的闭包值（Guide 07 borrowed closure，含捕获它的 move closure）在此离开定义它的
    /// callable：return 或交给 Value 形参（剩余分组 7）。先要求承载值的整个局部可用（前端同一位置先报
    /// L0131），再拒绝为 CLOSURE_ESCAPE（L0137）；不改变可用性，之后的交付照常。宿主负责识别借用闭包
    /// 与逃逸位置。只由 `check_flow` 检查。
    Escape(Argument),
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
    /// Phase 2 已解析的直接同步、无失败、返回 Unit 的调用。每项按实参求值顺序列出对应形参。
    /// 同一声明在不同调用点若对应不同的形参序列，应分别建项。
    pub callees: Vec<Vec<Parameter>>,
    pub entry: BlockId,
    pub blocks: Vec<Block>,
}
