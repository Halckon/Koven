//! 顺序容器元素及其字段的读取、借用与替换（SPEC-1054、SPEC-1380、SPEC-1574）。只有同源定型的直接名称根能携带逻辑下标。
//! 元素权限来自容器种类，写入不改变根绑定自身的可写性、可用性或借用寿命。
use super::expr::Operand;
use super::source::{bytes, message};
use super::{Builder, Val};
use crate::{
    ast::ExpressionId,
    ownership_checking::{ElementIndexIdentity, element_index::syntax_index},
    parser::Expression,
    source::SourceError,
    type_checking::{
        Copyability, UnitAggregateProjectionKind, UnitAggregateProjectionReceiver,
        UnitElementPlaceDescriptor, UnitExpressionId,
    },
};
use lang_frontend_kernel::input::{
    Argument, BorrowId, BorrowKind, ElementIndex, FieldAccess, LocalId, Mode, Op, Root, Span,
    TypeClass,
};

pub(super) enum ElementOperand {
    Access(Argument),
    IndexReadOnly,
}

impl Builder<'_> {
    /// 替换先求下标，再消费右值，最后才检查写入。Op::Write 对同块右值拒绝跳过
    /// 目标权限检查。下标或右值触及目标根时，先在根名核对前置可用性，再在写入点以目标区间复核。
    pub(super) fn element_assign(
        &mut self,
        target: ExpressionId,
        place: UnitElementPlaceDescriptor,
        value: ExpressionId,
        span: Span,
    ) -> Result<(), String> {
        let index = place.index().expression();
        if self.has_nothing(value)? || self.has_jump(value)? {
            return Err("general: element assignment of a diverging value".into());
        }
        if self.has_nothing(index)? || self.has_jump(index)? {
            return Err("general: element assignment with a diverging index".into());
        }
        let at = bytes(self.src.expression(target)?.span());
        let (write, inner_indices) =
            if let Some(write) = self.direct_element(target, place, Mode::Inout, at)? {
                (write, Vec::new())
            } else if let Some(found) = self.field_element_write(target, place, at)? {
                found
            } else {
                return Err("general: element assignment without a tracked root name".into());
            };
        let mut revisits =
            self.mentions(index, &[write.local])? || self.mentions(value, &[write.local])?;
        for &inner_index in &inner_indices {
            revisits = revisits || self.mentions(inner_index, &[write.local])?;
        }
        let before = (self.current, self.lambdas.len());
        if revisits
            && !self.loans.iter().any(|loan| {
                loan.open
                    && loan.root == write.local
                    && loan.closure.as_ref().is_some_and(|hold| hold.exclusive)
            })
            && let Some(name) = write.name
        {
            self.read(write.local, name);
        }
        for inner_index in inner_indices.into_iter().rev() {
            self.read_projected_index(inner_index, write.local)?;
        }
        self.read_expr(index)?;
        if !self.escape(value, true)? {
            self.consume(value)?;
        }
        // 跨块右值的错误无法在写入块回溯。目标本身也可能拒绝时不能保证首错区间。
        if before != (self.current, self.lambdas.len())
            && (matches!(self.locals[write.local].root, Root::Shared | Root::Captured)
                || self
                    .loans
                    .iter()
                    .any(|loan| loan.open && loan.root == write.local)
                || revisits)
        {
            return Err("general: guarded element assignment with a branching value".into());
        }
        let write = if revisits {
            Argument {
                name: None,
                ..write
            }
        } else {
            write
        };
        self.push(Op::Write(write), span);
        Ok(())
    }

    /// 二元运算左侧或插值片段就地借用 MoveOnly 元素字段（SPEC-1380）时，后续操作数求值期间
    /// 保留其容器。其他操作数，以及后续操作数不触及该容器时返回空。
    pub(super) fn hold_element_field_operand(
        &mut self,
        left: ExpressionId,
        right: ExpressionId,
    ) -> Result<Vec<BorrowId>, String> {
        let Some(mut base) = self.element_field_base(left)? else {
            return Ok(Vec::new());
        };
        if self.copyable_expr(left)? {
            return Ok(Vec::new());
        }
        while let Some(place) = self.src.typed.element_place(self.src.id(base)) {
            base = self.ungroup(place.receiver().expression())?;
        }
        let local = match self.chain_root(base)?.map(|root| self.name(root)) {
            Some(Ok(Some(Val::Place(local, _)))) => local,
            // 未跟踪的借用绑定不会被右侧移走。
            Some(Ok(Some(Val::Borrowed | Val::Other))) => return Ok(Vec::new()),
            _ if self.touches(right)? => {
                return Err("general: element field operand without a tracked root".into());
            }
            _ => return Ok(Vec::new()),
        };
        if !self.mentions(right, &[local])? {
            return Ok(Vec::new());
        }
        let field = self.first_field(base)?;
        let deep = self.folds_deeper(base, field)?;
        if deep && field.is_none() {
            return Err("general: element field operand behind an unproven field".into());
        }
        let argument = Argument {
            local,
            span: bytes(self.src.expression(left)?.span()),
            field,
            element: None,
            receiver: false,
            name: None,
        };
        Ok(vec![self.hold_element(argument, deep.then_some(base))?])
    }

    /// 元素字段的隐藏共享借用以整个容器登记；期间对可分离元素的独占访问由 `direct_element` 排除。
    fn hold_element(
        &mut self,
        argument: Argument,
        deep: Option<ExpressionId>,
    ) -> Result<BorrowId, String> {
        let held = self.open_reserved(argument, BorrowKind::Shared, deep)?;
        self.element_holds.push(held);
        Ok(held)
    }

    /// `xs[i].f = v` 与 `xs[i].f op= v`（SPEC-1380）：先求元素地址，右值求值期间以隐藏共享借用
    /// 保留容器，再按整个元素写入。右值改动或移走同一容器由内核在右值处拒绝（L0135）。
    /// 目标不是元素字段时返回 false。
    pub(super) fn element_field_assign(
        &mut self,
        target: ExpressionId,
        value: ExpressionId,
        span: Span,
    ) -> Result<bool, String> {
        let Some(element) = self.element_field_base(target)? else {
            return Ok(false);
        };
        let place = self
            .src
            .typed
            .element_place(self.src.id(element))
            .ok_or("general: element field without an element fact")?;
        if !place.is_mutable() {
            return Err("general: field write into a read-only container".into());
        }
        if !self.element_field_writable(target)? {
            return Err("general: field write through a read-only element field".into());
        }
        let index = place.index().expression();
        for operand in [index, value] {
            if self.has_nothing(operand)? || self.has_jump(operand)? {
                return Err("general: element field write with a diverging operand".into());
            }
        }
        if !self.pending.is_empty() {
            return Err("general: writes inside a call argument".into());
        }
        let at = bytes(self.src.expression(target)?.span());
        let Some(write) = self.direct_element(element, place, Mode::Inout, at)? else {
            return Err("general: element field write without a direct container name".into());
        };
        if self.mutating_captures.contains(&write.local)
            || self.loans.iter().any(|loan| {
                loan.open
                    && loan.root == write.local
                    && loan.closure.as_ref().is_some_and(|hold| hold.exclusive)
            })
        {
            return Err("general: element field write under a closure capture".into());
        }
        let name = write
            .name
            .ok_or("general: element field write without a name")?;
        self.read(write.local, name);
        self.read_expr(index)?;
        let before = (self.current, self.lambdas.len());
        let held = self.hold_element(
            Argument {
                name: None,
                ..write
            },
            None,
        )?;
        if !self.escape(value, true)? {
            self.consume(value)?;
        }
        self.release_reserved(vec![held]);
        // 跨块右值的错误无法在写入块回溯。目标也可能拒绝时不能保证首错区间。
        if before != (self.current, self.lambdas.len())
            && (matches!(self.locals[write.local].root, Root::Shared | Root::Captured)
                || self
                    .loans
                    .iter()
                    .any(|loan| loan.open && loan.root == write.local))
        {
            return Err("general: guarded element field write with a branching value".into());
        }
        // 根的可用性已由隐藏借用在完整目标区间核对。
        self.push(
            Op::Write(Argument {
                name: None,
                ..write
            }),
            span,
        );
        Ok(true)
    }

    /// 自末级字段向上，直到普通 class 或元素本身：每一级都须为 `var`（前端 `is_mutable_place`）。
    fn element_field_writable(&self, target: ExpressionId) -> Result<bool, String> {
        let mut member = self.ungroup(target)?;
        while let Expression::Member { receiver, .. } = *self.src.expression(member)?.payload() {
            if !matches!(
                self.member_field_access(member, receiver)?,
                Some(FieldAccess::Payload | FieldAccess::Inline)
            ) {
                return Ok(false);
            }
            if self.class_handle(receiver)? {
                return Ok(true);
            }
            member = self.ungroup(receiver)?;
        }
        Ok(true)
    }

    /// 直接名称或字段链根的顺序容器元素读取。先由内到外求地址与下标，
    /// 仅在末级元素取值时复核根可用性或独占借用冲突。
    pub(super) fn read_index(
        &mut self,
        expr: ExpressionId,
        receiver: ExpressionId,
        index: ExpressionId,
    ) -> Result<(), String> {
        if !self.read_element(expr)? {
            // 元素字段中的容器再取下标：中间元素只求地址，末级元素取值时才复核所属根。
            let addressed = match self.element_field_base(receiver)? {
                Some(element) => self.element_address(element)?,
                None => None,
            };
            let Some((local, recheck)) = addressed else {
                self.read_expr(receiver)?;
                return self.read_expr(index);
            };
            self.read_projected_index(index, local)?;
            if recheck || self.mentions(index, &[local])? {
                if !self.copyable_expr(expr)? {
                    return Err(
                        "general: move-only element behind an element field and an index effect"
                            .into(),
                    );
                }
                let reported = bytes(self.src.expression(expr)?.span());
                self.recheck_element(local, expr, reported)?;
            }
        }
        Ok(())
    }

    /// 字段投影只求元素地址。内建 size 等非字段成员仍需读取 receiver 的值。
    pub(super) fn read_member_receiver(
        &mut self,
        member: UnitExpressionId,
        receiver: ExpressionId,
    ) -> Result<(), String> {
        // 可复制的元素字段在成员处按整个元素取值（SPEC-1375），诊断标在末级字段名上。
        if let Some(element) = self.element_field_base(member.expression())?
            && let Some((local, recheck)) = self.element_address(element)?
        {
            if recheck {
                // MoveOnly 字段由外层消费者在元素上取得借用，诊断位置随消费者而变（SPEC-1380）。
                if !self.copyable_expr(member.expression())? {
                    return Err(
                        "general: move-only element field behind an index effect or closure".into(),
                    );
                }
                let Expression::Member { name_span, .. } =
                    *self.src.expression(member.expression())?.payload()
                else {
                    return Err("general: field fact without a member".into());
                };
                self.recheck_element(local, element, bytes(name_span))?;
            }
            return Ok(());
        }
        if let Some(field) = self.src.typed.aggregate_projection(member)
            && field.receiver()
                == UnitAggregateProjectionReceiver::Expression(self.src.id(receiver))
            && self.element_address(receiver)?.is_some()
        {
            return Ok(());
        }
        // 内建 size 的共享借用以整个 receiver 为目标，保留接收者外层分组。
        let typed = self.src.typed;
        let size_receiver = typed
            .container_size(member)
            .map(|size| size.receiver())
            .or_else(|| typed.map_size(member).map(|size| size.receiver()));
        if size_receiver == Some(self.src.id(receiver)) && self.read_element(receiver)? {
            return Ok(());
        }
        self.read_expr(receiver)
    }

    /// 按实际取值点 `]` 排序，避免遮住先前根检查、字段和实参的拒绝。诊断区间取决于读取用途。
    fn read_element(&mut self, expr: ExpressionId) -> Result<bool, String> {
        let Some((local, recheck)) = self.element_address(expr)? else {
            return Ok(false);
        };
        if recheck {
            let reported = bytes(self.src.expression(expr)?.span());
            self.recheck_element(local, expr, reported)?;
        }
        Ok(true)
    }

    /// 在 `element` 的 `]` 处复核所属根，诊断区间取 `reported`。
    fn recheck_element(
        &mut self,
        local: LocalId,
        element: ExpressionId,
        reported: Span,
    ) -> Result<(), String> {
        let end = self.src.expression(self.ungroup(element)?)?.span().end();
        let at = Span {
            start: end - 1,
            end,
        };
        self.read(local, at);
        self.field_reads.push((local, at, reported));
        Ok(())
    }

    /// `xs[i].child.id`：字段链起点处的元素下标表达式。
    fn element_field_base(&self, expr: ExpressionId) -> Result<Option<ExpressionId>, String> {
        let typed = self.src.typed;
        let mut current = self.ungroup(expr)?;
        loop {
            let Some(UnitAggregateProjectionReceiver::Expression(receiver)) = typed
                .aggregate_projection(self.src.id(current))
                .filter(|field| field.kind() == UnitAggregateProjectionKind::Field)
                .map(|field| field.receiver())
            else {
                return Ok(None);
            };
            current = self.ungroup(receiver.expression())?;
            if typed.element_place(self.src.id(current)).is_some() {
                return Ok(Some(current));
            }
        }
    }

    /// 直接名称或字段链后的连续下标先由内到外求地址。中间元素作 receiver 时不取值，
    /// 下标操作数自身按值求一次。返回所属根和末级是否须复核。
    fn element_address(&mut self, expr: ExpressionId) -> Result<Option<(LocalId, bool)>, String> {
        let mut base = self.ungroup(expr)?;
        let mut indices = Vec::new();
        while let Some(place) = self.src.typed.element_place(self.src.id(base)) {
            let (receiver, index) = self.element_operands(base, place)?;
            indices.push(index);
            base = self.ungroup(receiver)?;
        }
        if indices.is_empty() {
            return Ok(None);
        }
        let Some(root) = self.chain_root(base)? else {
            return Ok(None);
        };
        let Some(Val::Place(local, _)) = self.name(root)? else {
            return Ok(None);
        };
        // 活跃独占捕获在闭包开启时已验证过根可用，地址求值阶段不再发出会误报冲突的共享读取。
        let exclusive_capture = self.loans.iter().any(|loan| {
            loan.open
                && loan.root == local
                && loan.closure.as_ref().is_some_and(|hold| hold.exclusive)
        });
        if !exclusive_capture {
            self.read_expr(base)?;
        }
        let mut touched = false;
        // 直接写出的局部容器在首个下标完成后才取元素地址；其余接收者都是投影。
        let mut projected = base != root;
        for index in indices.into_iter().rev() {
            if projected {
                self.read_projected_index(index, local)?;
            } else {
                self.read_expr(index)?;
            }
            projected = true;
            touched = touched || self.mentions(index, &[local])?;
        }
        Ok(Some((local, touched || exclusive_capture)))
    }

    /// 求值投影接收者（`h.xs[i]`、`g[0][i]`）的下标。前端在下标正常完成时才把对接收者的改写报为
    /// L0135（SPEC-1523），内核没有对应操作：下标改写或独占所属根时退回范围外。移出由取值点复核。
    fn read_projected_index(&mut self, index: ExpressionId, local: LocalId) -> Result<(), String> {
        if !self.mentions(index, &[local])? {
            return self.read_expr(index);
        }
        let emitted: Vec<_> = self.blocks.iter().map(|b| b.statements.len()).collect();
        self.read_expr(index)?;
        let writes = self.blocks.iter().enumerate().any(|(id, block)| {
            block.statements[emitted.get(id).copied().unwrap_or(0)..]
                .iter()
                .any(|statement| self.writes_root(&statement.op, local))
        });
        if writes {
            return Err("general: index writes the root of its projected receiver".into());
        }
        Ok(())
    }

    /// 操作是否替换、写入或独占借用 `local`；整值移出不算。
    fn writes_root(&self, op: &Op, local: LocalId) -> bool {
        match op {
            Op::Init(to) | Op::ReplaceFresh(to) | Op::ReplaceFrom { to, .. } => *to == local,
            Op::Transfer { to, .. } => *to == local,
            Op::Write(target) => target.local == local,
            Op::CallUnit {
                callee, arguments, ..
            } => arguments
                .iter()
                .zip(&self.callees[*callee])
                .any(|(argument, parameter)| {
                    argument.local == local && parameter.mode == Mode::Inout
                }),
            Op::BorrowOpen { source, kind, .. } => {
                source.local == local && *kind != BorrowKind::Shared
            }
            _ => false,
        }
    }

    /// 调用中的元素访问。下标没有单独的操作数，须先排除会改变所有权状态或提前退出的求值。
    pub(super) fn element_argument(
        &mut self,
        operand: &Operand,
        mode: Mode,
    ) -> Result<Option<ElementOperand>, String> {
        // 借出元素字段（含方法 receiver）时，访问范围是整个元素（SPEC-1380）；`&ps[1].xs` 独占整个
        // 元素（SPEC-1574）。独占的方法 receiver 没有对应操作，仍退回范围外。
        let field_element = match mode {
            Mode::Shared => self.element_field_base(operand.value)?,
            Mode::Inout if operand.marker.is_some() && !operand.receiver => {
                self.element_field_base(operand.value)?
            }
            _ => None,
        };
        if mode == Mode::Inout
            && field_element.is_some()
            && !self.element_field_writable(operand.value)?
        {
            return Err("general: exclusive borrow of a read-only element field".into());
        }
        if field_element.is_none()
            && (operand.two_phase
                || operand.receiver
                || mode == Mode::Inout && operand.marker.is_none())
        {
            return Ok(None);
        }
        let inner = match field_element {
            Some(element) => element,
            None => self.ungroup(operand.value)?,
        };
        let Some(place) = self.src.typed.element_place(self.src.id(inner)) else {
            return Ok(None);
        };
        // 先前操作数尚未交给内核。若它们已触及此容器，移出尝试必须在同一调用内
        // 按顺序检查。其余分量移出仍走 MoveComponent，复制读取也沿用原来的求值。
        let span = if mode == Mode::Own {
            let ty = self.src.typed.expression_type(self.src.id(inner));
            if !ty.is_some_and(|ty| self.src.typed.copyability(ty) == Copyability::MoveOnly) {
                return Ok(None);
            }
            let Some(Val::Place(root, _)) =
                self.name(self.ungroup(place.receiver().expression())?)?
            else {
                return Ok(None);
            };
            if !self
                .pending
                .last()
                .is_some_and(|frame| frame.arguments.iter().any(|arg| arg.local == root))
            {
                return Ok(None);
            }
            bytes(self.src.expression(inner)?.span())
        } else {
            operand
                .marker
                .unwrap_or(bytes(self.src.expression(operand.value)?.span()))
        };
        let Some(argument) = self.direct_element(inner, place, mode, span)? else {
            return Ok(None);
        };
        let index = place.index().expression();
        self.check_index(index)?;
        self.reject_hidden_borrow_calls(operand.value)?;
        // 可复制的名称也可能受闭包持有的独占借用限制。
        if let Some(Val::Place(local, at)) = self.name(self.ungroup(index)?)? {
            let held_exclusively = |root| {
                self.loans.iter().any(|loan| {
                    loan.open
                        && loan.root == root
                        && loan.closure.as_ref().is_some_and(|hold| hold.exclusive)
                })
            };
            // 若同一调用已按值交付整根，只有顺序检查操作数才能在下标前发现根已移出。
            let prior_handoff = self.pending.last().is_some_and(|frame| {
                frame
                    .parameters
                    .iter()
                    .zip(&frame.arguments)
                    .any(|(param, arg)| {
                        arg.local == argument.local && super::takes_whole_root(param, arg)
                    })
            });
            let blocked = held_exclusively(local) && !prior_handoff;
            // 不申请元素借用时，仍须先在根名处检查可用性。若已有独占捕获，
            // 开启时已验证过根可用，额外共享读取反会产生错误的冲突。
            if blocked && !held_exclusively(argument.local) {
                self.read(argument.local, argument.name.unwrap_or(argument.span));
            }
            self.read(local, at);
            // 活跃独占捕获下的读取由内核在下标名称处拒绝。和正式调用一样，
            // 该实参求值未完成，不再申请可能与先前实参冲突的元素借用。
            if blocked {
                return Ok(Some(ElementOperand::IndexReadOnly));
            }
        }
        Ok(Some(ElementOperand::Access(argument)))
    }

    /// 核对 Phase 2 的 receiver 和下标均来自当前源码。
    fn element_operands(
        &self,
        expr: ExpressionId,
        place: UnitElementPlaceDescriptor,
    ) -> Result<(ExpressionId, ExpressionId), String> {
        let Expression::Index { receiver, index } = *self.src.expression(expr)?.payload() else {
            return Err("general: element fact without a subscript".into());
        };
        if place.expression() != self.src.id(expr)
            || place.receiver() != self.src.id(receiver)
            || place.index() != self.src.id(index)
        {
            return Err("general: subscript differs from its element fact".into());
        }
        Ok((receiver, index))
    }

    fn direct_element(
        &mut self,
        expr: ExpressionId,
        place: UnitElementPlaceDescriptor,
        mode: Mode,
        span: Span,
    ) -> Result<Option<Argument>, String> {
        let (receiver, index) = self.element_operands(expr, place)?;
        if mode == Mode::Inout && !place.is_mutable() {
            return Err("general: subscript differs from its element fact".into());
        }
        let root = self.ungroup(receiver)?;
        let (local, name) = match self.name(root)? {
            Some(Val::Place(local, name)) => (local, name),
            // 借用局部本身不是 Shared 绑定：对其元素做 Inout 写入/借用与自身活跃借用冲突（L0135）。
            // 若底层根自身是 Shared 形参，内核会先报 LOAN_IMMUTABLE，保守退回范围外。
            Some(Val::Loan(loan, name)) if mode == Mode::Inout => {
                let origin = self.loans[loan].root;
                if self.locals[origin].root == Root::Shared {
                    return Err(
                        "general: element mutation through a borrow of a shared root".into(),
                    );
                }
                self.push(Op::BorrowUse(loan), name);
                (origin, name)
            }
            // 未跟踪借用绑定（如 `for` 元素）沿用原有只读代理，报 LOAN_IMMUTABLE（L0134）。
            Some(Val::Borrowed) if mode == Mode::Inout => {
                let Some((local, _, Some(name))) = self.inout_borrowed_place(root, Some(span))?
                else {
                    return Ok(None);
                };
                (local, name)
            }
            _ => return Ok(None),
        };
        let identity = syntax_index(self.src.ast, index, |at| {
            self.text
                .get(at.start()..at.end())
                .ok_or(SourceError::SpanOutOfBounds {
                    source_id: at.source_id(),
                    start: at.start(),
                    end: at.end(),
                    source_len: self.text.len(),
                })
        })
        .map_err(message)?;
        // 嵌套求值时，外层 Shared 元素暂由整根 BorrowOpen 持有。若两个下标可分离，
        // 整根持有会误报冲突。只有同一调用内才交给内核区分它们。
        if mode != Mode::Shared
            && self.pending.iter().any(|frame| {
                frame
                    .held
                    .iter()
                    .any(|&id| self.loans[id].open && self.loans[id].root == local)
                    && frame.arguments.iter().any(|outer| {
                        outer.local == local
                            && matches!(outer.element, Some(ElementIndex::Known(i))
                            if !identity.may_alias(ElementIndexIdentity::Known(i)))
                    })
            })
        {
            return Err("general: nested access to distinct reserved elements".into());
        }
        if mode == Mode::Inout
            && self
                .element_holds
                .iter()
                .any(|&id| self.loans[id].open && self.loans[id].root == local)
        {
            return Err("general: exclusive element access under an element field borrow".into());
        }
        let element = match identity {
            ElementIndexIdentity::Known(i) => ElementIndex::Known(i),
            ElementIndexIdentity::Unknown => ElementIndex::Unknown,
        };
        // mutating 捕获只允许直接整值替换。代理仍使用容器根类型，不能把元素当成独立局部。
        let local = if mode == Mode::Inout && self.mutating_captures.contains(&local) {
            self.capture_proxy(receiver)?
        } else {
            local
        };
        Ok(Some(Argument {
            local,
            span,
            field: None,
            element: Some(element),
            receiver: false,
            name: Some(name),
        }))
    }

    /// 字段链根（可带内层下标）的元素写入：`h.xs[i] = v`、`o.inner.xs[i] = v`、`h.xs[i][j] = v`。
    /// 投影为携带一级字段身份的元素 `Op::Write`，由内核按根可独占性及字段借用重叠判定。
    fn field_element_write(
        &mut self,
        expr: ExpressionId,
        place: UnitElementPlaceDescriptor,
        span: Span,
    ) -> Result<Option<(Argument, Vec<ExpressionId>)>, String> {
        let (receiver, index) = self.element_operands(expr, place)?;
        if !place.is_mutable() {
            return Err("general: subscript differs from its element fact".into());
        }
        let mut base = self.ungroup(receiver)?;
        let mut inner_indices = Vec::new();
        while let Some(inner_place) = self.src.typed.element_place(self.src.id(base)) {
            let (inner_receiver, inner_index) = self.element_operands(base, inner_place)?;
            if self.has_nothing(inner_index)? || self.has_jump(inner_index)? {
                return Err("general: element assignment with a diverging index".into());
            }
            inner_indices.push(inner_index);
            base = self.ungroup(inner_receiver)?;
        }
        let Expression::Member {
            name_span: leaf_name,
            safe: false,
            ..
        } = self.src.expression(base)?.payload()
        else {
            return Ok(None);
        };
        let leaf_name = bytes(*leaf_name);
        let mut member = base;
        let mut deep = false;
        let root_expr = loop {
            let Expression::Member {
                receiver,
                safe: false,
                ..
            } = self.src.expression(member)?.payload()
            else {
                return Ok(None);
            };
            let Some(projection) = self.src.typed.aggregate_projection(self.src.id(member)) else {
                return Ok(None);
            };
            if projection.kind() != UnitAggregateProjectionKind::Field {
                return Ok(None);
            }
            let inner = self.ungroup(*receiver)?;
            if matches!(self.src.expression(inner)?.payload(), Expression::Name) {
                break inner;
            }
            deep = true;
            member = inner;
        };
        let Some((local, first, _)) = self.field_place(member, true)? else {
            return Ok(None);
        };
        if !self.pending.is_empty() {
            return Err("general: writes inside a call argument".into());
        }
        // 前端按完整路径区分深层兄弟字段借用（`o.inner.n` 与 `o.inner.xs` 不重叠），内核粒度为一级字段。
        if deep
            && self
                .loans
                .iter()
                .any(|loan| loan.open && loan.root == local && loan.deep.is_some())
        {
            return Err("general: nested field element write under a deeper borrow".into());
        }
        let identity = syntax_index(self.src.ast, index, |at| {
            self.text
                .get(at.start()..at.end())
                .ok_or(SourceError::SpanOutOfBounds {
                    source_id: at.source_id(),
                    start: at.start(),
                    end: at.end(),
                    source_len: self.text.len(),
                })
        })
        .map_err(message)?;
        let element = match identity {
            ElementIndexIdentity::Known(i) => ElementIndex::Known(i),
            ElementIndexIdentity::Unknown => ElementIndex::Unknown,
        };
        let local = if self.mutating_captures.contains(&local) {
            self.capture_proxy(root_expr)?
        } else {
            local
        };
        Ok(Some((
            Argument {
                local,
                span,
                field: Some(first),
                element: Some(element),
                receiver: false,
                name: Some(leaf_name),
            },
            inner_indices,
        )))
    }

    /// 对不逐项求值的下标，排除不受支持的控制流与别名。未被独占保留的
    /// Copyable 跟踪槽名称只产生读取（SPEC-1042）。
    pub(super) fn check_index(&self, index: ExpressionId) -> Result<(), String> {
        if self.touches(index)? && !self.copyable_unreserved_index(index)? {
            return Err("general: index touches a tracked value".into());
        }
        if self.has_jump(index)? || self.has_nothing(index)? {
            return Err("general: jump inside an index".into());
        }
        if self.has_lambda(index)? {
            return Err("general: lambda inside an index".into());
        }
        Ok(())
    }

    /// 下标表达式是否是未被活跃调用独占保留的 `Copyable` 跟踪槽名称（可带括号）（SPEC-1042）。
    fn copyable_unreserved_index(&self, expr: ExpressionId) -> Result<bool, String> {
        let inner = self.ungroup(expr)?;
        let Some(Val::Place(local, _)) = self.name(inner)? else {
            return Ok(false);
        };
        if self.types[self.locals[local].ty] != TypeClass::Copyable {
            return Ok(false);
        }
        let reserved = self.pending.iter().any(|frame| {
            frame
                .parameters
                .iter()
                .zip(&frame.arguments)
                .any(|(parameter, argument)| {
                    parameter.mode == Mode::Inout && argument.local == local
                })
        });
        Ok(!reserved)
    }
}
