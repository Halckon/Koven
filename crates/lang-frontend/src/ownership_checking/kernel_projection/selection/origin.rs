//! SPEC-1104。仅对直线前缀上的同根整值实参，分别由两条实际选臂验证首错。
use super::super::{Projection, Val, borrow_local::Loan};
use super::{Builder, Selection, UNPROVEN, bytes};
use crate::{
    ast::{ExpressionId, StatementId},
    parser::{Expression, ParameterModeMarker, Statement},
    type_checking::{ParameterMode, UnitCallTarget},
};
use lang_frontend_kernel::{
    Failure,
    input::{
        BorrowId, BorrowKind, Edge, LocalId, Mode, Op, Root, Span, Statement as Step, TypeClass,
    },
    ownership::check_flow_in_evaluation_order,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in super::super) struct Site {
    call: ExpressionId,
    argument: usize,
    mode: Mode,
    root: LocalId,
    primary: Span,
    origins: [Span; 2],
}

impl Builder<'_> {
    /// 两臂各自从同轮调用和实际投影核销操作数。没有唯一直接调用、发生折算或转换时不改顺序。
    pub(super) fn selected_conflict_site(
        &self,
        statement: StatementId,
        steps: &[Step],
        reordered: &[LocalId],
        captures: [&[BorrowId]; 2],
    ) -> Result<Site, String> {
        let Statement::Expression { expression } = *self.src.statement(statement)?.payload() else {
            return Err(UNPROVEN.into());
        };
        let node = self.src.expression(expression)?;
        let Expression::Call {
            callee: target,
            arguments,
            ..
        } = node.payload()
        else {
            return Err(UNPROVEN.into());
        };
        let [step] = steps else {
            return Err(UNPROVEN.into());
        };
        let Op::CallUnit {
            callee,
            arguments: actual,
            reserved_receiver: false,
        } = &step.op
        else {
            return Err(UNPROVEN.into());
        };
        let typed = self.src.typed;
        let call = typed.call(self.src.id(expression)).ok_or(UNPROVEN)?;
        if step.span != bytes(node.span())
            || !matches!(self.src.expression(*target)?.payload(), Expression::Name)
            || !matches!(call.target(), UnitCallTarget::Declaration(_))
            || call.receiver().is_some()
            || arguments.len() != actual.len()
            || call.arguments().len() != actual.len()
        {
            return Err(UNPROVEN.into());
        }
        let mut first = None;
        for (i, arg) in actual.iter().enumerate() {
            let mode = self.callees[*callee][i].mode;
            if mode == Mode::Shared || !reordered.contains(&arg.local) {
                continue;
            }
            let syntax = &arguments[i];
            let binding = &call.arguments()[i];
            let Some(Val::Place(root, name)) = self.name(syntax.value)? else {
                return Err(UNPROVEN.into());
            };
            let slot = &self.locals[root];
            let primary = match (mode, binding.mode(), syntax.mode_marker) {
                (Mode::Own, ParameterMode::Value, None) => name,
                (Mode::Inout, ParameterMode::Inout, Some(ParameterModeMarker::Inout(marker)))
                    if slot.mutable =>
                {
                    bytes(marker)
                }
                _ => return Err(UNPROVEN.into()),
            };
            if root != arg.local
                || slot.root != Root::Owned
                || self.types[slot.ty] == TypeClass::Copyable
                || arg.span != primary
                || arg.name != (mode == Mode::Inout).then_some(name)
                || arg.field.is_some()
                || arg.element.is_some()
                || arg.receiver
                || binding.argument_index() != i
                || binding.crosses_thread()
                || typed.expression_type(self.src.id(syntax.value))
                    != Some(binding.parameter_type())
            {
                return Err(UNPROVEN.into());
            }
            first.get_or_insert(Site {
                call: expression,
                argument: i,
                mode,
                root,
                primary,
                origins: self.retained_origins(root, captures)?,
            });
        }
        first.ok_or_else(|| UNPROVEN.into())
    }

    /// 在分支前的实际开启次序中，仅删去未选臂的捕获。更早的共同借用仍排在前面。
    fn retained_origins(
        &self,
        root: LocalId,
        captures: [&[BorrowId]; 2],
    ) -> Result<[Span; 2], String> {
        let mut kept = [None, None];
        let mut found = [false, false];
        for step in &self.blocks[0].statements {
            let Op::BorrowOpen {
                borrow,
                source,
                kind,
                ref tail,
            } = step.op
            else {
                continue;
            };
            let loan = &self.loans[borrow];
            if !loan.open || loan.root != root {
                continue;
            }
            let origin = source.name.ok_or(UNPROVEN)?;
            if kind != BorrowKind::Shared
                || source.local != root
                || source.field.is_some()
                || source.element.is_some()
                || source.receiver
                || !tail.is_empty()
                || loan.parent.is_some()
                || loan.deep.is_some()
                || loan.symbol.is_none()
                || loan.scope != 0
            {
                return Err(UNPROVEN.into());
            }
            for arm in 0..2 {
                found[arm] |= captures[arm].contains(&borrow);
                if !captures[1 - arm].contains(&borrow) {
                    kept[arm].get_or_insert(origin);
                }
            }
        }
        if found != [true, true] {
            return Err(UNPROVEN.into());
        }
        Ok([kept[0].ok_or(UNPROVEN)?, kept[1].ok_or(UNPROVEN)?])
    }
}

