//! 闭包捕获 L1（闭包捕获提案 §3）：lambda 直接作 Borrow 实参时，每个捕获在 lambda 的实参位置投影为
//! 本次调用的操作数（共享捕获为根上的 Shared 实参，mutating 捕获为 Inout 实参），调用返回后不保留；
//! move lambda 在形成处对 Copyable 捕获读取、对移动专属捕获移出。lambda 体按捕获的绑定单独投影
//! （L3b，见 `lambda_body`），体内对捕获的移出与独占使用由体的输入或写入闸门判定。
use super::borrow_local::{ClosureHold, Loan};
use super::lambda_body::Binding;
use super::{Builder, Val};
use crate::{
    ast::{ExpressionId, StatementId},
    name_resolution::{UnitReferenceTarget, UnitSymbolId},
    parser::{Expression, Statement},
    type_checking::{
        Copyability, ParameterMode, UnitCallReceiverOrigin, UnitStatementId, UnitTransferability,
    },
};
use lang_frontend_kernel::input::{
    Argument, BorrowKind, Mode, Op, Parameter, Root, Span, TypeClass,
};
use std::collections::BTreeSet;

/// lambda 对一个外层符号的捕获：首次引用处解析出的值，以及体内是否直接给它赋值（mutating）。
struct Capture {
    symbol: UnitSymbolId,
    value: Val,
    exclusive: bool,
}

