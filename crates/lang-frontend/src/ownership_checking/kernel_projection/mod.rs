//! 通用投影：把任意已通过 Phase 2 的顶层非泛型块函数投影成可用性内核输入。
//!
//! 只跟踪 Own 形参和局部中的移动专属槽。读取跟踪槽投影成单形参 Shared 调用，
//! 调用实参按 Phase 2 选中的形参模式投影成 `CallUnit` 操作数。语句级 `if`、`when`、
//! 循环和跳转建立控制流，嵌套作用域内的跟踪局部带显式存储寿命。凡是触及跟踪槽、
//! 但本切片尚不能投影的构造，一律以 `Err` 报告为范围外，不静默丢弃所有权效果。
mod borrow_for;
mod borrow_local;
mod borrow_return;
mod closure;
mod component;
mod control;
mod copyable;
mod element;
mod elvis;
mod escape;
mod expr;
mod field_arg;
mod intrinsic;
mod lambda_body;
mod producer;
mod reservation;
mod unselected;
mod write;

pub mod shadow;
mod source;

use crate::{
    ast::{ExpressionId, ItemId, StatementId},
    name_resolution::{CompilationUnitNames, SymbolKind, UnitDeclaration, UnitSymbolId},
    parser::{
        BinaryOperator, Expression, ForBinding, FunctionBody, FunctionForm, FunctionResultSource,
        Item, NameMarker, ParameterModeMarker, Statement, SyntaxAst,
    },
    type_checking::{
        BuiltinType, CompilationUnitTypes, Copyability, DestructuringMode, ParameterMode,
        UnitDestructuringComponent, UnitStatementId, UnitTypeId,
    },
};
use lang_frontend_kernel::Failure;
use lang_frontend_kernel::input::{
    Block, BlockId, Edge, Input, Local, LocalId, Mode, Op, Parameter, Root, Span,
    Statement as Step, TypeClass,
};
use lang_frontend_kernel::ownership::{
    check_flow_in_loop_order, check_flow_in_loop_order_with_round,
};
use source::{Source, bytes, type_class};

/// 投影结果：函数体的内核输入、各 lambda 体单独的内核输入（闭包捕获 L3），以及被跟踪的槽数
/// （为 0 时投影不含任何所有权效果）。输入不直接暴露，只经 [`Projection::check`] 合并判定：只检查
/// 外层会漏掉 lambda 体内的拒绝。
pub struct Projection {
    input: Input,
    /// 各 lambda 体的输入，带该 lambda 表达式的源码区间与形成处词法外层的循环头（见 `check`）。
    lambdas: Vec<Lambda>,
    /// 各循环的（循环头，循环体入口），交给内核界定循环条件（SPEC-1006）。
    bodies: Vec<(BlockId, BlockId)>,
    /// 被跟踪的槽数；为 0 时投影不含任何所有权效果。
    pub tracked: usize,
}

impl Projection {
    /// 没有 lambda 体输入时的唯一内核输入；有时报错，调用方须改用 [`Projection::check`]。只有需要
    /// 轨迹的测试使用。
    pub fn single(&self) -> Result<&Input, String> {
        if self.lambdas.is_empty() {
            Ok(&self.input)
        } else {
            Err("general: projection has lambda bodies; use the combined verdict".into())
        }
    }

    /// 合并判定：各输入依次检查，任一非拒绝的失败（范围外、输入无效）优先；否则任一拒绝即拒绝，
    /// 取区间最靠前者（前端按遍历次序报告，近似源码次序）。
    ///
    /// 前端在 lambda 形成处先查捕获可用，捕获不可用时报在体内的首次引用处，不再检查这个 lambda 的体
    /// （SPEC-0990）：外层因不可用被拒绝在某个 lambda 区间内时，忽略该 lambda 体的拒绝。体仍照常检查，
    /// 其范围外等非拒绝失败依旧优先。循环内形成的 lambda 只在外层的拒绝来自首轮时适用（SPEC-1012）：
    /// 那时捕获首轮已不可用，前端同样不查体；只经回边造成的不可用（如 move 捕获在形成处的移出到下一轮）
    /// 前端首轮照常检查体。
    ///
    /// 前端的循环体（含其中 lambda 的体）有错误时不做该循环的回边检查（SPEC-0996）：lambda 的体被
    /// 拒绝时，把形成处词法外层的循环头交给外层检查。
    pub fn check(&self) -> Result<(), Failure> {
        let bodies: Vec<_> = self
            .lambdas
            .iter()
            .map(|lambda| check_flow_in_loop_order(lambda.input.clone(), &[], &lambda.bodies))
            .collect();
        let quiet: Vec<BlockId> = self
            .lambdas
            .iter()
            .zip(&bodies)
            .filter(|(_, body)| matches!(body, Err(Failure::Reject { .. })))
            .flat_map(|(lambda, _)| lambda.loops.iter().copied())
            .collect();
        let (outer, first_round) =
            check_flow_in_loop_order_with_round(self.input.clone(), &quiet, &self.bodies);
        let failed_capture = match &outer {
            Err(Failure::Reject { code, span, .. })
                if matches!(*code, "MOVE_UNAVAILABLE" | "LOAN_UNAVAILABLE") =>
            {
                Some(*span)
            }
            _ => None,
        };
        let mut first: Option<Failure> = None;
        let lambdas = self.lambdas.iter().zip(bodies).map(|(lambda, body)| {
            let formed = lambda.formed;
            let unchecked = failed_capture.is_some_and(|at| {
                formed.start <= at.start && at.end <= formed.end && (!lambda.looped || first_round)
            });
            (body, unchecked)
        });
        for (verdict, unchecked) in std::iter::once((outer.clone(), false)).chain(lambdas) {
            // 循环中的拒绝按前端的报告次序取位置（SPEC-0978），判定与 check_flow 相同。
            match verdict {
                Ok(()) => {}
                Err(Failure::Reject { .. }) if unchecked => {}
                Err(reject @ Failure::Reject { .. }) => {
                    let earlier = match (&first, &reject) {
                        (None, _) => true,
                        (Some(Failure::Reject { span: old, .. }), Failure::Reject { span, .. }) => {
                            span.start < old.start
                        }
                        _ => false,
                    };
                    if earlier {
                        first = Some(reject);
                    }
                }
                Err(other) => return Err(other),
            }
        }
        first.map_or(Ok(()), Err)
    }
}

