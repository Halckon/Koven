//! 同一调用中已保留的根（Guide 10）：前面的 Shared 实参与两阶段 Inout receiver 在后续操作数求值
//! 期间保持保留，只允许读取。投影在外层调用之前发出嵌套操作，因此在后续操作数求值期间以隐藏
//! 借用区分普通共享与两阶段接收者保留：移出、独占借用与写入由内核在嵌套处判定，
//! 读取与操作数内的分支照常投影。隐藏借用在该操作数求值后、外层调用之前关闭；操作数内的跳转
//! 按借用局部的规则随作用域关闭。
use super::{
    Builder, Val,
    borrow_local::Loan,
    expr::{Operand, operand},
    field_arg::BorrowOperand,
    source::bytes,
};
use crate::{
    ast::ExpressionId,
    parser::{Expression, ParameterModeMarker},
    type_checking::{
        CallableResultSource, Copyability, ExpressionCategory, ParameterMode, UnitCallTarget,
    },
};
use lang_frontend_kernel::input::{
    Argument, BorrowId, BorrowKind, LocalId, Mode, Op, Parameter, TypeClass,
};

impl Builder<'_> {
    /// 先前的同根字段移出必定失败，末项只把一次直接访问的独立复制结果交给外层。
    /// 此时把这次访问留在同一 CallUnit 的权限序列中，前面的独占不会提前结束。
    /// 该序列含 Own 字段，不能用于证明真实调用目标、借用结束或清理计划。
    pub(super) fn last_nested_access(
        &mut self,
        operands: &[Operand],
        index: usize,
    ) -> Result<Option<Operand>, String> {
        if index < 2 || index + 1 != operands.len() {
            return Ok(None);
        }
        let last = &operands[index];
        let Some(BorrowOperand::Call(outer, result)) = last.borrow_argument else {
            return Ok(None);
        };
        let Some(root) = self.failed_field_prefix(&operands[..index])? else {
            return Ok(None);
        };
        let typed = self.src.typed;
        let Some(call) = typed.call(self.src.id(outer)) else {
            return Ok(None);
        };
        if !matches!(call.target(), UnitCallTarget::Declaration(_))
            || call.arguments().iter().any(|binding| {
                binding.crosses_thread()
                    || operands.get(binding.argument_index()).is_none_or(|op| {
                        op.mode != binding.mode()
                            || typed.expression_type(self.src.id(op.value))
                                != Some(binding.parameter_type())
                    })
            })
        {
            return Ok(None);
        }

        // 无 receiver、转换、借用返回或控制流的末次直调没有其他待投影的效果。
        let last = self.ungroup(last.value)?;
        let Expression::Call {
            callee, arguments, ..
        } = self.src.expression(last)?.payload()
        else {
            return Ok(None);
        };
        let Some(inner) = typed.call(self.src.id(last)) else {
            return Ok(None);
        };
        let ([actual], [binding]) = (arguments.as_slice(), inner.arguments()) else {
            return Ok(None);
        };
        if !matches!(self.src.expression(*callee)?.payload(), Expression::Name)
            || !matches!(inner.target(), UnitCallTarget::Declaration(_))
            || inner.receiver().is_some()
            || !matches!(inner.result_source(), CallableResultSource::Owned)
            || inner.return_type() != result
            || typed.copyability(result) != Copyability::Copyable
            || self.has_nothing(last)?
            || binding.category() != ExpressionCategory::Place
            || binding.crosses_thread()
            || typed.expression_type(self.src.id(actual.value)) != Some(binding.parameter_type())
        {
            return Ok(None);
        }
        let place = self.ungroup(actual.value)?;
        let whole = matches!(self.name(place)?, Some(Val::Place(local, _)) if local == root);
        if !whole
            && self
                .field_place(place, true)?
                .is_none_or(|(local, _, _)| local != root)
        {
            return Ok(None);
        }
        // 整根交付与独占按槽名查找。共享借用和字段仍保留完整实参的来源区间。
        let value =
            if whole && matches!(binding.mode(), ParameterMode::Value | ParameterMode::Inout) {
                place
            } else {
                actual.value
            };
        let mut access = operand(self.src.id(value), binding.mode());
        if let Some(ParameterModeMarker::Inout(marker)) = actual.mode_marker {
            access.marker = Some(bytes(marker));
        }
        Ok(Some(access))
    }

    /// 每个先前实参均有一项按序访问。最后一次交付必须是同根整值交付或字段独占之后
    /// 已登记的字段移出尝试；不从其他根、隐藏捕获或已折算的操作数推断这项证据。
    fn failed_field_prefix(&self, prefix: &[Operand]) -> Result<Option<LocalId>, String> {
        let [frame] = self.pending.as_slice() else {
            return Ok(None);
        };
        let Some((param, moved)) = frame.parameters.last().zip(frame.arguments.last()) else {
            return Ok(None);
        };
        if frame.late_receiver
            || frame.reserved_receiver
            || frame.arguments.len() != prefix.len()
            || frame.parameters.len() != prefix.len()
            || !self.rejected_field_move(param, moved)
        {
            return Ok(None);
        }
        let mut retained = false;
        for ((op, arg), param) in prefix.iter().zip(&frame.arguments).zip(&frame.parameters) {
            let Some(name) = self.chain_root(op.value)? else {
                return Ok(None);
            };
            if self.folds_deeper(op.value, arg.field)?
                || !matches!(self.name(name)?, Some(Val::Place(local, _)) if local == arg.local)
            {
                return Ok(None);
            }
            retained |= arg.local == moved.local
                && (super::takes_whole_root(param, arg)
                    || param.mode == Mode::Inout && arg.field.is_some());
        }
        Ok(retained.then_some(moved.local))
    }

    /// `op` 是否以共享使用之外的方式触及指定的根：只有 Shared 实参、按值复制的字段实参
    /// 与非独占借用算共享使用（SPEC-1005）。
    pub(super) fn exceeds_shared_use(&self, op: &Op, roots: &[LocalId]) -> bool {
        let guarded = |local: &LocalId| roots.contains(local);
        match op {
            Op::CallUnit {
                callee, arguments, ..
            } => arguments
                .iter()
                .zip(&self.callees[*callee])
                .any(|(argument, parameter)| {
                    guarded(&argument.local)
                        && !(parameter.mode == Mode::Shared
                            || parameter.mode == Mode::Own
                                && argument.field.is_some()
                                && self.types[parameter.ty] == TypeClass::Copyable)
                }),
            Op::BorrowOpen { source, kind, .. } => {
                *kind == BorrowKind::Exclusive && guarded(&source.local)
            }
            Op::BorrowRebind { .. }
            | Op::BorrowUse(_)
            | Op::BorrowClose(_)
            | Op::StorageLive(_)
            | Op::StorageDead(_)
            | Op::ThreadCapture { .. } => false,
            Op::Init(local)
            | Op::ReplaceFresh(local)
            | Op::Move(local)
            | Op::MoveCapture(local) => guarded(local),
            Op::ReplaceFrom { source, to } => guarded(&source.local) || guarded(to),
            Op::Transfer { from, to } | Op::BindOwn { from, to } => guarded(from) || guarded(to),
            Op::CallSharedFieldOwn { arguments, .. } => {
                arguments.iter().any(|argument| guarded(&argument.local))
            }
            Op::Write(argument) | Op::Escape(argument) => guarded(&argument.local),
            Op::MoveComponent { place, .. } => guarded(&place.local),
        }
    }

    /// 已预留的接收者允许复制，仍保留至调用。前序整根交付与普通独占后的字段访问
    /// 必须由 CallUnit 按实参顺序检查，不能提前读取。
    pub(super) fn copy_before_reuse(
        &self,
        local: LocalId,
        later: &[Operand],
    ) -> Result<bool, String> {
        let Some(frame) = self.pending.last() else {
            return Ok(false);
        };
        for (index, (param, arg)) in frame.parameters.iter().zip(&frame.arguments).enumerate() {
            if arg.local == local
                && !(frame.reserved_receiver && index == 0)
                && param.mode != Mode::Shared
                && !self.rejected_field_move(param, arg)
            {
                return Ok(false);
            }
        }
        for operand in later {
            if self.mentions(operand.value, &[local])? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// 隐藏借用从被保留的完整实参开始。字段名只用于可用性诊断，不能缩短冲突来源。
    pub(super) fn hold_reserved(
        &mut self,
        value: ExpressionId,
        parameters: &[Parameter],
        taken: &[Argument],
        folded_at: &[(usize, ExpressionId)],
        reserved_receiver: bool,
    ) -> Result<Vec<BorrowId>, String> {
        let mut reserved = Vec::new();
        // 用原操作数位置识别两阶段接收者。未触及接收者时，首个被保留的实参仍是共享借用。
        for (index, (parameter, argument)) in parameters.iter().zip(taken).enumerate() {
            // 部分移出一定失败，不会为后续嵌套求值保留根。此前成功的借用仍须逐项保留。
            if self.rejected_field_move(parameter, argument) {
                continue;
            }
            if !self.mentions(value, &[argument.local])? {
                continue;
            }
            let kind = if reserved_receiver && index == 0 {
                BorrowKind::Reserved
            } else if parameter.mode == Mode::Shared {
                BorrowKind::Shared
            } else {
                return Err("general: operand touches a root reserved by the same call".into());
            };
            // 失去字段身份的整根保留只允许共享使用。已知前缀可与兄弟字段分离。
            let folded = folded_at
                .iter()
                .find_map(|&(i, expr)| (i == index).then_some(expr));
            if folded.is_some() && argument.field.is_none() {
                self.shared_only.push(argument.local);
            }
            // 同一根上的各次保留独立记录种类与区间。
            reserved.push((*argument, kind, folded));
        }
        reserved
            .into_iter()
            .map(|(argument, kind, deep)| self.open_reserved(argument, kind, deep))
            .collect()
    }

    /// 已证明的实参持有。二选一的闭包实参和嵌套求值共用同一登记路径。
    pub(super) fn open_reserved(
        &mut self,
        argument: Argument,
        kind: BorrowKind,
        deep: Option<ExpressionId>,
    ) -> Result<BorrowId, String> {
        let tail = self.field_tail(deep, argument.field)?;
        let borrow = self.loans.len();
        self.loans.push(Loan {
            symbol: None,
            root: argument.local,
            parent: None,
            scope: self.scopes.len() - 1,
            open: true,
            field: argument.field,
            deep,
            closure: None,
            cursor: None,
        });
        self.push(
            Op::BorrowOpen {
                borrow,
                tail,
                source: Argument {
                    // 隐藏借用保留根或字段。可分离的嵌套元素访问由 direct_element 排除。
                    element: None,
                    receiver: false,
                    // BorrowOpen 在 source.span 报不可用，冲突来源仍取语句的完整实参。
                    span: argument.name.unwrap_or(argument.span),
                    name: None,
                    ..argument
                },
                kind,
            },
            argument.span,
        );
        Ok(borrow)
    }

    /// 后续操作数求值结束：关闭仍持有的隐藏借用（操作数内的跳转路径已各自关闭）。
    pub(super) fn release_reserved(&mut self, held: Vec<BorrowId>) {
        for borrow in held.into_iter().rev() {
            if self.loans[borrow].open {
                self.loans[borrow].open = false;
                self.push(Op::BorrowClose(borrow), self.span);
            }
        }
    }
}
