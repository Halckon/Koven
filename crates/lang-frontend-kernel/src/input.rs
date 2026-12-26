//! 单个 Unit 返回函数的中立输入。Own 槽可对应具名绑定，也可承接调用表达式的返回值。
//! 类型表来自类型化输入；槽按输入表顺序编号，字节区间相对同一份输入源。

/// 局部槽编号，下标指向 `Input::locals`。
pub type LocalId = usize;
/// CFG 块编号，下标指向 `Input::blocks`。
pub type BlockId = usize;
/// 借用局部的编号。借用局部不拥有值，不进入可用性表与析构计划；每个编号恰有一处 BorrowOpen。
pub type BorrowId = usize;

/// 字节区间 `[start, end)`，相对同一份输入源，上界不超过 `Input::source_len`。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Span {
    /// 区间起点（含），源码字节偏移。
    pub start: usize,
    /// 区间终点（不含），源码字节偏移。
    pub end: usize,
}

/// 类型表中一个类型的所有权分类，由类型化输入给出。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TypeClass {
    /// 词法资源：只能移动，值离开作用域时需要清理（析构）。
    LexicalResource,
    /// 纯移动专属：只能移动，但没有清理动作。
    PureMoveOnly,
    /// 可复制：整值移动与复制等价，不改变源的可用性。
    Copyable,
    /// 类型尚未解析；依赖其分类的检查报告不支持。
    Unknown,
    /// 类型解析已出错；依赖其分类的检查报告不支持。
    Error,
}

/// 函数中的一个局部槽（形参、绑定或宿主引入的临时槽）。
#[derive(Clone, Debug)]
pub struct Local {
    /// 局部类型，下标指向 `Input::types`。
    pub ty: usize,
    /// 声明的可变性。共享捕获保留外层可变性以区分错误，但体内不能替换。
    pub mutable: bool,
    /// 根槽从入口开放；显式寿命槽由 StorageLive 开启、StorageDead 关闭。
    pub scoped: bool,
    /// 局部作为 place 根的能力，见 [`Root`]。
    pub root: Root,
}

impl Local {
    pub(crate) fn replaceable(&self) -> bool {
        self.mutable && matches!(self.root, Root::Owned | Root::Exclusive)
    }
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
    /// 只读捕获及受限访问的代理槽。写入原本可写的 place 报 L0135，原本不可写报 L0134。
    Captured,
}

/// Phase 2 已解析的形参传递模式。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// 共享借用形参（Borrow）。
    Shared,
    /// 独占借用形参（Inout）。
    Inout,
    /// 按值接收形参（Own）。
    Own,
}

/// 跨语句持有的来源。两阶段预留与迭代来源允许共享读取，移出时先检查冲突。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BorrowKind {
    /// 普通共享持有，含较早的 Borrow 实参对嵌套求值的保留。
    Shared,
    /// mutating closure 独占捕获本函数可写的自有整根。持有期间共享读取也冲突。
    Exclusive,
    /// 外层调用的两阶段 Inout 接收者，在嵌套实参求值期间预留整根。
    Reserved,
    /// 借用式 for 在循环期间保护的来源，允许整根或字段链。
    IterationSource,
}

/// 已选值形参。类型索引属于当前中立输入，诊断区间涵盖整个形参声明。
#[derive(Clone, Copy, Debug)]
pub struct ValueParameter {
    /// 形参类型，下标指向 `Input::types`。
    pub ty: usize,
    /// 形参传递模式。
    pub mode: Mode,
    /// 整个形参声明在源码中的区间。
    pub span: Span,
}

/// 函数的一个形参：类型、传递模式与声明区间。
#[derive(Clone, Copy, Debug)]
pub struct Parameter {
    /// 形参类型，下标指向 `Input::types`。
    pub ty: usize,
    /// 形参传递模式。
    pub mode: Mode,
}