/// 名称解析到的值来源。
#[derive(Clone, Copy)]
enum Val {
    /// 跟踪槽及该次出现的区间。
    Place(LocalId, Span),
    /// 移动专属但未跟踪的借用形参；消费它属于范围外。
    Borrowed,
    /// 以跟踪槽为根的借用局部及该次出现的区间；读取它是一次 BorrowUse。
    Loan(lang_frontend_kernel::input::BorrowId, Span),
    /// 不涉及跟踪槽的值。
    Other,
}

/// 一个 lambda 体的内核输入，及它在外层中的形成信息。
struct Lambda {
    /// lambda 表达式的源码区间。
    formed: Span,
    /// 是否在循环内形成（见 [`Projection::check`]）。
    looped: bool,
    /// 形成处词法外层的循环头（外层输入中的块），由内向外。
    loops: Vec<BlockId>,
    input: Input,
    /// 体内各循环的（循环头，循环体入口），见 [`Projection::bodies`]。
    bodies: Vec<(BlockId, BlockId)>,
}

/// 一个循环：continue 目标、break 目标及进入循环体前的作用域深度。
struct Loop {
    header: BlockId,
    exit: BlockId,
    depth: usize,
    /// `for` 的隐藏 source 借用；`break` 在本轮作用域清理之后结束它。
    provider: Option<lang_frontend_kernel::input::BorrowId>,
}

struct Builder<'a> {
    src: Source<'a>,
    /// 整份源码文本；只用来识别不引入名称的 `_` binding。
    text: &'a str,
    span: Span,
    /// 按 Phase 2 类型身份去重的类型表；同一类型的槽共用下标，转移要求两侧相同。
    types: Vec<TypeClass>,
    type_ids: Vec<UnitTypeId>,
    locals: Vec<Local>,
    symbols: Vec<(UnitSymbolId, LocalId)>,
    /// 形参占据跟踪槽表的前缀；此后的槽都是函数体内声明的局部。
    parameters: usize,
    /// 出现在独占位置的符号；其中的 Copyable 局部与形参建跟踪槽（K4，见 `copyable`）。
    exclusive_copyables: Vec<UnitSymbolId>,
    borrowed: Vec<UnitSymbolId>,
    /// 以未跟踪的 Copyable 值为根的借用局部（见 `borrow_local`）。
    copyable_borrows: Vec<UnitSymbolId>,
    /// 值携带借用捕获的局部（Guide 07 borrowed closure 及捕获它的 move closure，见 `escape`）。
    borrowed_closures: Vec<UnitSymbolId>,
    callees: Vec<Vec<Parameter>>,
    blocks: Vec<Block>,
    current: BlockId,
    /// 每层词法作用域内按声明顺序开放的显式寿命槽；第 0 层是函数根。
    scopes: Vec<Vec<LocalId>>,
    loops: Vec<Loop>,
    /// lambda 体的投影：形成处是否在外层的循环内（前端按词法判断循环内的借用局部与闭包局部）。
    enclosing_loop: bool,
    /// 借用返回函数的来源合同；为 None 时返回值整值交付。
    borrow_return: Option<borrow_return::BorrowReturn>,
    /// 已证明来源的那个返回借用调用；其余借用结果调用都在范围外。
    allowed_borrow_call: Option<crate::ast::ExpressionId>,
    /// 函数体是否满足前端借用调用实参的直线条件（无 if、when、return、二元运算与循环）。
    straight: bool,
    /// Inout 形参；前端不把它们作为借用调用实参的来源根（独占绑定）。
    inout_parameters: Vec<UnitSymbolId>,
    /// MoveOnly 的 Inout 形参槽：入口已初始化、可变、不由本函数析构（内核根能力 Exclusive）。
    /// Guide 10 不允许从中移出（L0133）：内核拒绝这类移出，宿主仍把它们记为范围外，作为第二道防线
    /// （见 `push`）。
    exclusive: Vec<LocalId>,
    /// 投影过程中发现、但发出点无法直接返回的范围外原因。
    /// 函数带 `borrow` 扩展 receiver：`this` 是 Borrow 形参。
    borrowed_receiver: bool,
    fault: Option<&'static str>,
    /// 以跟踪槽为根的借用局部，按创建顺序编号。
    loans: Vec<borrow_local::Loan>,
    /// 已投影的 lambda 体的内核输入（闭包捕获 L3），含其中嵌套的 lambda 体，各带形成处所在的块。
    lambdas: Vec<(BlockId, Lambda)>,
    /// lambda 体内移动专属的 move 捕获槽：体内移出它 Guide 未作规定，记为范围外（见 `push`）。
    owned_captures: Vec<LocalId>,
    /// 已降级循环的（循环头，循环体入口）（SPEC-1006）。
    loop_bodies: Vec<(BlockId, BlockId)>,
    /// 同一调用中经成员折算为整根共享保留、正被后续操作数触及的根（SPEC-1005）：操作数求值期间对它们
    /// 只能共享使用，其余使用记为范围外（见 `push`）。
    shared_only: Vec<LocalId>,
    /// 正在求值实参的调用（由外向内）。实参中的跳转离开时，已求值的操作数照常交给内核检查
    /// （见 `abandon_pending`）。
    pending: Vec<PendingCall>,
}

