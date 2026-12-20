//! 在所支持的单一 if 内，比较源码声明调用的签名、实参及真假两条路径的执行顺序。
use super::{
    BuiltinType, DeclarationId, Edge, Input, Mode, Op, ParameterMode, Slots, Source, Span,
    StatementId,
};
use crate::host::bytes;
use lang_frontend::type_checking::{UnitCallDescriptor, UnitCallTarget};
use lang_frontend_kernel::input::TypeClass;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone)]
struct SourceCall {
    declaration: DeclarationId,
    parameter_type: usize,
    local: usize,
    operand: Span,
}

pub(super) struct SourceCalls {
    /// 函数体内的直接调用，各出现一次并参与路径顺序核对。
    sites: BTreeMap<Span, SourceCall>,
    /// 体外、实参已有投影槽的 Unit 调用，即内联的工厂体调用。每次入场重复出现，只核对目标与实参。
    inlined: BTreeMap<Span, SourceCall>,
    body: Span,
    then_arm: Span,
}

impl SourceCalls {
    fn is_direct(&self, span: Span) -> bool {
        span.start >= self.body.start && span.end <= self.body.end
    }
}

impl Source<'_> {
    /// 从验证后的整个调用表独立取证，按原符号、类型身份找到中立输入的槽号。
    pub(super) fn source_calls(
        &self,
        body: StatementId,
        then_arm: StatementId,
        slots: &Slots,
    ) -> Result<SourceCalls, String> {
        let body = bytes(self.statement(body)?.span());
        let unit = self.builtin(BuiltinType::Unit)?;
        let mut sites = BTreeMap::new();
        let mut inlined = BTreeMap::new();
        for call in self.typed.calls() {
            let id = call.expression();
            let UnitCallTarget::Declaration(declaration) = call.target() else {
                continue;
            };
            // 工厂调用返回资源，由入场和交付投影单独核对；这里只登记 Unit 消费调用。
            if id.source_unit() != self.unit || call.return_type() != unit {
                continue;
            }
            let span = bytes(self.expression(id.expression())?.span());
            if span.start < body.start || span.end > body.end {
                if let Ok(expected) = self.source_call(call, declaration, slots) {
                    inlined.insert(span, expected);
                }
                continue;
            }
            let expected = self.source_call(call, declaration, slots)?;
            if sites.insert(span, expected).is_some() {
                return Err(format!(
                    "duplicate Phase 2 call at {}..{}",
                    span.start, span.end
                ));
            }
        }
        Ok(SourceCalls {
            sites,
            inlined,
            body,
            then_arm: bytes(self.statement(then_arm)?.span()),
        })
    }

    fn source_call(
        &self,
        call: &UnitCallDescriptor,
        declaration: DeclarationId,
        slots: &Slots,
    ) -> Result<SourceCall, String> {
        let [arg] = call.arguments() else {
            return Err("expected a single resolved source argument".into());
        };
        let operand = self.direct_operand(call.expression().expression())?;
        let symbol = self.named_symbol(operand)?;
        if arg.mode() != ParameterMode::Value
            || self.typed.symbol_type(symbol) != Some(arg.parameter_type())
        {
            return Err("expected a source Own parameter matching the operand type".into());
        }
        Ok(SourceCall {
            declaration,
            parameter_type: slots
                .type_slot(arg.parameter_type())
                .ok_or("missing source parameter type slot")?,
            local: slots
                .local_slot(symbol)
                .ok_or("missing source operand slot")?,
            operand: bytes(self.expression(operand)?.span()),
        })
    }
}