/// 已解析的字段声明，字段身份由声明区间 `span` 与所属类型共同确定。
#[derive(Clone, Copy, Debug)]
pub struct Field {
    /// 所属的实例化类型与字段实例化后的类型，均为 types 中的索引。
    pub owner: usize,
    /// 字段实例化后的类型，下标指向 `Input::types`。
    pub ty: usize,
    /// 字段声明在源码中的区间。
    pub span: Span,
}

/// 字段路径中的一级及其可写规则。
#[derive(Clone, Copy, Debug)]
pub struct FieldPlace {
    /// 被访问的字段。
    pub field: Field,
    /// 该字段的可写规则。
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

/// 顺序容器的逻辑下标。宿主从同轮定型事实及源码交付，身份与书写形式、内存地址无关。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ElementIndex {
    /// 已确定的逻辑值。同一调用中只有不同的已知值能分离同根的两个元素。
    Known(i128),
    /// 未获证明的下标，可能与同根任一元素重叠。
    Unknown,
}

/// 已解析操作数的根局部与表达式区间；字段和元素互斥，均缺省时访问整根。
#[derive(Clone, Copy, Debug)]
pub struct Argument {
    /// 操作数所属的根局部。
    pub local: LocalId,
    /// 该操作数表达式在源码中的区间。
    pub span: Span,
    /// 操作数落在的根局部一级字段；Inout 字段的可写性按字段的可写规则与根判定。
    /// CallUnit 的 Own 字段按字段类型区分复制与移出尝试。移出时 `span` 与 `name` 均标在
    /// 字段名处，按实参次序检查重叠，拒绝后保留根。
    pub field: Option<FieldPlace>,
    /// 直接名称根的顺序容器元素。只允许 `Write` 及 `CallUnit` 的非 receiver 实参，形参类型记根类型。
    /// 宿主须证明写入与 Inout 的容器支持元素替换。Own 仅表示尝试移出已证实不可复制的元素，
    /// 须附根名并按实参次序检查冲突。拒绝移出不消费容器。可复制元素由宿主另作读取。
    pub element: Option<ElementIndex>,
    /// 普通 class handle 的 Inout receiver（Guide 08）：callee 独占的是 payload，只要求根能力不是
    /// `Shared`，不要求根可变。只允许出现在调用的第一个实参上，形参为 Inout，实参为整根；其余
    /// receiver 与显式 `&handle` 不带标志，按整根可变性判定。
    pub receiver: bool,
    /// 带 `&` 标记的实参：标记之后的 place 名称区间（字段实参为字段名，元素实参为根名）。前端先在
    /// 名称处判定根可用（L0131），不可变（L0134）与冲突（L0135）才标在 `span`（`&` 起）；根不可用时
    /// 内核报在这里，且先于不可变判定（SPEC-0976）。元素赋值目标、元素移出与
    /// 相应共享读取用整个 `xs[i]` 作 `span`，根名 `xs` 落在区间内。借用开启时记录冲突来源区间。
    /// ReplaceFrom 的操作数另以此记录赋值目标名称，来源读取仍在 `span`。
    pub name: Option<Span>,
}

impl Argument {
    /// 元素移出操作的根名在下标表达式开头。
    pub(crate) fn element_target_root(&self) -> Option<Span> {
        self.name.filter(|name| {
            self.field.is_none()
                && !self.receiver
                && name.start == self.span.start
                && name.start < name.end
                && name.end < self.span.end
        })
    }
}