/// 正在求值实参的调用：创建时的循环层数、调用区间，以及已求值的跟踪操作数（同 `CallUnit`）。
struct PendingCall {
    loops: usize,
    span: Span,
    /// receiver 在全部实参之后才检查（下标赋值）。
    late_receiver: bool,
    /// 晚检查的 receiver 产生的操作数个数（0 或 1），跳转时不在部分调用中。
    skip: usize,
    /// 当前操作数求值期间开启的隐藏共享借用。
    held: Vec<lang_frontend_kernel::input::BorrowId>,
    parameters: Vec<Parameter>,
    arguments: Vec<lang_frontend_kernel::input::Argument>,
    reserved_receiver: bool,
}

/// 把单元中一个顶层函数声明投影为内核输入。`source` 是该函数所在源文件的完整文本；`ast`、
/// `names`、`typed` 是同一单元通过名称与类型检查后的产物。无法证明的形态以 `Err` 返回范围外
/// 原因，不 panic。
pub fn project_function(
    source: &str,
    ast: &SyntaxAst,
    names: &CompilationUnitNames,
    typed: &CompilationUnitTypes,
    decl: &UnitDeclaration,
) -> Result<Projection, String> {
    {
        let src = Source {
            ast,
            names,
            typed,
            unit: decl.source_unit(),
        };
        let node = ast.items().get(decl.root()).map_err(source::message)?;
        let Item::Function {
            extension_receiver,
            parameters,
            form,
            ..
        } = src.item(decl.root())?
        else {
            return Err("general: expected a top-level function".into());
        };
        // 扩展函数只开放受信标准扩展，receiver 只能是 `borrow`（Guide 05）：`this` 按 Borrow 形参处理。
        let borrowed_receiver = extension_receiver.is_some();
        if borrowed_receiver && !receiver_is_borrow(ast, decl.root())? {
            return Err("general: extension receiver without `borrow`".into());
        }
        // 表达式体 `= expression` 等价于只含 `return expression` 的块；只有声明、没有体的函数没有
        // 可检查的所有权效果（前端接受），形参建槽后直接返回。
        let (body, result): (_, Option<(FunctionResultSource, _)>) = match form {
            FunctionForm::ImplicitUnitBlock(block) => (Some(Ok(*block)), None),
            FunctionForm::Explicit {
                result_source,
                type_ref,
                body,
                ..
            } => {
                let body = match body {
                    FunctionBody::Block(block) => Some(Ok(*block)),
                    FunctionBody::Expression { expression, .. } => Some(Err(*expression)),
                    FunctionBody::Absent => None,
                };
                (body, result_source.map(|result| (result, *type_ref)))
            }
            FunctionForm::ImplicitUnitAbsent => (None, None),
        };
        // 借用返回签名没有体证明来源，前端报 L0164。
        if body.is_none() && result.is_some() {
            return Err("general: borrowed result declaration without a body".into());
        }
        let mut builder = Builder::new(src, source, bytes(node.span()), borrowed_receiver)?;
        builder.reject_lambda_results(node.span(), body.and_then(|body| body.err()))?;
        if let Some((result, type_ref)) = result {
            let contract = builder.borrow_return_contract(result, type_ref, parameters, source)?;
            builder.borrow_return = Some(contract);
        }
        builder.current = builder.block();
        for parameter in parameters {
            let NameMarker::Present(name) = parameter.name else {
                return Err("general: unnamed parameter".into());
            };
            let symbol = builder.src.symbol_at(name, SymbolKind::ValueParameter)?;
            let mode = match parameter.mode_marker {
                Some(ParameterModeMarker::Own(_)) => ParameterMode::Value,
                Some(ParameterModeMarker::Inout(_)) => ParameterMode::Inout,
                _ => ParameterMode::Borrow,
            };
            builder.bind_parameter(symbol, mode, bytes(parameter.span))?;
        }
        builder.parameters = builder.locals.len();
        match body {
            Some(Ok(block)) => {
                builder.statements(builder.src.block(block)?, false)?;
                builder.close_loans(0);
            }
            Some(Err(expression)) => {
                builder.returned(expression)?;
                builder.close_to(0);
            }
            None => {}
        }
        builder.finish(Edge::Return);
        builder.into_projection()
    }
}