impl Selection {
    pub(in super::super) fn prove_diagnostic_origin(
        self,
        projection: &mut Projection,
        loans: &[Loan],
    ) -> Result<(), String> {
        if let Some(site) = self.conflict {
            return projection.prove_selected_conflicts(site);
        }
        // 同一槽的两个捕获可以只有一个形成成功。按完整组合判定查找实际的外层借用，
        // 避免把同根普通借用或闭包体自己的拒绝当成已回滚捕获。
        if self.unproven_formation == [None, None] {
            return Ok(());
        }
        let Err(Failure::Reject {
            code,
            local,
            span,
            conflict: Some(origin),
        }) = projection.check()
        else {
            return Ok(());
        };
        // 只有实际逃逸首错引用了未证的形成位置时退出，不让未选中的来源遮住更早错误。
        if code == "CLOSURE_ESCAPE"
            && self.escape == Some((span, origin))
            && self.unproven_formation.contains(&Some(origin))
        {
            return Err(UNPROVEN.into());
        }
        if code == "LOAN_CONFLICT" {
            for step in projection
                .input
                .blocks
                .iter()
                .flat_map(|block| &block.statements)
            {
                if let Op::BorrowOpen {
                    borrow,
                    source,
                    kind: BorrowKind::Shared,
                    ..
                } = step.op
                    && source.local == local
                    && source.span == origin
                    && source.name == Some(origin)
                    && step.span.end <= span.start
                    && loans[borrow].root == local
                    && let Some(hold) = &loans[borrow].closure
                    && step.span.start == hold.declared
                    && self.holders.iter().enumerate().any(|(i, &s)| {
                        loans[borrow].symbol == Some(s)
                            && self.unproven_formation[i].is_some_and(|formed| {
                                formed.start <= origin.start && origin.end <= formed.end
                            })
                    })
                {
                    return Err(UNPROVEN.into());
                }
            }
        }
        Ok(())
    }
}

impl Projection {
    /// 在交出图之前分别检查两条真实路径。切换的只有入口边，恢复原边后才核对结果。
    pub(in super::super) fn prove_selected_conflicts(&mut self, site: Site) -> Result<(), String> {
        if !self.bodies.is_empty()
            || self.lambdas.len() != 2
            || self
                .lambdas
                .iter()
                .any(|l| !l.projection.lambdas.is_empty())
        {
            return Err(UNPROVEN.into());
        }
        let input = &mut self.input;
        let edge = input.blocks[input.entry].edge;
        let Edge::Branch(yes, no) = edge else {
            return Err(UNPROVEN.into());
        };
        // 同一主区间只能对应两臂各一个实际调用操作数。图中另有同位置访问时，
        // 即使两次查询恰好给出相同首错，也不能确认该拒绝属于所选操作。
        let occurrences = input.blocks.iter().enumerate().flat_map(|(id, block)| {
            block
                .statements
                .iter()
                .filter_map(move |step| match &step.op {
                    Op::CallUnit { arguments, .. }
                        if arguments.iter().any(|a| a.span == site.primary) =>
                    {
                        Some(id)
                    }
                    _ => None,
                })
        });
        if !occurrences.eq([yes, no]) {
            return Err(UNPROVEN.into());
        }
        let results = [yes, no].map(|arm| {
            input.blocks[input.entry].edge = Edge::Goto(arm);
            check_flow_in_evaluation_order(input, &[], &[], &self.replacements)
        });
        input.blocks[input.entry].edge = edge;
        let [(Err(left), true), (Err(right), true)] = results else {
            return Err(UNPROVEN.into());
        };
        for (error, origin) in [&left, &right].into_iter().zip(site.origins) {
            if !matches!(error, Failure::Reject {
                code: "LOAN_CONFLICT", local, span, conflict: Some(prior)
            } if (*local, *span, *prior) == (site.root, site.primary, origin))
            {
                return Err(UNPROVEN.into());
            }
        }
        self.selected_conflicts = Some(Box::new([left, right]));
        Ok(())
    }
}