/// CFG 块内的一条所有权相关操作，由宿主从函数体投影而来。
#[derive(Clone, Debug)]
pub enum Op {
    /// 开启显式寿命局部的存储。
    StorageLive(LocalId),
    /// 关闭显式寿命局部的存储，所持值在此回收。
    StorageDead(LocalId),
    /// 局部被初始化为新值，变为可用。
    Init(LocalId),
    /// RHS 已正常交付该点构造的新实例。回收可变槽仍持有的旧值，再安装新实例。
    ReplaceFresh(LocalId),
    /// 移交 RHS 实例，回收目标剩余的旧值，再写入同一实例；允许同槽赋值。
    ReplaceFrom {
        /// 赋值的 RHS 操作数，只能是整个局部。
        source: Argument,
        /// 被赋值的目标局部，须可变且与 RHS 同类型。
        to: LocalId,
    },
    /// 整个局部被移出，之后不可用（Copyable 局部不受影响）。
    Move(LocalId),
    /// move 闭包形成时移出被捕获的局部（Guide 07）：与 `Move` 相同，但非拥有根报
    /// `ILLEGAL_OWNED_CAPTURE`（前端 L0138）。只由 `check_flow` 检查。
    MoveCapture(LocalId),
    /// 整值转移：`from` 的实例交给 `to`，`from` 随后不可用。
    Transfer {
        /// 被移出的来源局部。
        from: LocalId,
        /// 接收实例的目标局部。
        to: LocalId,
    },
    /// 调用边界的整值交付。目标是刚开放的不可变 Own 形参槽或返回值槽。
    /// 只有交付成功才继续执行另一侧。
    BindOwn {
        /// 交付的来源局部。
        from: LocalId,
        /// 接收交付的目标局部，须是刚开放的不可变词法槽。
        to: LocalId,
    },
    /// 同步二元 Unit 调用。Shared 操作数借用一级字段，Own 操作数交付整个局部。两者按源码顺序排列。
    CallSharedFieldOwn {
        /// 被调用声明，下标指向 `Input::callees`。
        callee: usize,
        /// 两个实参，按源码顺序排列。
        arguments: [Argument; 2],
        /// Shared 实参所借的一级字段，须解析为 Copyable。
        field: Field,
    },
    /// 同步 Unit 调用，实参按求值顺序对应 `Input::callees` 中该项的形参。
    CallUnit {
        /// 被调用声明，下标指向 `Input::callees`。
        callee: usize,
        /// 实参列表，按源码求值顺序排列。
        arguments: Vec<Argument>,
        /// 第一个实参是方法的 Inout receiver，按 Guide 10 两阶段借用：实参求值期间 Reserved，之后的
        /// 复制不与之冲突；激活时与仍存活的实参借用和移出冲突。只允许整根的 Inout 实参；与
        /// `Argument::receiver`（不可变 handle 的可写性）独立。
        reserved_receiver: bool,
    },
    /// 建立借用局部：对 `source` 根或字段链的借用持续到 BorrowClose。派生借用由宿主折算到
    /// 同一根与路径。共享持有期间，与之重叠的排他访问都与之冲突：整根的移动、替换、Own 或 Inout
    /// 实参与关闭存储，以及同一字段（借整根时为任一字段）的 Inout 字段实参与字段写入。
    /// 整根共享保留若不指定冲突来源（`source.name`），其开启冲突与后续冲突来源
    /// 均使用整个语句区间，可用性检查仍在 `source.span`。
    BorrowOpen {
        /// 被借用的 place，根局部或其一级字段。
        borrow: BorrowId,
        /// 所借的根或字段。
        source: Argument,
        /// 一级字段之后的声明路径，按从根到叶的次序。空路径无需分配。
        tail: Box<[FieldPlace]>,
        /// 宿主根据已选中的调用、循环或借用绑定提供的持有种类。
        kind: BorrowKind,
    },
    /// 换绑只读游标（候选 `borrow var`，SPEC-1381）：右侧求值完成后改借 `source`。游标须以整根共享
    /// 开启且仍被持有；来源由宿主折算到根，必须与开启时同根，否则报 `BORROW_ROOT`。新旧 loan 同根同范围，
    /// 先建新再结束旧等于持有不间断，所以换绑不改变持有表，回边与分支的来源并集仍是同一根。
    /// 开启点必须唯一，按路径汇合后又不能关闭可能持有的编号，因此循环中的换绑无法用重复的
    /// BorrowOpen/BorrowClose 表达。只由 `check_flow` 检查。
    BorrowRebind {
        /// 被换绑的游标。
        borrow: BorrowId,
        /// 新来源折算到的整根，`span` 为右侧来源表达式。
        source: Argument,
    },
    /// 读取借用局部，要求其仍被持有；用于发现宿主过早放置的关闭。
    BorrowUse(BorrowId),
    /// 结束借用局部的持有。终止点由宿主按前端规则放置，内核只校验开闭序列。
    BorrowClose(BorrowId),
    /// 对一级字段、顺序容器元素或 Copyable 根整值的瞬时独占写入。不带 receiver 标志。
    /// 宿主先行投影右值，语句区间覆盖整个赋值。元素目标须提供根名，先检查根可用性。
    /// 可写性同 Inout 实参，写入与持有中借用不能冲突，不改变根的可用性。只由 `check_flow` 检查。
    Write(Argument),
    /// 从移动专属聚合中移出字段或元素的尝试。借用根字段先查移出权限，两阶段预留与迭代来源
    /// 仍使重叠冲突优先。移出失败不改变可用性。只由 `check_flow` 检查。
    MoveComponent {
        /// 被移出分量的 place；`place.field` 仅标出一级字段身份。
        place: Argument,
        /// 一级字段之后的声明路径，用于和持有中的字段链比较前缀。
        tail: Box<[FieldPlace]>,
        /// 分量是否为元素（而非字段）。
        element: bool,
    },
    /// 携带借用捕获的闭包值（Guide 07 borrowed closure，含捕获它的 move closure）在此离开定义它的
    /// callable：return 或交给 Value 形参（剩余分组 7）。先要求承载值的整个局部可用（前端同一位置先报
    /// L0131），再拒绝为 CLOSURE_ESCAPE（L0137）；不改变可用性，之后的交付照常。宿主负责识别借用闭包
    /// 与逃逸位置。只由 `check_flow` 检查。
    Escape(Argument),
    /// 跨线程实参中 move 闭包的一个捕获（Guide 07）。全部捕获在同一块中完成移动或复制后，
    /// 按整个实参区间检查能力；不再访问来源值。只由 `check_flow` 检查。
    ThreadCapture {
        /// 已形成捕获的来源槽。
        local: LocalId,
        /// 宿主由捕获来源类型查得的 Transferable 能力。
        transferable: bool,
    },
}