impl<'a> Builder<'a> {
    /// 以 `span` 为 callable 区间的空 Builder（具名函数或 lambda 体）。
    fn new(
        src: Source<'a>,
        text: &'a str,
        span: Span,
        borrowed_receiver: bool,
    ) -> Result<Self, String> {
        let mut builder = Builder {
            src,
            text,
            span,
            types: Vec::new(),
            type_ids: Vec::new(),
            locals: Vec::new(),
            symbols: Vec::new(),
            parameters: 0,
            exclusive_copyables: Vec::new(),
            borrowed: Vec::new(),
            copyable_borrows: Vec::new(),
            borrowed_closures: Vec::new(),
            callees: Vec::new(),
            blocks: Vec::new(),
            current: 0,
            scopes: vec![Vec::new()],
            loops: Vec::new(),
            enclosing_loop: false,
            pending: Vec::new(),
            borrow_return: None,
            allowed_borrow_call: None,
            straight: false,
            inout_parameters: Vec::new(),
            exclusive: Vec::new(),
            borrowed_receiver,
            fault: None,
            loans: Vec::new(),
            lambdas: Vec::new(),
            owned_captures: Vec::new(),
            loop_bodies: Vec::new(),
            shared_only: Vec::new(),
        };
        builder.straight = builder.straight_function()?;
        builder.exclusive_copyables = builder.exclusive_names()?;
        Ok(builder)
    }

    /// 表达式内（含自身）是否有 Nothing 类型的子表达式：其中的跳转或 Nothing 调用可能让整个表达式
    /// 离开，前端随后不再检查所在调用或赋值。
    pub(super) fn has_nothing(&self, expr: ExpressionId) -> Result<bool, String> {
        let span = self.src.expression(expr)?.span();
        let nothing = self.src.builtin(BuiltinType::Nothing)?;
        Ok(self.src.ast.expressions().iter().any(|(id, node)| {
            let inner = node.span();
            span.start() <= inner.start()
                && inner.end() <= span.end()
                && self.src.typed.expression_type(self.src.id(id)) == Some(nothing)
        }))
    }

    /// 是否为 Nothing 类型的调用：它不返回，其后的代码不可达，前端不检查。
    pub(super) fn diverges(&self, expr: ExpressionId) -> Result<bool, String> {
        let nothing = self.src.builtin(BuiltinType::Nothing)?;
        Ok(matches!(
            self.src.expression(expr)?.payload(),
            Expression::Call { .. }
        ) && self.src.typed.expression_type(self.src.id(expr)) == Some(nothing))
    }

    /// 按形参模式给跟踪类型的形参建槽并初始化。
    fn bind_parameter(
        &mut self,
        symbol: UnitSymbolId,
        mode: ParameterMode,
        span: Span,
    ) -> Result<(), String> {
        if mode == ParameterMode::Inout {
            self.inout_parameters.push(symbol);
        }
        let copyable = self.tracked_copyable(symbol)?;
        let Some(class) = self.move_only(symbol)?.or(copyable) else {
            return Ok(());
        };
        match mode {
            ParameterMode::Value => {
                let local = self.local(symbol, class, false, false);
                self.push(Op::Init(local), span);
            }
            // Inout 形参是调用者已初始化 place 的独占绑定：整值替换、读取与再借用与可变
            // 局部相同，冲突由内核的借用检查判定。
            ParameterMode::Inout => {
                let local = self.local(symbol, class, true, false);
                self.locals[local].root = Root::Exclusive;
                self.push(Op::Init(local), span);
                // Copyable 值从中复制不是移出。
                if copyable.is_none() {
                    self.exclusive.push(local);
                }
            }
            // Borrow 形参（含省略模式）绑定调用者的 place，只能共享使用（K0 的 Shared 根）：
            // 移出由内核报告（L0133），独占借用整根或其字段按可写性判定（L0134）。
            ParameterMode::Borrow => {
                let local = self.local(symbol, class, false, false);
                self.locals[local].root = Root::Shared;
                self.push(Op::Init(local), span);
            }
        }
        Ok(())
    }

