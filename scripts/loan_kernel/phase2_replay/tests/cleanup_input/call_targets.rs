//! 在所支持的单一 if 内，比较源码声明调用的签名、实参及真假两条路径的执行顺序。
use super::{
    DeclarationId, Edge, Input, Mode, Op, ParameterMode, Slots, Source, Span, StatementId,
    UnitCallTarget,
};
use crate::host::bytes;
use koven_offline_kernel::input::TypeClass;
use std::collections::BTreeMap;

struct SourceCall {
    declaration: DeclarationId,
    parameter_type: usize,
    local: usize,
    operand: Span,
}

pub(super) struct SourceCalls {
    sites: BTreeMap<Span, SourceCall>,
    then_arm: Span,
}

impl Source<'_> {
    /// 从验证后的整个调用表独立取证，按原符号、类型身份找到中立输入的槽号。
    pub(super) fn source_calls(
        &self,
        body: StatementId,
        then_arm: StatementId,
        slots: &Slots,
    ) -> Result<SourceCalls, String> {
        let body = self.statement(body)?.span();
        let mut sites = BTreeMap::new();
        for call in self.typed.calls() {
            let id = call.expression();
            let UnitCallTarget::Declaration(declaration) = call.target() else {
                continue;
            };
            if id.source_unit() != self.unit {
                continue;
            }
            let span = bytes(self.expression(id.expression())?.span());
            if span.start < body.start() || span.end > body.end() {
                continue;
            }
            let [arg] = call.arguments() else {
                return Err("expected a single resolved source argument".into());
            };
            let operand = self.direct_operand(id.expression())?;
            let symbol = self.named_symbol(operand)?;
            if arg.mode() != ParameterMode::Value
                || self.typed.symbol_type(symbol) != Some(arg.parameter_type())
            {
                return Err("expected a source Own parameter matching the operand type".into());
            }
            let parameter_type = slots
                .types
                .iter()
                .position(|(id, _)| *id == arg.parameter_type())
                .ok_or("missing source parameter type slot")?;
            let local = slots
                .locals
                .iter()
                .position(|(id, _)| *id == symbol)
                .ok_or("missing source operand slot")?;
            let expected = SourceCall {
                declaration,
                parameter_type,
                local,
                operand: bytes(self.expression(operand)?.span()),
            };
            if sites.insert(span, expected).is_some() {
                return Err(format!(
                    "duplicate Phase 2 call at {}..{}",
                    span.start, span.end
                ));
            }
        }
        Ok(SourceCalls {
            sites,
            then_arm: bytes(self.statement(then_arm)?.span()),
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
        // 全图检查也能发现藏在不可达块中的额外或重复调用。
        for step in input.blocks.iter().flat_map(|block| &block.statements) {
            let Op::CallUnit { callee, arguments } = &step.op else {
                continue;
            };
            let Span { start, end } = step.span;
            let expected = self.sites.remove(&step.span).ok_or_else(|| {
                format!("unexpected or duplicate projected source call at {start}..{end}")
            })?;
            if declarations.get(*callee) != Some(&expected.declaration) {
                return Err(format!(
                    "projected call target differs from Phase 2 at {start}..{end}"
                ));
            }
            if !matches!(input.callees[*callee].as_slice(), [p] if p.mode == Mode::Own && p.ty == expected.parameter_type)
                || input.types.get(expected.parameter_type) != Some(&TypeClass::LexicalResource)
                || input.locals.get(expected.local).map(|l| l.ty) != Some(expected.parameter_type)
                || !matches!(arguments.as_slice(), [arg] if arg.local == expected.local && arg.span == expected.operand)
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