/// 带源码区间的操作。
#[derive(Clone, Debug)]
pub struct Statement {
    /// 操作本身。
    pub op: Op,
    /// 该操作对应的源码区间。
    pub span: Span,
}

/// 块的出口边。
#[derive(Clone, Copy, Debug)]
pub enum Edge {
    /// 函数返回。
    Return,
    /// 无条件跳转到指定块。
    Goto(BlockId),
    /// 二路分支，依次给出两个后继块。
    Branch(BlockId, BlockId),
}

/// CFG 基本块。
#[derive(Clone, Debug)]
pub struct Block {
    /// 块内操作，按执行顺序排列。
    pub statements: Vec<Statement>,
    /// 块的出口边。
    pub edge: Edge,
    /// 块在源码中的区间。
    pub span: Span,
}

/// 单个函数体的中立输入。
#[derive(Clone, Debug)]
pub struct Input {
    /// 输入源的字节长度，所有区间须落在其内。
    pub source_len: usize,
    /// 类型表，类型下标均指向这里。
    pub types: Vec<TypeClass>,
    /// 局部槽表，`LocalId` 指向这里。
    pub locals: Vec<Local>,
    /// Phase 2 已解析的直接同步、无失败、返回 Unit 的调用。每项按实参求值顺序列出对应形参。
    /// 同一声明在不同调用点若对应不同的形参序列，应分别建项。
    pub callees: Vec<Vec<Parameter>>,
    /// 入口块，下标指向 `blocks`。
    pub entry: BlockId,
    /// 块表，`BlockId` 指向这里。
    pub blocks: Vec<Block>,
}

#[cfg(kani)]
#[path = "input_kani.rs"]
mod input_kani;