    /// 已 finish 的 Builder 交出投影结果。
    fn into_projection(self) -> Result<Projection, String> {
        if let Some(reason) = self.fault {
            return Err(reason.into());
        }
        // 形成处不可达的 lambda 不会被创建，前端也不检查它的体。
        let reachable = reachable_blocks(&self.blocks);
        let lambdas: Vec<Lambda> = self
            .lambdas
            .into_iter()
            .filter_map(|(block, lambda)| reachable[block].then_some(lambda))
            .collect();
        // lambda 体的槽同样是本函数的所有权效果。
        let tracked =
            self.locals.len() + lambdas.iter().map(|l| l.input.locals.len()).sum::<usize>();
        Ok(Projection {
            input: Input {
                source_len: self.text.len(),
                types: self.types,
                locals: self.locals,
                callees: self.callees,
                entry: 0,
                blocks: self.blocks,
            },
            lambdas,
            bodies: self.loop_bodies,
            tracked,
        })
    }
}

/// 从入口块（0）可达的块。
fn reachable_blocks(blocks: &[Block]) -> Vec<bool> {
    let mut seen = vec![false; blocks.len()];
    let mut pending = vec![0];
    while let Some(block) = pending.pop() {
        if std::mem::replace(&mut seen[block], true) {
            continue;
        }
        match blocks[block].edge {
            Edge::Return => {}
            Edge::Goto(next) => pending.push(next),
            Edge::Branch(left, right) => pending.extend([left, right]),
        }
    }
    seen
}