impl Builder<'_> {
    /// lambda 直接作 Borrow 实参时，把每个捕获作为本次调用的操作数（形参与首次引用处的实参）追加并
    /// 返回 true；不是有捕获的普通 lambda 时返回 false（无捕获的 lambda 仍走原有处理）。借用形参的
    /// 共享捕获不产生操作数。
    pub(super) fn immediate_lambda(
        &mut self,
        expr: ExpressionId,
        parameters: &mut Vec<Parameter>,
        arguments: &mut Vec<Argument>,
    ) -> Result<bool, String> {
        let Expression::Lambda { move_span, .. } = self.src.expression(expr)?.payload() else {
            return Ok(false);
        };
        // 不捕获跟踪值的 lambda（含体内另有嵌套 lambda 的）交给体的投影（闭包捕获 L3）。
        if move_span.is_some() || !self.touches(expr)? {
            return Ok(false);
        }
        let captures = self.captures(expr)?;
        if captures.is_empty() {
            return Ok(false);
        }
        self.check_lambda_body(expr, &captures, false)?;
        self.project_lambda_body(expr, &bindings(&captures))?;
        let mut operands = Vec::new();
        for capture in captures {
            match capture.value {
                Val::Place(local, at) => {
                    let mode = if capture.exclusive {
                        Mode::Inout
                    } else {
                        Mode::Shared
                    };
                    operands.push((mode, local, at));
                }
                // 未跟踪的移动专属绑定（`for` 元素绑定及以它为根的借用局部）在体内总是可用；共享捕获
                // 只读，体内的移出与独占使用由体的输入与写入闸门判定，调用期间没有可冲突的访问。
                Val::Borrowed if !capture.exclusive => {}
                _ => return Err("general: lambda captures an unproven value".into()),
            }
        }
        for (mode, local, span) in operands {
            let ty = self.locals[local].ty;
            parameters.push(Parameter { ty, mode });
            let receiver = false;
            let field = None;
            arguments.push(Argument {
                local,
                span,
                field,
                element: None,
                receiver,
                name: None,
            });
        }
        Ok(true)
    }

    /// move lambda 的形成（Guide 07 Move Closure）：Copyable 捕获复制快照（读取），移动专属捕获从
    /// 源移出。Borrow 与 Inout 形参的移动由内核报 MOVE_BORROWED，借用形参等已跟踪非拥有根报 L0138。
    pub(super) fn form_move_lambda(&mut self, expr: ExpressionId) -> Result<(), String> {
        let captures = self.captures(expr)?;
        if captures.iter().any(|capture| capture.exclusive) {
            return Err("general: move lambda writes a captured place".into());
        }
        self.check_lambda_body(expr, &captures, true)?;
        let moved: Vec<_> = captures
            .iter()
            .map(|capture| (capture.symbol, Binding::Moved))
            .collect();
        self.project_lambda_body(expr, &moved)?;
        for capture in captures {
            match capture.value {
                Val::Place(local, at)
                    if self.types[self.locals[local].ty] == TypeClass::Copyable =>
                {
                    self.read(local, at);
                }
                Val::Place(local, at) => self.push(Op::MoveCapture(local), at),
                _ => return Err("general: move lambda captures a borrowed value".into()),
            }
        }
        Ok(())
    }

    /// 跨线程交付检查全部实际捕获。只读的 Copyable 快照通常没有跟踪槽，使用代理传递其类型能力，
    /// 不改变源绑定的跟踪方式，也不在形成后再次读取源槽（SPEC-1067）。
    pub(super) fn thread_captures(&mut self, lambda: ExpressionId, at: Span) -> Result<(), String> {
        let span = self.src.expression(lambda)?.span();
        let mut seen = BTreeSet::new();
        for (id, node) in self.src.ast.expressions().iter() {
            let inner = node.span();
            if inner.start() < span.start()
                || span.end() < inner.end()
                || !matches!(node.payload(), Expression::Name)
            {
                continue;
            }
            let Some(symbol) = self.captured_symbol(id, span)? else {
                continue;
            };
            if !seen.insert(symbol) {
                continue;
            }
            let ty = self
                .src
                .typed
                .symbol_type(symbol)
                .ok_or("general: thread capture without a type")?;
            let local = match self.name(id)? {
                Some(Val::Place(local, _)) => local,
                Some(Val::Other) if self.src.typed.copyability(ty) == Copyability::Copyable => {
                    self.copyable_shared_proxy()
                }
                _ => continue,
            };
            let transferable =
                self.src.typed.transferability(ty) == UnitTransferability::Transferable;
            self.push(
                Op::ThreadCapture {
                    local,
                    transferable,
                },
                at,
            );
        }
        Ok(())
    }

    /// 捕获集合（Guide 07 Capture 身份）：体内解析到外层跟踪槽、借用形参或借用局部的名称，按符号
    /// 去重，取首次引用。体内直接赋值的捕获为 mutating；只接受本函数 Copyable 可变局部（前端对
    /// `inout` 形参报 L0135，移动专属捕获的写入另有存储条件）；以跟踪槽捕获为根的字段链目标
    /// 保持共享捕获（SPEC-1011），其余赋值目标报告范围外。
    fn captures(&self, lambda: ExpressionId) -> Result<Vec<Capture>, String> {
        let span = self.src.expression(lambda)?.span();
        let mut captures: Vec<Capture> = Vec::new();
        let mut targets = Vec::new();
        // 嵌套 lambda 的区间：其中的赋值报告范围外（见下）。
        let mut nested = Vec::new();
        // 首次引用按源码区间取，与前端的捕获候选排序一致（只影响主区间）。
        let mut nodes: Vec<_> = self.src.ast.expressions().iter().collect();
        nodes.sort_by_key(|(_, node)| (node.span().start(), node.span().end()));
        for (id, node) in nodes {
            let inner = node.span();
            if inner.start() < span.start() || span.end() < inner.end() || id == lambda {
                continue;
            }
            match node.payload() {
                // 嵌套 lambda 的捕获已在上面一并收集，其体由外层体的投影再按 lambda 规则处理（SPEC-1010）。
                Expression::Lambda { .. } => nested.push((inner.start(), inner.end())),
                Expression::This => return Err("general: lambda captures this".into()),
                // 嵌套 lambda 内的赋值不属于外层 lambda 的直接赋值，交由嵌套 lambda 自身按捕获规则
                // 投影与判定（SPEC-1039）。
                Expression::Assignment { .. }
                    if nested
                        .iter()
                        .any(|&(start, end)| start <= inner.start() && inner.end() <= end) => {}
                Expression::Assignment { target, .. } => targets.push(*target),
                Expression::Name => {
                    let Some(value) = self.name(id)? else {
                        continue;
                    };
                    if matches!(value, Val::Other) {
                        continue;
                    }
                    let Some(symbol) = self.symbol_of(id)? else {
                        return Err("general: lambda captures an unresolved name".into());
                    };
                    if !captures.iter().any(|capture| capture.symbol == symbol) {
                        captures.push(Capture {
                            symbol,
                            value,
                            exclusive: false,
                        });
                    }
                }
                _ => {}
            }
        }
        for target in targets {
            let symbol = self.symbol_of(target)?;
            let Some(capture) = captures
                .iter_mut()
                .find(|capture| Some(capture.symbol) == symbol)
            else {
                // 体内自己的局部的赋值由体内检查处理。
                if matches!(self.src.expression(target)?.payload(), Expression::Name) {
                    continue;
                }
                // 以跟踪槽捕获为根的字段链（SPEC-1011）或直接下标（SPEC-1014）：捕获保持共享，体内按
                // 不可变的 Shared 根投影写入，由内核拒绝（前端 L0135 在赋值目标）。根在 lambda 内声明的
                // 目标同样由体内检查处理（SPEC-1016）。其余目标报告范围外。
                let root = self.written_root(target)?;
                if captures.iter().any(|capture| {
                    Some(capture.symbol) == root && matches!(capture.value, Val::Place(..))
                }) {
                    continue;
                }
                if let Some(root) = root
                    && self.declared_within(root, span)?
                {
                    continue;
                }
                return Err("general: lambda writes a captured place".into());
            };
            let Val::Place(local, _) = capture.value else {
                return Err("general: lambda writes a captured place".into());
            };
            let slot = &self.locals[local];
            if !matches!(
                self.types[slot.ty],
                TypeClass::Copyable | TypeClass::PureMoveOnly | TypeClass::LexicalResource
            ) {
                return Err("general: lambda writes a captured place".into());
            }
            // 可变的自有局部才能作 mutating 捕获（外层 lambda 的 mutating 捕获不能再被嵌套 lambda
            // 提升为独占捕获）；移动专属的捕获在体内是独占槽（SPEC-1020）。不可变局部、`inout` 形参、
            // 外层共享捕获与外层 mutating 捕获保持共享捕获，由体内投影报 LOAN_IMMUTABLE（SPEC-1041）。
            if slot.mutable && slot.root == Root::Owned && !self.mutating_captures.contains(&local)
            {
                capture.exclusive = true;
            }
        }
        Ok(captures)
    }

    /// 字段链（至少一级字段）的根名称所解析的符号；不是以名称为根的字段链时为 `None`。
    pub(super) fn field_chain_root(
        &self,
        target: ExpressionId,
    ) -> Result<Option<UnitSymbolId>, String> {
        match self.chain_root(target)? {
            Some(root) if root != self.ungroup(target)? => self.symbol_of(root),
            _ => Ok(None),
        }
    }

    /// 赋值目标所写的根：名称直接取下标的 `name[..]` 为该名称的符号（SPEC-1014），否则为字段链的根。
    pub(super) fn written_root(
        &self,
        target: ExpressionId,
    ) -> Result<Option<UnitSymbolId>, String> {
        if let Expression::Index { receiver, .. } =
            self.src.expression(self.ungroup(target)?)?.payload()
        {
            return self.symbol_of(self.ungroup(*receiver)?);
        }
        self.field_chain_root(target)
    }

    /// 体的输入看不到的写法报告范围外：Copyable 捕获作内建操作的 receiver——内建的 Inout receiver 不在
    /// `exclusive_places` 中，体的输入又不跟踪只读的 Copyable 捕获，只接受已证明的 Borrow receiver（前端
    /// 对捕获的独占使用报 L0135）。目前没有带 Inout receiver 内建操作的 Copyable 类型，实测不可达，作为
    /// 防线保留。move lambda 的捕获同理：前端接受 `var` 来源的 move 捕获作内建 Inout receiver（与 Guide 07
    /// “move 捕获是快照”待查），体内按不可变局部建槽会更严。体内的借用调用结果交由 `project_lambda_body`
    /// 按普通函数体规则逐项投影与校验（SPEC-1035）。
    fn check_lambda_body(
        &self,
        lambda: ExpressionId,
        captures: &[Capture],
        moved: bool,
    ) -> Result<(), String> {
        let span = self.src.expression(lambda)?.span();
        let borrowed = self.borrow_positions((span.start(), span.end()))?;
        for (id, node) in self.src.ast.expressions().iter() {
            let inner = node.span();
            if inner.start() < span.start()
                || span.end() < inner.end()
                || !matches!(node.payload(), Expression::Name)
            {
                continue;
            }
            let symbol = self.symbol_of(id)?;
            let Some(capture) = captures.iter().find(|c| Some(c.symbol) == symbol) else {
                continue;
            };
            let copyable = match capture.value {
                Val::Place(local, _) => self.types[self.locals[local].ty] == TypeClass::Copyable,
                _ => false,
            };
            if (copyable || moved) && self.method_receiver(id)? && !borrowed.contains(&id) {
                return Err("general: lambda uses a captured value outside a proven read".into());
            }
        }
        Ok(())
    }

    /// 名称是否为方法调用（callee 是以它为 receiver 的成员）的 receiver。
    fn method_receiver(&self, name: ExpressionId) -> Result<bool, String> {
        let nodes = self.src.ast.expressions();
        Ok(nodes.iter().any(|(id, node)| {
            matches!(node.payload(), Expression::Member { receiver, .. } if *receiver == name)
                && nodes.iter().any(|(_, call)| {
                    matches!(call.payload(), Expression::Call { callee, .. } if *callee == id)
                })
        }))
    }

    /// 区间内一般调用的 Borrow 实参（不带 `&`）与 Borrow receiver 表达式。
    fn borrow_positions(&self, range: (usize, usize)) -> Result<Vec<ExpressionId>, String> {
        self.argument_positions(range, ParameterMode::Borrow)
    }

    /// 区间内的逃逸位置（括号透明）：Value 实参（不含 receiver）与 `return` 的返回值。
    pub(super) fn escape_positions(
        &self,
        (start, end): (usize, usize),
    ) -> Result<Vec<ExpressionId>, String> {
        let mut found = Vec::new();
        for position in self.argument_positions((start, end), ParameterMode::Value)? {
            found.push(self.ungroup(position)?);
        }
        for (_, node) in self.src.ast.expressions().iter() {
            let inner = node.span();
            if start <= inner.start()
                && inner.end() <= end
                && let Expression::Return {
                    value: Some(value), ..
                } = node.payload()
            {
                found.push(self.ungroup(*value)?);
            }
        }
        Ok(found)
    }

    /// 区间内按 `mode` 交付的调用实参；Borrow 时含 Borrow receiver。
    fn argument_positions(
        &self,
        (start, end): (usize, usize),
        mode: ParameterMode,
    ) -> Result<Vec<ExpressionId>, String> {
        let mut found = Vec::new();
        for (id, node) in self.src.ast.expressions().iter() {
            let inner = node.span();
            if inner.start() < start || end < inner.end() {
                continue;
            }
            let Expression::Call { arguments, .. } = node.payload() else {
                continue;
            };
            let Some(call) = self.src.typed.call(self.src.id(id)) else {
                continue;
            };
            if let Some(receiver) = call.receiver()
                && mode == ParameterMode::Borrow
                && receiver.mode() == ParameterMode::Borrow
                && let UnitCallReceiverOrigin::Expression(expr) = receiver.origin()
            {
                found.push(expr.expression());
            }
            let mut bindings: Vec<_> = call.arguments().to_vec();
            bindings.sort_by_key(|binding| binding.argument_index());
            if bindings.len() != arguments.len() {
                continue;
            }
            for (syntax, binding) in arguments.iter().zip(&bindings) {
                if binding.mode() == mode && syntax.mode_marker.is_none() {
                    found.push(syntax.value);
                }
            }
        }
        Ok(found)
    }
}

