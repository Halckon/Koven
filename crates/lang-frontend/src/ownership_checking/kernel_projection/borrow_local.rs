//! 借用局部（跨语句借用 P2）：`borrow val x = 初值` 投影成内核的 BorrowOpen/BorrowUse/BorrowClose。
//!
//! 终止点按前端 `StraightLineBorrowUses` 放置：本块每条语句都在直线白名单内时，在最后一次提到
//! 借用局部（或其仍被提到的派生借用）的语句之后关闭；否则在作用域的每个出口关闭，`return`
//! 在返回值交付之后关闭。白名单是前端直线清单的真子集，判定过窄只会推迟关闭，使内核更严。
//! 初值只承认字段链与满足来源条件的借用调用；循环体内的声明、类型转换与其余初值报告范围外。
use super::source::bytes;
use super::{Builder, Val};
use crate::{
    ast::{ExpressionId, StatementId},
    name_resolution::{UnitReferenceTarget, UnitSymbolId},
    parser::{
        BinaryOperator, Expression, Item, Statement, StringPart, VariableKind, WhenCondition,
    },
    type_checking::UnitCallTarget,
};
use lang_frontend_kernel::input::{
    Argument, BorrowId, BorrowKind, FieldPlace, Local, LocalId, Op, Root, Span, Statement as Step,
    TypeClass,
};

/// 一个以跟踪槽为根的借用局部。
pub(super) struct Loan {
    /// 借用局部的符号；`for` 的隐藏 source 借用没有符号。
    pub(super) symbol: Option<UnitSymbolId>,
    pub(super) root: LocalId,
    pub(super) parent: Option<BorrowId>,
    /// 声明所在的作用域深度。
    pub(super) scope: usize,
    /// 在当前投影位置是否仍持有（直线关闭或正常离开作用域后为 false）。
    pub(super) open: bool,
    /// 所借的根的一级字段（字段链取第一级，借用调用取来源实参的链，派生借用沿用父借用）；`None`
    /// 为整根，无法按字段投影的链也按整根。内核按字段判定与其他字段访问的重叠。
    pub(super) field: Option<FieldPlace>,
    /// 来源比一级字段更深时保留原始表达式，派生借用继承，避免丢失后续字段。
    pub(super) deep: Option<ExpressionId>,
    /// 闭包局部的持有（闭包捕获 L2）：按 ASAP 在最后一次提到它的语句之后关闭，不要求直线块。
    pub(super) closure: Option<ClosureHold>,
    /// `borrow var` 游标：按整根持有，可换绑。
    pub(super) cursor: Option<super::borrow_cursor::CursorLoan>,
}

/// 闭包局部的持有所需的事实：闭包全部捕获的符号与声明语句的起点。
#[derive(Clone)]
pub(super) struct ClosureHold {
    pub(super) lambda: ExpressionId,
    pub(super) roots: Vec<UnitSymbolId>,
    pub(super) declared: usize,
    /// 当前根的持有方式。一个闭包可以同时持有共享和独占捕获。
    pub(super) exclusive: bool,
}