impl Builder<'_> {
    fn block(&mut self) -> BlockId {
        self.blocks.push(Block {
            statements: Vec::new(),
            edge: Edge::Return,
            span: self.span,
        });
        self.blocks.len() - 1
    }

    fn push(&mut self, op: Op, span: Span) {
        let consumed = match &op {
            Op::Move(local)
            | Op::Transfer { from: local, .. }
            | Op::BindOwn { from: local, .. } => vec![*local],
            // 两个操作数按源码次序排列，不区分哪个是 Own：一并计入，只会更保守。
            Op::CallSharedFieldOwn { arguments, .. } => arguments.iter().map(|a| a.local).collect(),
            Op::ReplaceFrom { source, .. } => vec![source.local],
            Op::CallUnit {
                callee, arguments, ..
            } => arguments
                .iter()
                .zip(&self.callees[*callee])
                // 带字段的 Own 实参是复制，不是移出。
                .filter(|(argument, parameter)| {
                    parameter.mode == Mode::Own && argument.field.is_none()
                })
                .map(|(argument, _)| argument.local)
                .collect(),
            _ => Vec::new(),
        };
        if consumed.iter().any(|local| self.exclusive.contains(local)) {
            self.fault = Some("general: moves out of an inout parameter");
        }
        if consumed
            .iter()
            .any(|local| self.owned_captures.contains(local))
        {
            self.fault = Some("general: lambda moves out of an owned capture");
        }
        if self.touches_shared_only(&op) {
            self.fault = Some("general: operand touches a root reserved by the same call");
        }
        self.blocks[self.current].statements.push(Step { op, span });
    }

    /// `op` 是否以共享使用之外的方式触及 `shared_only` 中的根：只有 Shared 实参、按值复制的字段实参
    /// 与非独占借用算共享使用（SPEC-1005）。
    fn touches_shared_only(&self, op: &Op) -> bool {
        let guarded = |local: &LocalId| self.shared_only.contains(local);
        match op {
            Op::CallUnit {
                callee, arguments, ..
            } => arguments
                .iter()
                .zip(&self.callees[*callee])
                .any(|(argument, parameter)| {
                    guarded(&argument.local)
                        && !(parameter.mode == Mode::Shared
                            || parameter.mode == Mode::Own && argument.field.is_some())
                }),
            Op::BorrowOpen {
                source, exclusive, ..
            } => *exclusive && guarded(&source.local),
            Op::BorrowUse(_) | Op::BorrowClose(_) | Op::StorageLive(_) | Op::StorageDead(_) => {
                false
            }
            Op::Init(local) | Op::ReplaceFresh(local) | Op::Move(local) => guarded(local),
            Op::ReplaceFrom { source, to } => guarded(&source.local) || guarded(to),
            Op::Transfer { from, to } | Op::BindOwn { from, to } => guarded(from) || guarded(to),
            Op::CallSharedFieldOwn { arguments, .. } => {
                arguments.iter().any(|argument| guarded(&argument.local))
            }
            Op::Write(argument) | Op::Escape(argument) => guarded(&argument.local),
            Op::MoveComponent { place, .. } => guarded(&place.local),
        }
    }

    /// 以 `edge` 结束当前块，并转入一个新块；跳转之后的语句落在不可达块中。
    fn finish(&mut self, edge: Edge) {
        self.blocks[self.current].edge = edge;
    }

    /// 是否在循环内，含 lambda 形成处外层的循环。
    pub(super) fn within_loop(&self) -> bool {
        self.enclosing_loop || !self.loops.is_empty()
    }

    fn jump(&mut self, edge: Edge) {
        self.finish(edge);
        self.current = self.block();
    }

    /// 内核类型类别。资源性未定的移动专属类型（类型参数、含类型参数的类型、接口）按词法资源处理，
    /// 与前端析构规划对未定资源性的保守默认（不按 ASAP 析构）一致；内核的移动与借用判定不区分
    /// 两类移动专属类型。
    pub(super) fn class_of(&self, ty: UnitTypeId) -> Result<TypeClass, String> {
        let typed = self.src.typed;
        if typed.copyability(ty) == Copyability::MoveOnly && typed.is_resource_type(ty).is_none() {
            return Ok(TypeClass::LexicalResource);
        }
        type_class(typed, ty)
    }

    /// 结果类型待最终选择的调用（未解析的成员调用等）：前端不把其中的实参当作移动，语义待最终
    /// 类型；触及跟踪值时报告范围外。`to` 的结果待定时同上，已解析为 `Pair` 时前端把操作数移入，
    /// 宿主未建模，一律报告范围外。
    pub(super) fn reject_deferred_call(&self, expr: ExpressionId) -> Result<(), String> {
        let payload = self.src.expression(expr)?.payload();
        let to = matches!(
            payload,
            Expression::Binary {
                operator: BinaryOperator::To,
                ..
            }
        );
        if to && self.touches(expr)? {
            return Err("general: `to` touches a tracked value".into());
        }
        let call = matches!(payload, Expression::Call { .. });
        let deferred = self
            .src
            .typed
            .expression_type(self.src.id(expr))
            .is_some_and(|ty| self.src.typed.copyability(ty) == Copyability::Unknown);
        if call && deferred && self.touches(expr)? && self.unselected_reads(expr)?.is_none() {
            return Err("general: deferred call touches a tracked value".into());
        }
        Ok(())
    }

    /// 符号类型为移动专属时返回其类型与类别；Copyable 返回 None。类型待最终选择（Unknown）的符号
    /// 同样不建槽：前端只在交付这类值时报内部错误（不可对照），单纯绑定与成员读取不检查。
    fn move_only(&self, symbol: UnitSymbolId) -> Result<Option<(UnitTypeId, TypeClass)>, String> {
        let ty = self
            .src
            .typed
            .symbol_type(symbol)
            .ok_or("general: unresolved symbol type")?;
        if self.src.typed.copyability(ty) == Copyability::Unknown {
            return Ok(None);
        }
        match self.class_of(ty)? {
            TypeClass::Copyable => Ok(None),
            class => Ok(Some((ty, class))),
        }
    }

    /// 前端类型在内核类型表中的下标，首次出现时登记。
    fn type_index(&mut self, id: UnitTypeId, class: TypeClass) -> usize {
        match self.type_ids.iter().position(|known| *known == id) {
            Some(index) => index,
            None => {
                self.type_ids.push(id);
                self.types.push(class);
                self.types.len() - 1
            }
        }
    }

    fn local(
        &mut self,
        symbol: UnitSymbolId,
        (id, class): (UnitTypeId, TypeClass),
        mutable: bool,
        scoped: bool,
    ) -> LocalId {
        let ty = self.type_index(id, class);
        self.locals.push(Local {
            ty,
            mutable,
            scoped,
            root: Root::Owned,
        });
        let local = self.locals.len() - 1;
        self.symbols.push((symbol, local));
        local
    }

    /// 读取跟踪槽：投影成单形参 Shared 调用，使内核检查其可用性。
    fn read(&mut self, local: LocalId, span: Span) {
        self.callees.push(vec![Parameter {
            ty: self.locals[local].ty,
            mode: Mode::Shared,
        }]);
        let callee = self.callees.len() - 1;
        self.push(
            Op::CallUnit {
                reserved_receiver: false,
                callee,
                arguments: vec![lang_frontend_kernel::input::Argument {
                    local,
                    span,
                    field: None,
                    receiver: false,
                    name: None,
                }],
            },
            span,
        );
    }

    /// 关闭深度大于 `depth` 的各层作用域中仍开放的槽，由内向外、按声明逆序。
    /// 先关闭这些作用域中仍持有的借用局部，借用可能以其中的槽为根。
    fn close_to(&mut self, depth: usize) {
        self.close_loans(depth + 1);
        self.close_storage_to(depth);
    }

    pub(super) fn close_storage_to(&mut self, depth: usize) {
        let closing: Vec<LocalId> = self.scopes[depth + 1..]
            .iter()
            .rev()
            .flat_map(|scope| scope.iter().rev().copied())
            .collect();
        for local in closing {
            self.push(Op::StorageDead(local), self.span);
        }
    }

    /// 在新的词法作用域中投影一组语句，正常离开时按声明逆序关闭本层槽。
    fn scoped(&mut self, elements: &[StatementId]) -> Result<(), String> {
        self.scoped_result(elements, false)
    }

    /// 同 `scoped`；`result` 时末尾的表达式语句是本臂交出的移动专属值，在本层关闭之前移出。
    fn scoped_result(&mut self, elements: &[StatementId], result: bool) -> Result<(), String> {
        self.scopes.push(Vec::new());
        self.statements(elements, result)?;
        let depth = self.scopes.len() - 2;
        self.close_to(depth);
        self.forget_loans(depth + 1);
        self.scopes.pop();
        Ok(())
    }

    fn arm(&mut self, id: StatementId) -> Result<(), String> {
        self.result_arm(id, false)
    }

    /// `if`/`when` 的臂。前端 `control_result_usage`：控制表达式的类型移动专属时，各臂的尾值被
    /// 移出（语句位置也一样）；否则尾值只被读取。
    pub(super) fn result_arm(&mut self, id: StatementId, result: bool) -> Result<(), String> {
        match self.src.statement(id)?.payload() {
            Statement::ControlBody { elements } | Statement::Block { elements } => {
                let elements = elements.clone();
                self.scoped_result(&elements, result)
            }
            _ => self.scoped_result(&[id], result),
        }
    }

    fn statement(&mut self, id: StatementId) -> Result<(), String> {
        let node = self.src.statement(id)?;
        let span = bytes(node.span());
        match node.payload() {
            Statement::Block { elements } => {
                let elements = elements.clone();
                self.scoped(&elements)
            }
            Statement::LocalVariable { declaration } => self.declare(*declaration, span),
            Statement::LocalDestructuring {
                initializer,
                bindings,
                ..
            } => {
                let initializer = *initializer;
                let fact = self
                    .src
                    .typed
                    .destructuring(UnitStatementId::new(self.src.unit, id))
                    .filter(|fact| fact.mode() == DestructuringMode::Consume)
                    .cloned();
                if let Some(fact) = fact {
                    return self.consuming_destructuring(initializer, fact.components(), span);
                }
                // Copy 模式或 `componentN()` 解构：只读取源值，移动专属分量报告范围外。
                if self.touches(initializer)? || self.any_move_only(bindings)? {
                    return Err("general: destructuring of a move-only value".into());
                }
                self.effects(initializer)
            }
            Statement::While {
                condition, body, ..
            } => {
                let header = self.block();
                self.finish(Edge::Goto(header));
                self.current = header;
                // 条件每轮都求值，属于循环内（分量移出等闸门据此报告范围外）。
                let outer = std::mem::replace(&mut self.enclosing_loop, true);
                self.read_expr(*condition)?;
                self.enclosing_loop = outer;
                self.looped(header, *body, None)
            }
            Statement::For {
                binding,
                source,
                body,
                ..
            } => {
                let names = match binding {
                    ForBinding::Name(name) => vec![*name],
                    ForBinding::Destructuring { names, .. } => names.clone(),
                };
                self.borrow_elements(&names)?;
                let provider = self.provider(*source, span)?;
                let header = self.block();
                self.finish(Edge::Goto(header));
                self.current = header;
                self.looped(header, *body, provider)
            }
            Statement::Loop { body, .. } => {
                let header = self.block();
                self.finish(Edge::Goto(header));
                self.current = header;
                let exit = self.block();
                // `loop` 没有条件出口：循环头单独成块、只通往循环体，循环体开头的 `break` 分支因此
                // 不是循环头的出口（内核循环报告次序把回边状态只送往循环头的出口，SPEC-1004）。
                let entry = self.block();
                self.finish(Edge::Goto(entry));
                self.current = entry;
                self.loop_bodies.push((header, entry));
                self.loops.push(Loop {
                    header,
                    exit,
                    depth: self.scopes.len() - 1,
                    provider: None,
                });
                self.arm(*body)?;
                self.loops.pop();
                self.finish(Edge::Goto(header));
                self.current = exit;
                Ok(())
            }
            Statement::Expression { expression } => self.expression_statement(*expression),
            Statement::Error | Statement::LambdaBody { .. } | Statement::ControlBody { .. } => {
                Err("general: unexpected statement".into())
            }
        }
    }

    /// 一组绑定名中是否有移动专属类型的符号；本切片不跟踪这些绑定。
    fn any_move_only(&self, names: &[NameMarker]) -> Result<bool, String> {
        let resolution = self.src.names.source_units()[self.src.unit.index()].resolution();
        for marker in names {
            let NameMarker::Present(span) = marker else {
                continue;
            };
            let Some(symbol) = resolution.symbols().iter().find(|s| s.span() == *span) else {
                return Err("general: unresolved binding".into());
            };
            let symbol = UnitSymbolId::new(self.src.unit, symbol.id());
            if self.move_only(symbol)?.is_some() {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// 当前块是循环头：分出循环体与出口，循环体末尾回到头部。带 source 借用时，正常耗尽
    /// 经单独的块结束它再到出口，`break` 自行结束后直达出口，两条路径不会重复关闭。
    fn looped(
        &mut self,
        header: BlockId,
        body: StatementId,
        provider: Option<lang_frontend_kernel::input::BorrowId>,
    ) -> Result<(), String> {
        let entry = self.block();
        let exit = self.block();
        let done = if provider.is_some() {
            self.block()
        } else {
            exit
        };
        self.finish(Edge::Branch(entry, done));
        self.current = entry;
        self.loop_bodies.push((header, entry));
        self.loops.push(Loop {
            header,
            exit,
            depth: self.scopes.len() - 1,
            provider,
        });
        self.arm(body)?;
        self.loops.pop();
        self.finish(Edge::Goto(header));
        if let Some(provider) = provider {
            self.current = done;
            self.push(Op::BorrowClose(provider), self.span);
            self.loans[provider].open = false;
            self.finish(Edge::Goto(exit));
        }
        self.current = exit;
        Ok(())
    }

    /// value class 的消费式结构解构（Guide 12）：先消费整个源值（跟踪槽被移出，部分移出与借用来源
    /// 报告范围外），再一次性把各分量交给新绑定；移动专属分量各建一个不可变槽。
    fn consuming_destructuring(
        &mut self,
        initializer: ExpressionId,
        components: &[UnitDestructuringComponent],
        span: Span,
    ) -> Result<(), String> {
        self.consume(initializer)?;
        for component in components {
            let symbol = component.symbol();
            let Some(class) = self.move_only(symbol)? else {
                continue;
            };
            let local = self.open_local(symbol, class, false, span);
            self.push(Op::Init(local), span);
        }
        Ok(())
    }

    /// 为局部绑定建槽；在嵌套作用域中登记到当前作用域并开始其存储。
    fn open_local(
        &mut self,
        symbol: UnitSymbolId,
        class: (UnitTypeId, TypeClass),
        mutable: bool,
        span: Span,
    ) -> LocalId {
        let scoped = self.scopes.len() > 1;
        let local = self.local(symbol, class, mutable, scoped);
        if scoped {
            self.scopes.last_mut().expect("作用域栈非空").push(local);
            self.push(Op::StorageLive(local), span);
        }
        local
    }

    fn declare(&mut self, declaration: crate::ast::ItemId, span: Span) -> Result<(), String> {
        let Item::Variable {
            kind,
            name: NameMarker::Present(name),
            initializer,
            ..
        } = self.src.item(declaration)?
        else {
            return Err("general: unnamed local".into());
        };
        let symbol = self.src.symbol_at(*name, SymbolKind::Variable)?;
        // 移动专属元素的下标作初值时，前端按普通 `val` 处理（尝试移出元素，L0136）（SPEC-1008）。
        if matches!(kind, crate::parser::VariableKind::BorrowVal(_))
            && !self.borrows_a_move_only_element(symbol, *initializer)?
        {
            return self.declare_borrow(symbol, *initializer, span);
        }
        let mutable = matches!(kind, crate::parser::VariableKind::Var);
        if self.declare_closure(symbol, mutable, *initializer, span)? {
            return Ok(());
        }
        // 携带借用的闭包值登记到局部，之后的逃逸由 `escape` 检查；可重新赋值的不跟踪。
        if self.carries_borrow(*initializer)? {
            if mutable {
                return Err("general: var holding a borrowed closure".into());
            }
            self.borrowed_closures.push(symbol);
        } else if self.hides_borrowed_closure(*initializer)? {
            return Err("general: borrowed closure through a control expression".into());
        }
        let Some(class) = self.move_only(symbol)?.or(self.tracked_copyable(symbol)?) else {
            return self.effects(*initializer);
        };
        let mut value = if self.reject_component_move(*initializer)? {
            Val::Other
        } else {
            self.value(*initializer)?
        };
        if let Val::Place(from, at) = value
            && self.type_ids[self.locals[from].ty] != class.0
        {
            // 如 `val y: R? = x`：源整体移出，目标以转换后的新值初始化；内核的 Transfer 要求同类型。
            self.push(Op::Move(from), at);
            value = Val::Other;
        }
        let local = self.open_local(symbol, class, mutable, span);
        match value {
            Val::Place(from, at) => self.push(Op::Transfer { from, to: local }, at),
            Val::Borrowed => {
                return Err("general: local initialized from a borrowed parameter".into());
            }
            Val::Loan(..) => return Err("general: local initialized from a borrow local".into()),
            Val::Other => self.push(Op::Init(local), span),
        }
        Ok(())
    }
}

/// 声明前缀的 receiver mode 是否为显式 `borrow`；修饰符保存在从声明根向内包裹函数的
/// `Item::Modified` 链上。
fn receiver_is_borrow(ast: &SyntaxAst, mut item: ItemId) -> Result<bool, String> {
    while let Item::Modified {
        modifiers,
        declaration,
    } = ast.items().get(item).map_err(source::message)?.payload()
    {
        if matches!(
            modifiers.receiver_mode,
            Some(ParameterModeMarker::Borrow(_))
        ) {
            return Ok(true);
        }
        item = *declaration;
    }
    Ok(false)
}