/// 闭包捕获 L2：闭包局部。
impl Builder<'_> {
    /// 初值是有捕获的普通 lambda 时投影闭包局部并返回 true；其余返回 false，由普通声明处理。
    pub(super) fn declare_closure(
        &mut self,
        symbol: UnitSymbolId,
        mutable: bool,
        initializer: ExpressionId,
        span: Span,
    ) -> Result<bool, String> {
        let lambda = self.ungroup(initializer)?;
        let Expression::Lambda { move_span, .. } = self.src.expression(lambda)?.payload() else {
            return Ok(false);
        };
        if move_span.is_some() || !self.touches(lambda)? {
            return Ok(false);
        }
        if mutable {
            return Err("general: var closure local".into());
        }
        if self.within_loop() {
            return Err("general: closure local inside a loop".into());
        }
        let captures = self.captures(lambda)?;
        self.check_lambda_body(lambda, &captures, false)?;
        self.project_lambda_body(lambda, &bindings(&captures))?;
        let roots: Vec<UnitSymbolId> = captures.iter().map(|capture| capture.symbol).collect();
        let shared = captures.iter().any(|capture| !capture.exclusive);
        self.check_closure_uses(symbol, shared)?;
        // 逃逸位置由 `escape` 检查。
        self.borrowed_closures.push(symbol);
        let scope = self.scopes.len() - 1;
        for capture in captures {
            match capture.value {
                Val::Place(local, at) => {
                    let borrow = self.loans.len();
                    self.loans.push(Loan {
                        symbol: Some(symbol),
                        root: local,
                        parent: None,
                        scope,
                        open: true,
                        field: None,
                        // 捕获按整根持有，与前端相同。
                        deep: None,
                        closure: Some(ClosureHold {
                            lambda,
                            roots: roots.clone(),
                            declared: span.start,
                            exclusive: capture.exclusive,
                        }),
                        cursor: None,
                    });
                    let source = Argument {
                        local,
                        span: at,
                        field: None,
                        element: None,
                        receiver: false,
                        name: Some(at),
                    };
                    let kind = if capture.exclusive {
                        BorrowKind::Exclusive
                    } else {
                        BorrowKind::Shared
                    };
                    self.push(
                        Op::BorrowOpen {
                            borrow,
                            source,
                            tail: Box::default(),
                            kind,
                        },
                        span,
                    );
                }
                // `Val::Borrowed` 的捕获只来自 `for` 元素绑定，闭包局部在循环内已报告范围外。
                _ => return Err("general: lambda captures an unproven value".into()),
            }
        }
        Ok(true)
    }

    /// 闭包局部之后的每次出现都须是调用 `a()` 的 callee、一般调用的 Borrow 实参，或逃逸位置（Value
    /// 实参与返回值，由 `escape` 拒绝，L0137）；复制或移动闭包值（`val b = a`）与被另一闭包捕获
    /// 报告范围外。`shared` 时（有共享捕获）在循环内出现也报告范围外。
    fn check_closure_uses(&self, symbol: UnitSymbolId, shared: bool) -> Result<(), String> {
        let (start, end) = (self.span.start, self.span.end);
        let borrowed = self.borrow_positions((start, end))?;
        let escaping = self.escape_positions((start, end))?;
        let nodes = self.src.ast.expressions();
        for (id, node) in nodes.iter() {
            let inner = node.span();
            if !matches!(node.payload(), Expression::Name)
                || inner.start() < start
                || end < inner.end()
                || !self
                    .src
                    .names
                    .references_at(self.src.unit, inner)
                    .iter()
                    .any(|r| r.target() == &UnitReferenceTarget::Symbol(symbol))
            {
                continue;
            }
            let called = nodes.iter().any(|(_, call)| {
                matches!(call.payload(), Expression::Call { callee, .. } if *callee == id)
            });
            // 只有具名二选一的两次已解析引用获准移交。实际投影仍须证明每条消费路径。
            if self
                .selection
                .is_some_and(|choice| choice.leaves.contains(&id))
            {
                continue;
            }
            if !called && !borrowed.contains(&id) && !escaping.contains(&id) {
                return Err("general: closure local used outside a call".into());
            }
            if shared && self.inside_loop(inner)? {
                return Err("general: shared closure used in a loop".into());
            }
        }
        Ok(())
    }

    /// 表达式中是否提到仍持有的闭包局部。
    pub(super) fn mentions_closure_hold(&self, expr: ExpressionId) -> Result<bool, String> {
        let span = self.src.expression(expr)?.span();
        for (id, node) in self.src.ast.expressions().iter() {
            let inner = node.span();
            if span.start() <= inner.start()
                && inner.end() <= span.end()
                && matches!(node.payload(), Expression::Name)
                && let Some(symbol) = self.symbol_of(id)?
                && self
                    .loans
                    .iter()
                    .any(|loan| loan.open && loan.closure.is_some() && loan.symbol == Some(symbol))
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// 区间是否落在某个循环语句内。
    fn inside_loop(&self, inner: crate::source::Span) -> Result<bool, String> {
        Ok(self.src.ast.statements().iter().any(|(_, node)| {
            let span = node.span();
            matches!(
                node.payload(),
                Statement::While { .. } | Statement::For { .. } | Statement::Loop { .. }
            ) && span.start() <= inner.start()
                && inner.end() <= span.end()
        }))
    }

    /// 本层第 `index` 条语句之后，关闭后续语句不再提到的闭包持有（Guide 07 ASAP drop point）。不要求
    /// 块是直线块：最后一次提到它的语句（含分支与循环）结束后闭包值即不再 live。
    pub(super) fn end_closure_uses(
        &mut self,
        depth: usize,
        elements: &[StatementId],
        index: usize,
    ) -> Result<(), String> {
        for id in (0..self.loans.len()).rev() {
            let loan = &self.loans[id];
            if !loan.open || loan.scope != depth {
                continue;
            }
            let (Some(symbol), Some(hold)) = (loan.symbol, loan.closure.clone()) else {
                continue;
            };
            if !self.mentioned(symbol, &elements[index + 1..])? {
                self.check_closure_close(&hold, &elements[..=index])?;
                self.push(Op::BorrowClose(id), self.span);
                self.loans[id].open = false;
            }
        }
        Ok(())
    }

    /// 前端按路径、按表达式放置 ASAP 关闭点，宿主只在语句之后关闭；二者不同的写法报告范围外：
    /// - 最后一次提到 `a` 的语句也提到捕获的根（`val y = a() + gi(x)`、`if (c) { a() } else { pi(x) }`、
    ///   循环内 `a(); pi(x); break`）：同一语句中 `a` 之后的访问前端接受；
    /// - 声明之后、该语句之前的语句含提前退出且提到捕获的根（`if (c) { pi(x); return }; a()`）：
    ///   提前退出的路径上 `a` 已不 live。
    ///
    /// 其余对根的访问要么在关闭之后，要么在每条路径上都先于 `a` 的使用，冲突与前端相同。
    pub(super) fn check_closure_close(
        &self,
        hold: &ClosureHold,
        done: &[StatementId],
    ) -> Result<(), String> {
        let Some((&last, earlier)) = done.split_last() else {
            return Ok(());
        };
        let after = |id: StatementId| -> Result<bool, String> {
            Ok(hold.declared < self.src.statement(id)?.span().start())
        };
        let touches = |id: StatementId| -> Result<bool, String> {
            for &root in &hold.roots {
                if self.mentioned(root, &[id])? {
                    return Ok(true);
                }
            }
            Ok(false)
        };
        if after(last)? && touches(last)? {
            return Err("general: closure's last use shares a statement with its captures".into());
        }
        for &id in earlier {
            if after(id)? && touches(id)? && self.exits_within(id)? {
                return Err("general: early exit touches a closure's captures".into());
            }
        }
        Ok(())
    }

    /// 无正常出口的循环也会绕过最后使用点，但它的语句类型仍是 Unit。
    pub(super) fn has_nonreturning_loop(&self, span: crate::source::Span) -> bool {
        self.src.ast.statements().iter().any(|(id, node)| {
            span.start() <= node.span().start()
                && node.span().end() <= span.end()
                && self
                    .src
                    .typed
                    .loop_falls_through(UnitStatementId::new(self.src.unit, id))
                    == Some(false)
        })
    }

    /// 返回、传播和不返回的调用都可能绕过闭包的最后使用点。
    fn exits_within(&self, id: StatementId) -> Result<bool, String> {
        let span = self.src.statement(id)?.span();
        for (expr, node) in self.src.ast.expressions().iter() {
            let inner = node.span();
            if span.start() <= inner.start()
                && inner.end() <= span.end()
                && (matches!(
                    node.payload(),
                    Expression::Return { .. } | Expression::Propagate { .. }
                ) || self.diverges(expr)?)
            {
                return Ok(true);
            }
        }
        Ok(self.has_nonreturning_loop(span))
    }
}

/// 普通闭包的捕获在体内的绑定：mutating 捕获可写，其余共享。
fn bindings(captures: &[Capture]) -> Vec<(UnitSymbolId, Binding)> {
    captures
        .iter()
        .map(|capture| {
            let binding = if capture.exclusive {
                Binding::Mutating
            } else {
                Binding::Shared
            };
            (capture.symbol, binding)
        })
        .collect()
}