impl SourceCalls {
    pub(super) fn verify(
        mut self,
        input: &Input,
        declarations: &[DeclarationId],
    ) -> Result<(), String> {
        if input.callees.len() != declarations.len() {
            return Err(
                "projected callee table differs in length from its declaration table".into(),
            );
        }
        self.verify_path(input, true)?;
        self.verify_path(input, false)?;
        self.verify_inlined_windows(input)?;
        let mut unseen: BTreeSet<Span> = self.inlined.keys().copied().collect();
        // 全图检查也能发现藏在不可达块中的额外或重复调用。
        for step in input.blocks.iter().flat_map(|block| &block.statements) {
            let Op::CallUnit {
                callee, arguments, ..
            } = &step.op
            else {
                continue;
            };
            let Span { start, end } = step.span;
            let unexpected =
                || format!("unexpected or duplicate projected source call at {start}..{end}");
            let expected = if self.is_direct(step.span) {
                self.sites.remove(&step.span).ok_or_else(unexpected)?
            } else {
                unseen.remove(&step.span);
                self.inlined
                    .get(&step.span)
                    .cloned()
                    .ok_or_else(unexpected)?
            };
            if declarations.get(*callee) != Some(&expected.declaration) {
                return Err(format!(
                    "projected call target differs from Phase 2 at {start}..{end}"
                ));
            }
            if !matches!(input.callees[*callee].as_slice(), [p] if p.mode == Mode::Own && p.ty == expected.parameter_type)
                || input.types.get(expected.parameter_type) != Some(&TypeClass::LexicalResource)
                || input.locals.get(expected.local).map(|l| l.ty) != Some(expected.parameter_type)
                || !matches!(arguments.as_slice(), [arg] if arg.local == expected.local
                    && arg.span == expected.operand && arg.field.is_none() && arg.element.is_none()
                    && !arg.receiver && arg.name.is_none())
            {
                return Err(format!(
                    "projected call signature or operand differs from Phase 2 at {start}..{end}"
                ));
            }
        }
        if let Some((span, _)) = self.sites.first_key_value() {
            return Err(format!(
                "missing projected source call at {}..{}",
                span.start, span.end
            ));
        }
        if let Some(span) = unseen.first() {
            return Err(format!(
                "missing inlined factory call at {}..{}",
                span.start, span.end
            ));
        }
        Ok(())
    }

    /// 内联调用只能出现在工厂入场窗口内：`BindOwn` 打开形参槽，同块的 `StorageDead` 关闭它，
    /// 期间恰好消费该形参一次。删除、重复或挪出窗口的候选都会被拒绝。
    fn verify_inlined_windows(&self, input: &Input) -> Result<(), String> {
        let formals: BTreeSet<usize> = self.inlined.values().map(|call| call.local).collect();
        for block in &input.blocks {
            // (形参槽, 是否已消费)
            let mut open: Option<(usize, bool)> = None;
            for step in &block.statements {
                let Span { start, end } = step.span;
                match &step.op {
                    Op::BindOwn { to, .. } if formals.contains(to) => {
                        if open.is_some() {
                            return Err(format!("nested factory entry at {start}..{end}"));
                        }
                        open = Some((*to, false));
                    }
                    Op::CallUnit { arguments, .. } if !self.is_direct(step.span) => {
                        match (&mut open, arguments.as_slice()) {
                            (Some((formal, seen)), [arg]) if arg.local == *formal && !*seen => {
                                *seen = true;
                            }
                            _ => {
                                return Err(format!(
                                    "inlined factory call at {start}..{end} is outside a single factory entry"
                                ));
                            }
                        }
                    }
                    Op::StorageDead(local) if formals.contains(local) => match open.take() {
                        Some((formal, true)) if formal == *local => {}
                        _ => {
                            return Err(format!(
                                "factory entry closes at {start}..{end} without its inlined call"
                            ));
                        }
                    },
                    _ => {}
                }
            }
            if open.is_some() {
                return Err("factory entry is still open at the end of its block".into());
            }
        }
        Ok(())
    }

    /// 源码按字节顺序执行，假路径跳过 then 体。候选则从实际入口跟随边。
    fn verify_path(&self, input: &Input, guard: bool) -> Result<(), String> {
        let arm = self.then_arm;
        let mut expected = self
            .sites
            .keys()
            .filter(|s| guard || s.start < arm.start || s.end > arm.end);
        let mut block = input.entry;
        let mut branched = false;
        for _ in 0..input.blocks.len() {
            let current = input
                .blocks
                .get(block)
                .ok_or("invalid block on the projected call path")?;
            for step in &current.statements {
                if matches!(step.op, Op::CallUnit { .. })
                    && self.is_direct(step.span)
                    && (expected.next() != Some(&step.span)
                        || (step.span.start >= arm.start) != branched)
                {
                    return Err(format!(
                        "projected source call at {}..{} is out of order on guard={guard}",
                        step.span.start, step.span.end
                    ));
                }
            }
            match current.edge {
                Edge::Return if branched && expected.next().is_none() => return Ok(()),
                Edge::Return => {
                    return Err(format!("incomplete projected call path on guard={guard}"));
                }
                Edge::Goto(next) => block = next,
                Edge::Branch(yes, no) if !branched => {
                    branched = true;
                    block = if guard { yes } else { no };
                }
                Edge::Branch(..) => {
                    return Err("multiple branches on the projected call path".into());
                }
            }
        }
        Err("projected call path does not reach Return".into())
    }
}