impl Builder<'_> {
    /// 名称解析到的借用局部。
    pub(super) fn loan_of(&self, symbol: &UnitSymbolId) -> Option<BorrowId> {
        self.loans
            .iter()
            .position(|loan| loan.symbol == Some(*symbol))
    }

    /// `borrow val` 的初值是否为移动专属元素的下标：前端不建借用局部，而按普通 `val` 尝试移出元素
    /// （根不可用 L0131、否则 L0136）（SPEC-1008；Guide v0.94 R-loop 起循环体内亦同，SPEC-1036）。
    /// Copyable 元素与元素的字段链前端报 L0162，不在此列。
    pub(super) fn borrows_a_move_only_element(
        &self,
        symbol: UnitSymbolId,
        initializer: ExpressionId,
    ) -> Result<bool, String> {
        let inner = self.ungroup(initializer)?;
        Ok(matches!(
            self.src.expression(inner)?.payload(),
            Expression::Index { .. }
        ) && self.move_only(symbol)?.is_some())
    }

    /// 投影 `borrow val` 声明。
    pub(super) fn declare_borrow(
        &mut self,
        symbol: UnitSymbolId,
        initializer: ExpressionId,
        kind: VariableKind,
        borrow_span: Span,
        span: Span,
    ) -> Result<(), String> {
        if matches!(kind, VariableKind::BorrowVar(_)) {
            return self.declare_cursor(symbol, initializer, borrow_span, span);
        }
        // 循环体内的借用局部（Guide v0.94 R-loop，SPEC-1021）同样投影：作用域出口逐轮关闭，内核在
        // 回边上检查本轮新建的借用不跨下一轮入口。
        let typed = self.src.typed;
        if typed.expression_type(self.src.id(initializer)) != typed.symbol_type(symbol) {
            return Err("general: borrow local needs a conversion".into());
        }
        let inner = self.ungroup(initializer)?;
        let is_call = matches!(
            self.src.expression(inner)?.payload(),
            Expression::Call { .. }
        );
        let chain = if is_call {
            let source = self.borrow_local_call(inner)?;
            self.allowed_borrow_call = Some(inner);
            let read = self.read_expr(initializer);
            self.allowed_borrow_call = None;
            read?;
            if let Some(calls) = &mut self.bound_borrow_calls {
                calls.push(inner);
            }
            source
        } else {
            initializer
        };
        let Some(root) = self.chain_root(chain)? else {
            return Err("general: borrow local initializer".into());
        };
        // 借用调用在全部实参之后才交出结果：来源区间取调用末尾，使同一调用内的冲突
        // （前端只报告它）先于派生的“来源不可用”。调用前已不可用时，调用内的读取先报告。
        let at = if is_call {
            let end = bytes(self.src.expression(inner)?.span()).end;
            Span {
                start: end - 1,
                end,
            }
        } else {
            self.return_read_span(chain)?
        };
        let (local, parent) = match self.name(root)? {
            Some(Val::Place(local, _)) => (local, None),
            Some(Val::Loan(parent, use_at)) => {
                self.push(Op::BorrowUse(parent), use_at);
                (self.loans[parent].root, Some(parent))
            }
            Some(Val::Borrowed) => {
                // 以 Borrow 形参为根：根不可移动，借用局部与形参同样处理。
                self.borrowed.push(symbol);
                return Ok(());
            }
            // 未跟踪的 Copyable 根：任何写入或独占借用都会让它建跟踪槽（见 `copyable`），所以借用
            // 存续期间没有可冲突的访问。借用局部同样是未跟踪的 Copyable 值，读取与按值传递都是复制。
            // 只接受本函数的局部与形参（常量不是可借用的 place，前端 L0162）；登记符号，使 lambda
            // 捕获它时报告范围外（前端 L0164）。
            Some(Val::Other) if self.copyable_expr(root)? && self.local_name(root)? => {
                self.copyable_borrows.push(symbol);
                return Ok(());
            }
            _ => return Err("general: borrow local of an untracked value".into()),
        };
        // 借用调用的结果按来源实参的 place 持有（`pickr(h.left)` 之后 `&h.right` 前端接受）。
        let (field, deep) = match parent {
            Some(parent) => (self.loans[parent].field, self.loans[parent].deep),
            None => {
                let field = self.first_field(chain)?;
                (field, self.folds_deeper(chain, field)?.then_some(chain))
            }
        };
        let borrow = self.loans.len();
        self.loans.push(Loan {
            symbol: Some(symbol),
            root: local,
            parent,
            scope: self.scopes.len() - 1,
            open: true,
            field,
            deep,
            closure: None,
            cursor: None,
        });
        let origin = if is_call {
            bytes(self.src.expression(chain)?.span())
        } else {
            borrow_span
        };
        let source = Argument {
            local,
            span: at,
            field,
            element: None,
            receiver: false,
            name: Some(origin),
        };
        let tail = self.field_tail(deep, field)?;
        self.push(
            Op::BorrowOpen {
                borrow,
                source,
                tail,
                kind: BorrowKind::Shared,
            },
            span,
        );
        Ok(())
    }

    /// 来源链是否比所记粒度更深（SPEC-1015）：链不是根名称本身，也不是按字段记录的一级字段 `r.f`。
    pub(super) fn folds_deeper(
        &self,
        chain: ExpressionId,
        field: Option<FieldPlace>,
    ) -> Result<bool, String> {
        Ok(match self.src.expression(self.ungroup(chain)?)?.payload() {
            Expression::Name => false,
            Expression::Member { receiver, .. } => {
                field.is_none()
                    || !matches!(
                        self.src.expression(self.ungroup(*receiver)?)?.payload(),
                        Expression::Name
                    )
            }
            _ => true,
        })
    }

    /// 字段链的第一级。持有与分量移出用 field_tail 补齐其余声明；整根或无法投影的字段返回 None。
    pub(super) fn first_field(
        &mut self,
        chain: ExpressionId,
    ) -> Result<Option<FieldPlace>, String> {
        let mut expr = self.ungroup(chain)?;
        while let Expression::Member { receiver, .. } = self.src.expression(expr)?.payload() {
            let receiver = self.ungroup(*receiver)?;
            if matches!(self.src.expression(receiver)?.payload(), Expression::Name) {
                return Ok(self.field_place(expr, true)?.map(|(_, place, _)| place));
            }
            expr = receiver;
        }
        Ok(None)
    }

    /// 借用调用初值 `from` 位置的实参。carrier 调用（Guide 12 N1a）取合同的唯一来源，含标准库被调方
    /// 与 receiver 来源（来源事实由前端给出）；Map `requireValue` 取 receiver。其余借用调用取前端借用调用来源的保守子集：被调方是
    /// 源码声明，无 receiver，无 Inout 实参。
    pub(super) fn borrow_local_call(&self, call: ExpressionId) -> Result<ExpressionId, String> {
        if let Some(source) = self.carrier_source(call)? {
            return Ok(source);
        }
        // Map `requireValue`（Guide 12）：来源是 receiver。
        if let Some(found) = self.src.typed.map_require_value(self.src.id(call)) {
            return Ok(found.receiver().expression());
        }
        let facts = self
            .src
            .typed
            .call(self.src.id(call))
            .ok_or("general: borrow local initializer")?;
        let receiver_borrow = facts.receiver().is_some_and(|receiver| {
            receiver.mode() == crate::type_checking::ParameterMode::Borrow
                && facts.borrow_return().is_some_and(|contract| {
                    contract.origin() == crate::type_checking::BorrowReturnOrigin::Receiver
                })
        });
        if (facts.receiver().is_some() && !receiver_borrow)
            || !matches!(
                facts.target(),
                UnitCallTarget::Declaration(_) | UnitCallTarget::Symbol(_)
            )
        {
            return Err("general: borrow local initializer".into());
        }
        self.borrow_call_source(call)?
            .ok_or_else(|| "general: borrow local initializer".into())
    }

    /// 关闭深度不小于 `depth` 的作用域中仍持有的借用局部，按创建逆序（子先于父）。
    /// 只发出关闭，不改变持有标记：跳转只结束当前路径。
    pub(super) fn close_loans(&mut self, depth: usize) {
        let closing: Vec<BorrowId> = (0..self.loans.len())
            .rev()
            .filter(|&id| self.loans[id].open && self.loans[id].scope >= depth)
            .collect();
        for id in closing {
            self.push(Op::BorrowClose(id), self.span);
        }
    }

    /// 正常离开深度为 `depth` 的作用域后，其借用局部不再持有。
    pub(super) fn forget_loans(&mut self, depth: usize) {
        for loan in &mut self.loans {
            if loan.scope >= depth {
                loan.open = false;
            }
        }
    }

    /// 投影一组语句；本块声明借用局部且全部语句为直线时，在最后使用之后关闭。`result` 时末尾的
    /// 表达式语句是 `if`/`when` 臂交出的移动专属值，按移出投影。
    pub(super) fn statements(
        &mut self,
        elements: &[StatementId],
        result: bool,
    ) -> Result<(), String> {
        let straight = match self.cursor_block(elements)? {
            Some(straight) => straight,
            None => self.declares_loan(elements)? && self.straight_block(elements)?,
        };
        let depth = self.scopes.len() - 1;
        let mut index = 0;
        while let Some(&id) = elements.get(index) {
            match self.src.statement(id)?.payload() {
                _ if let Some(choice) = self.active_selection(id) => {
                    // 两条路径分别经过选择及消费，之后继续普通的最后使用判断。
                    index += self.project_selection(choice, elements, index)?;
                }
                Statement::Expression { expression } if result && index + 1 == elements.len() => {
                    self.result_value(*expression)?
                }
                _ => self.statement(id)?,
            }
            if straight {
                self.end_last_uses(depth, &elements[index + 1..])?;
            }
            self.end_closure_uses(depth, elements, index)?;
            index += 1;
        }
        Ok(())
    }

    /// 关闭本层中后续语句不再提到、且没有仍被提到的派生借用的借用局部。
    fn end_last_uses(&mut self, depth: usize, rest: &[StatementId]) -> Result<(), String> {
        let mut live = vec![false; self.loans.len()];
        // 子借用晚于父借用创建；逆序遍历时子的结论先于父得出。
        for id in (0..self.loans.len()).rev() {
            let loan = &self.loans[id];
            if !loan.open || loan.scope != depth {
                continue;
            }
            // 隐藏 source 借用只出现在含 `for` 的块中，该块不是直线块。
            let Some(symbol) = loan.symbol else {
                continue;
            };
            live[id] = live[id] || self.mentioned(symbol, rest)?;
            if live[id]
                && let Some(parent) = loan.parent
            {
                live[parent] = true;
            }
        }
        for id in (0..self.loans.len()).rev() {
            let loan = &self.loans[id];
            if loan.open && loan.scope == depth && !live[id] {
                self.push(Op::BorrowClose(id), self.span);
                self.loans[id].open = false;
            }
        }
        Ok(())
    }

    /// 语句中是否有名称引用 `symbol`。
    pub(super) fn mentioned(
        &self,
        symbol: UnitSymbolId,
        rest: &[StatementId],
    ) -> Result<bool, String> {
        let closure = self
            .loan_of(&symbol)
            .is_some_and(|id| self.loans[id].closure.is_some());
        for &statement in rest {
            let span = self.src.statement(statement)?.span();
            for (_, node) in self.src.ast.expressions().iter() {
                let inner = node.span();
                if span.start() <= inner.start()
                    && inner.end() <= span.end()
                    && matches!(node.payload(), Expression::Name)
                    && self
                        .src
                        .names
                        .references_at(self.src.unit, inner)
                        .iter()
                        .any(|r| r.target() == &UnitReferenceTarget::Symbol(symbol))
                    && !(closure && self.skipped_closure_use(inner)?)
                {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    /// 定型阶段已排除的嵌套条件可能仍留有普通控制流边。该边若能到达使用点，
    /// 不能把已关闭的闭包持有交给内核。尚未接入的死块没有此限制。
    pub(super) fn uses_closed_capture(&self, op: &Op) -> bool {
        matches!(op, Op::BorrowUse(id) if !self.loans[*id].open
            && self.loans[*id].closure.is_some()
            && super::reachable_blocks(&self.blocks)[self.current])
    }

    /// 闭包只持有到最后一次可能的使用。名称落在不可达的分支或选择器内时，
    /// 不延长持有；普通借用局部仍按本块的直线资格处理。
    fn skipped_closure_use(&self, reference: crate::source::Span) -> Result<bool, String> {
        let contains = |span: crate::source::Span| {
            span.start() <= reference.start() && reference.end() <= span.end()
        };
        let diverges =
            |expr| self.src.typed.expression_falls_through(self.src.id(expr)) == Some(false);
        for (_, node) in self.src.ast.statements().iter() {
            if let Statement::While {
                condition, body, ..
            } = node.payload()
                && contains(self.src.statement(*body)?.span())
                && !self.condition_outcomes(Some(*condition)).0
            {
                return Ok(true);
            }
        }
        for (id, node) in self.src.ast.expressions().iter() {
            if !contains(node.span()) {
                continue;
            }
            match node.payload() {
                Expression::If {
                    condition,
                    then_branch,
                    else_branch,
                    ..
                } => {
                    let (yes, no) = self.condition_outcomes(Some(*condition));
                    if !yes && contains(self.src.statement(*then_branch)?.span()) {
                        return Ok(true);
                    }
                    if !no
                        && let Some(other) = else_branch
                        && contains(self.src.statement(*other)?.span())
                    {
                        return Ok(true);
                    }
                }
                Expression::When {
                    subject, entries, ..
                } => {
                    let mut next = !subject.is_some_and(diverges);
                    for (index, entry) in entries.iter().enumerate() {
                        let limit = self
                            .src
                            .typed
                            .when_final_selector_count(self.src.id(id), index);
                        let mut matched = next && entry.else_span.is_some();
                        for (i, selector) in entry.conditions.iter().enumerate() {
                            next &= limit != Some(i);
                            let (WhenCondition::Expression(expr)
                            | WhenCondition::Contains {
                                expression: expr, ..
                            }) = selector
                            else {
                                matched |= next;
                                continue;
                            };
                            if !next {
                                if contains(self.src.expression(*expr)?.span()) {
                                    return Ok(true);
                                }
                                continue;
                            }
                            // 先前选择器已经命中时，后续选择器退出也不会消掉到臂体的路径。
                            let (hit, miss) = if diverges(*expr) {
                                (false, false)
                            } else {
                                self.condition_outcomes(subject.is_none().then_some(*expr))
                            };
                            matched |= hit;
                            next = miss;
                        }
                        if !matched && contains(self.src.statement(entry.body)?.span()) {
                            return Ok(true);
                        }
                        next &= limit.is_none();
                    }
                }
                _ => {}
            }
        }
        Ok(false)
    }

    fn declares_loan(&self, elements: &[StatementId]) -> Result<bool, String> {
        for &id in elements {
            if let Statement::LocalVariable { declaration } = self.src.statement(id)?.payload()
                && matches!(
                    self.src.item(*declaration)?,
                    Item::Variable {
                        kind: VariableKind::BorrowVal(_),
                        ..
                    }
                )
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// 前端直线清单的真子集：语句只有表达式语句与局部声明；表达式只有名称、字面量、`this`、
    /// 括号、类型测试、前缀运算、`!!`、字符串插值、非短路二元运算、赋值、非 `?.` 成员、调用与下标。
    fn straight_block(&self, elements: &[StatementId]) -> Result<bool, String> {
        for &id in elements {
            let expression = match self.src.statement(id)?.payload() {
                Statement::Expression { expression } => *expression,
                Statement::LocalVariable { declaration } => {
                    let Item::Variable { initializer, .. } = self.src.item(*declaration)? else {
                        return Ok(false);
                    };
                    *initializer
                }
                _ => return Ok(false),
            };
            if !self.straight_expression(expression)? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn straight_expression(&self, expression: ExpressionId) -> Result<bool, String> {
        let mut pending = vec![expression];
        while let Some(expression) = pending.pop() {
            match self.src.expression(expression)?.payload() {
                Expression::Name | Expression::Literal(_) | Expression::This => {}
                Expression::Group { expression } | Expression::TypeTest { expression, .. } => {
                    pending.push(*expression)
                }
                Expression::Prefix { operand, .. } | Expression::NonNullAssert { operand, .. } => {
                    pending.push(*operand)
                }
                Expression::String { parts } => {
                    for part in parts {
                        match part {
                            StringPart::Interpolation { expression, .. } => {
                                pending.push(*expression)
                            }
                            StringPart::Text(_) => {}
                            StringPart::Error(_) => return Ok(false),
                        }
                    }
                }
                Expression::Binary {
                    left,
                    operator,
                    right,
                    ..
                } if !matches!(
                    operator,
                    BinaryOperator::LogicalAnd | BinaryOperator::LogicalOr | BinaryOperator::Elvis
                ) =>
                {
                    pending.extend([*left, *right])
                }
                Expression::Assignment { target, value, .. } => pending.extend([*target, *value]),
                Expression::Member {
                    receiver,
                    safe: false,
                    ..
                } => pending.push(*receiver),
                Expression::Call {
                    callee, arguments, ..
                } => {
                    pending.push(*callee);
                    pending.extend(arguments.iter().map(|argument| argument.value));
                }
                Expression::Index { receiver, index } => pending.extend([*receiver, *index]),
                _ => return Ok(false),
            }
        }
        Ok(true)
    }

    /// 表达式的类型是否满足 Copyable。
    pub(super) fn copyable_expr(&self, expr: ExpressionId) -> Result<bool, String> {
        let ty = self
            .src
            .typed
            .expression_type(self.src.id(expr))
            .ok_or("general: unresolved borrow root type")?;
        Ok(self.class_of(ty)? == TypeClass::Copyable)
    }

    /// 为借用局部或未跟踪借用绑定建一个不可变的 `Root::Shared` 代理槽并在入口块初始化（SPEC-1037）：
    /// 消费它（`Op::Move` / `Mode::Own`）由内核报 `MOVE_BORROWED`（L0133），独占借用它（`Mode::Inout`）
    /// 由内核报 `LOAN_IMMUTABLE`（L0134）。
    pub(super) fn shared_proxy(&mut self, expr: ExpressionId) -> Result<LocalId, String> {
        self.immutable_proxy(expr, Root::Shared)
    }

    /// 为闭包体内的捕获限制（mutating 捕获的字段/元素独占借用）建一个 `Root::Captured` 代理槽，
    /// 由内核报 `IMMUTABLE_CAPTURE`（前端 L0135）。
    pub(super) fn capture_proxy(&mut self, expr: ExpressionId) -> Result<LocalId, String> {
        self.immutable_proxy(expr, Root::Captured)
    }

    fn immutable_proxy(&mut self, expr: ExpressionId, root: Root) -> Result<LocalId, String> {
        let ty = self
            .src
            .typed
            .expression_type(self.src.id(expr))
            .ok_or("general: unresolved borrow local type")?;
        let class = self.class_of(ty)?;
        let ty = self.type_index(ty, class);
        self.locals.push(Local {
            ty,
            mutable: root == Root::Captured,
            scoped: false,
            root,
        });
        let local = self.locals.len() - 1;
        // 在入口块首部初始化，保证所有可达路径均已初始化且不在循环中重复初始化。
        self.blocks[0].statements.insert(
            0,
            Step {
                op: Op::Init(local),
                span: self.span,
            },
        );
        Ok(local)
    }

    /// 为不可变写入（`Op::Write`）建一个 `Copyable` 的 `Root::Shared` 代理槽并在入口块初始化
    /// （SPEC-1041）：内核对 `Op::Write` 自动遵守“同块右值已拒绝时跳过目标检查”规则，
    /// 否则在目标区间报 `LOAN_IMMUTABLE`（前端 L0134）。
    pub(super) fn copyable_shared_proxy(&mut self) -> LocalId {
        self.copyable_immutable_proxy(Root::Shared)
    }

    /// 为闭包捕获不可变写入建一个 `Copyable` 的 `Root::Captured` 代理槽并在入口块初始化
    /// （SPEC-1040、SPEC-1041）：在目标区间报 `IMMUTABLE_CAPTURE`（前端 L0135）。
    pub(super) fn copyable_capture_proxy(&mut self) -> LocalId {
        self.copyable_immutable_proxy(Root::Captured)
    }

    fn copyable_immutable_proxy(&mut self, root: Root) -> LocalId {
        let ty = self
            .types
            .iter()
            .position(|&class| class == TypeClass::Copyable)
            .unwrap_or_else(|| {
                self.type_ids.push(None);
                self.types.push(TypeClass::Copyable);
                debug_assert_eq!(self.type_ids.len(), self.types.len());
                self.types.len() - 1
            });
        self.locals.push(Local {
            ty,
            mutable: root == Root::Captured,
            scoped: false,
            root,
        });
        let local = self.locals.len() - 1;
        self.blocks[0].statements.insert(
            0,
            Step {
                op: Op::Init(local),
                span: self.span,
            },
        );
        local
    }

    /// 消费借用局部：先发出 `BorrowUse` 维持底层 loan 活跃（使早先的来源冲突仍先报告），移动专属时
    /// 再经 `Root::Shared` 代理槽发出 `Op::Move` 由内核报 `MOVE_BORROWED`（L0133）（SPEC-1037）。
    pub(super) fn consume_loan(
        &mut self,
        loan: BorrowId,
        expr: ExpressionId,
        at: Span,
    ) -> Result<(), String> {
        self.push(Op::BorrowUse(loan), at);
        if !self.copyable_expr(expr)? {
            let proxy = self.shared_proxy(expr)?;
            self.push(Op::Move(proxy), at);
        }
        Ok(())
    }

    /// 带显式 `&` 的借用局部或未跟踪借用绑定（`&l0`、`for` 元素 `&r`、Copyable 借用局部 `&l0`）：
    /// 投影为不可变 `Root::Shared` 代理槽的 Inout 实参，由内核在 `&` 处报 `LOAN_IMMUTABLE`（L0134）
    /// （SPEC-1037）。
    pub(super) fn inout_borrowed_place(
        &mut self,
        expr: ExpressionId,
        marker: Option<Span>,
    ) -> Result<Option<(LocalId, Span, Option<Span>)>, String> {
        let Some(marker) = marker else {
            return Ok(None);
        };
        let at = match self.name(expr)? {
            Some(Val::Loan(loan, at)) => {
                self.push(Op::BorrowUse(loan), at);
                at
            }
            Some(Val::Borrowed) => bytes(self.src.expression(expr)?.span()),
            Some(Val::Other)
                if self
                    .symbol_of(expr)?
                    .is_some_and(|symbol| self.copyable_borrows.contains(&symbol)) =>
            {
                bytes(self.src.expression(expr)?.span())
            }
            _ => return Ok(None),
        };
        let proxy = self.shared_proxy(expr)?;
        Ok(Some((proxy, marker, Some(at))))
    }
}
