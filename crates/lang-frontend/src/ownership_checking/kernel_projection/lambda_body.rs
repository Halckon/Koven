//! 闭包捕获 L3（闭包捕获提案 §3）：lambda 体作为独立的 callable 投影成单独的内核输入（Guide 07：
//! lambda 是 callable，`return` 退出最近的 lambda）。与前端 `check_lambda` 相同，体从空状态开始，
//! lambda 形参按函数类型的形参模式建槽，末尾的表达式语句是结果值。
//!
//! 共享捕获保留原本只读的 Borrow 根，其余用 `Root::Captured` 记录外层权限。
//! mutating 捕获可整值替换，字段和独占实参须区分外层不可写与闭包限制。
//! move 捕获为体拥有的不可变局部，体内再次移出移动专属捕获仍报告范围外。
use super::source::bytes;
use super::{Builder, Lambda, Source};
use crate::{
    ast::ExpressionId,
    name_resolution::{SymbolKind, UnitSymbolId},
    parser::{Expression, ParameterModeMarker, Statement},
    source::Span as SourceSpan,
    type_checking::UnitTypeKind,
};
use lang_frontend_kernel::input::{BlockId, Edge, Op, Root};

/// 捕获在 lambda 体内的绑定（闭包捕获 L3b）。
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Binding {
    /// 普通闭包的共享捕获：只读借用外层的 place。
    Shared,
    /// mutating 捕获：体内可直接赋值的外层 Copyable `var`。
    Mutating,
    /// move 捕获：体拥有的快照或移入的值。
    Moved,
}

impl Builder<'_> {
    /// 投影 lambda 体，把它（及其中嵌套的 lambda 体）的内核输入加入本投影。`captures` 为外层已核实的
    /// 捕获及其绑定；不捕获跟踪值的 lambda 传空。
    pub(super) fn project_lambda_body(
        &mut self,
        lambda: ExpressionId,
        captures: &[(UnitSymbolId, Binding)],
    ) -> Result<(), String> {
        let node = self.src.expression(lambda)?;
        // 以未跟踪的 Copyable 值为根的借用局部不是跟踪值，不进入捕获表；lambda 捕获它时前端报
        // L0164，这里报告范围外。所有 lambda 形态（闭包局部、实参、move lambda）都经过此处。
        let span = node.span();
        for (id, inner) in self.src.ast.expressions().iter() {
            if span.start() <= inner.span().start()
                && inner.span().end() <= span.end()
                && self
                    .symbol_of(id)?
                    .is_some_and(|symbol| self.copyable_borrows.contains(&symbol))
            {
                return Err("general: lambda captures a copyable borrow local".into());
            }
        }
        let Expression::Lambda {
            opener_span,
            parameters,
            arrow_span,
            body,
            ..
        } = node.payload()
        else {
            return Err("general: expected a lambda".into());
        };
        let span = node.span();
        self.reject_body_writes(lambda, span, captures)?;
        let ty = self
            .src
            .typed
            .expression_type(self.src.id(lambda))
            .ok_or("general: unresolved lambda type")?;
        let Some(UnitTypeKind::Function {
            parameters: types, ..
        }) = self.src.typed.types().get(ty)
        else {
            return Err("general: lambda without a function type".into());
        };
        // 无 header 的单形参 lambda 绑定隐式 `it`（锚定在 `{`）。
        let names = if arrow_span.is_none() && types.len() == 1 {
            vec![*opener_span]
        } else {
            parameters.clone()
        };
        if names.len() != types.len() {
            return Err("general: lambda parameters do not match its type".into());
        }
        let Statement::LambdaBody { elements } = self.src.statement(*body)?.payload() else {
            return Err("general: lambda without a body".into());
        };
        let src = Source {
            ast: self.src.ast,
            names: self.src.names,
            typed: self.src.typed,
            unit: self.src.unit,
        };
        let mut inner = Builder::new(src, self.text, bytes(span), self.borrowed_receiver)?;
        // 嵌套体也要收集自己的初始化调用，逐层投影成功后才交回外层。
        if self.selection.is_some() || self.bound_borrow_calls.is_some() {
            inner.bound_borrow_calls = Some(Vec::new());
        }
        inner.current = inner.block();
        inner.enclosing_loop = self.within_loop();
        for (name, parameter) in names.iter().zip(types) {
            let symbol = inner.src.symbol_at(*name, SymbolKind::LambdaParameter)?;
            inner.bind_parameter(symbol, parameter.mode(), bytes(*name))?;
        }
        for &(symbol, binding) in captures {
            let outer = self
                .symbols
                .iter()
                .rev()
                .find(|(s, _)| *s == symbol)
                .map(|&(_, local)| &self.locals[local]);
            inner.bind_capture(symbol, binding, outer, bytes(span))?;
        }
        inner.parameters = inner.locals.len();
        inner.statements(elements, true)?;
        inner.close_loans(0);
        inner.finish(Edge::Return);
        let bound = inner.bound_borrow_calls.take();
        let projection = inner.into_projection()?;
        // 声明或闭包体投影失败时，局部记录不能成为外层的来源证明。
        if let Some(calls) = bound {
            self.bound_borrow_calls
                .get_or_insert_default()
                .extend(calls);
        }
        let block = self.current;
        // 循环内形成的 lambda 只在外层首轮的拒绝上参与捕获检查的合并规则（SPEC-0990/1012，见
        // `Projection::check`）。
        let looped = self.within_loop();
        // 词法外层循环头：体被拒绝时这些循环在前端不做回边检查（SPEC-0996）。
        let loops: Vec<BlockId> = self.loops.iter().rev().map(|l| l.header).collect();
        self.lambdas.push((
            block,
            Lambda {
                formed: bytes(span),
                looped,
                loops: loops.clone(),
                input: projection.input,
                bodies: projection.bodies,
                replacements: projection.replacements,
                field_reads: projection.field_reads,
            },
        ));
        // 嵌套 lambda 的体出错同样属于这些循环的体。
        self.lambdas
            .extend(projection.lambdas.into_iter().map(|lambda| {
                (
                    block,
                    Lambda {
                        loops: loops.clone(),
                        ..lambda
                    },
                )
            }));
        Ok(())
    }

    /// 捕获在体内建槽。未跟踪的类型不建槽（只读的 Copyable 捕获）。
    fn bind_capture(
        &mut self,
        symbol: UnitSymbolId,
        binding: Binding,
        outer: Option<&lang_frontend_kernel::input::Local>,
        span: lang_frontend_kernel::input::Span,
    ) -> Result<(), String> {
        let copyable = self.tracked_copyable(symbol)?;
        let Some(class) = self.move_only(symbol)?.or(copyable) else {
            return Ok(());
        };
        let mutable = match binding {
            Binding::Mutating => true,
            Binding::Shared => outer.is_some_and(|slot| slot.mutable),
            Binding::Moved => false,
        };
        let local = self.local(symbol, class, mutable, false);
        if binding == Binding::Shared {
            // Borrow 形参或未跟踪的借用绑定在捕获之前已经只读，嵌套捕获仍要保留 L0134。
            self.locals[local].root = match outer {
                Some(slot) if slot.root != Root::Shared => Root::Captured,
                _ => Root::Shared,
            };
        }
        // 移动专属的 mutating 捕获与 Inout 形参相同：可整值替换，不能移出（内核按 Exclusive 根报
        // MOVE_BORROWED，对应前端 L0133）（SPEC-1020、SPEC-1038）。
        if binding == Binding::Mutating {
            if copyable.is_none() {
                self.locals[local].root = Root::Exclusive;
            }
            self.mutating_captures.push(local);
        }
        self.push(Op::Init(local), span);
        if binding == Binding::Moved && copyable.is_none() {
            self.owned_captures.push(local);
        }
        Ok(())
    }

    /// 体内的赋值目标与独占位置：体内自己的名称交给体的输入；mutating 捕获只作直接赋值目标；其余
    /// （对其他捕获或 lambda 外符号的写入与独占借用、字段等非名称目标）前端按捕获规则判定
    /// （L0134/L0135），体的输入看不到，报告范围外。
    fn reject_body_writes(
        &self,
        lambda: ExpressionId,
        span: SourceSpan,
        captures: &[(UnitSymbolId, Binding)],
    ) -> Result<(), String> {
        let mut assigned = Vec::new();
        // 捕获元素赋值沿用 SPEC-1014 的直接下标边界。下标或右值提到局部或形参时，
        // 尚未证明对应捕获的读取与移出顺序。
        let mut plain_elements = Vec::new();
        for (id, node) in self.src.ast.expressions().iter() {
            let inner = node.span();
            if span.start() <= inner.start()
                && inner.end() <= span.end()
                && id != lambda
                && let Expression::Assignment { target, value, .. } = node.payload()
            {
                assigned.push(*target);
                if let Expression::Index { index, .. } =
                    self.src.expression(self.ungroup(*target)?)?.payload()
                    && !self.mentions_local(*index)?
                    && !self.mentions_local(*value)?
                {
                    plain_elements.push(*target);
                }
            }
        }
        // 以共享捕获为根的字段链（SPEC-1011）或直接下标（SPEC-1014）赋值：体内的根是不可变的 Shared
        // 根，写入由内核拒绝（前端 L0135 在赋值目标）。目标与它的直接 receiver（`exclusive_places`
        // 一并列出）都放行。
        let mut field_writes = Vec::new();
        for &target in &assigned {
            let element = matches!(
                self.src.expression(self.ungroup(target)?)?.payload(),
                Expression::Index { .. }
            );
            if (!element || plain_elements.contains(&target))
                && self.written_root(target)?.is_some_and(|root| {
                    captures.contains(&(root, Binding::Shared))
                        || captures.contains(&(root, Binding::Mutating))
                })
            {
                field_writes.push(target);
                if let Expression::Member { receiver, .. } = self.src.expression(target)?.payload()
                {
                    field_writes.push(*receiver);
                }
            }
        }
        // 显式 & 让直接引用的 Copyable 名称也建跟踪槽。只放行能在体内重建来源的共享捕获。
        for argument in self.inout_arguments(span)? {
            let root = match self.symbol_of(argument)? {
                Some(symbol) => Some(symbol),
                None => self.written_root(argument)?,
            };
            if let Some(root) = root
                && ((captures.contains(&(root, Binding::Shared))
                    && (self.move_only(root)?.is_some()
                        || (self.symbol_of(argument)? == Some(root)
                            && self.tracked_copyable(root)?.is_some())))
                    || captures.contains(&(root, Binding::Mutating)))
            {
                field_writes.push(argument);
            }
        }
        let exclusive = self.exclusive_places((span.start(), span.end()))?;
        for &place in assigned.iter().chain(&exclusive) {
            if field_writes.contains(&place) {
                continue;
            }
            let allowed = match self.symbol_of(place)? {
                Some(symbol) if self.declared_within(symbol, span)? => true,
                Some(symbol) => {
                    assigned.contains(&place)
                        && (captures.contains(&(symbol, Binding::Mutating))
                            || (captures.contains(&(symbol, Binding::Shared))
                                && (self.move_only(symbol)?.is_some()
                                    || self.tracked_copyable(symbol)?.is_some())))
                }
                // 根在包含它的最内层 lambda 内声明的字段链、直接下标（体内局部、lambda 形参）由体的
                // 投影照普通函数判定（SPEC-1016）。根在外层 lambda 声明、写在嵌套 lambda 中的仍报告
                // 范围外：嵌套 lambda 的体随外层体投影，外层的输入分不出内层的捕获失败。
                None => match self.written_root(place)? {
                    Some(root) => {
                        self.declared_within(root, self.innermost_lambda(place, span)?)?
                    }
                    None => false,
                },
            };
            if !allowed {
                return Err("general: lambda writes outside its body".into());
            }
        }
        Ok(())
    }

    /// 区间 `span` 内包含 `expr` 的最内层 lambda 的区间；没有嵌套 lambda 包含它时为 `span`。
    fn innermost_lambda(&self, expr: ExpressionId, span: SourceSpan) -> Result<SourceSpan, String> {
        let at = self.src.expression(expr)?.span();
        let mut innermost = span;
        for (_, node) in self.src.ast.expressions().iter() {
            let inner = node.span();
            if matches!(node.payload(), Expression::Lambda { .. })
                && innermost.start() <= inner.start()
                && inner.end() <= innermost.end()
                && inner != innermost
                && inner.start() <= at.start()
                && at.end() <= inner.end()
            {
                innermost = inner;
            }
        }
        Ok(innermost)
    }

    /// 表达式内是否提到局部或形参。
    fn mentions_local(&self, expr: ExpressionId) -> Result<bool, String> {
        let span = self.src.expression(expr)?.span();
        for (id, node) in self.src.ast.expressions().iter() {
            let inner = node.span();
            if span.start() <= inner.start()
                && inner.end() <= span.end()
                && matches!(node.payload(), Expression::Name)
                && self.local_name(id)?
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// 区间内带 `&` 的调用实参。
    fn inout_arguments(&self, span: SourceSpan) -> Result<Vec<ExpressionId>, String> {
        let mut arguments = Vec::new();
        for (_, node) in self.src.ast.expressions().iter() {
            let inner = node.span();
            if inner.start() < span.start() || span.end() < inner.end() {
                continue;
            }
            if let Expression::Call {
                arguments: list, ..
            } = node.payload()
            {
                arguments.extend(
                    list.iter()
                        .filter(|argument| {
                            matches!(argument.mode_marker, Some(ParameterModeMarker::Inout(_)))
                        })
                        .map(|argument| argument.value),
                );
            }
        }
        Ok(arguments)
    }

    /// 符号的声明是否在区间内。
    pub(super) fn declared_within(
        &self,
        symbol: UnitSymbolId,
        span: SourceSpan,
    ) -> Result<bool, String> {
        if symbol.source_unit() != self.src.unit {
            return Ok(false);
        }
        let declared = self.src.names.source_units()[self.src.unit.index()]
            .resolution()
            .symbols()
            .iter()
            .find(|s| s.id() == symbol.symbol())
            .ok_or("general: unresolved symbol")?
            .span();
        Ok(span.start() <= declared.start() && declared.end() <= span.end())
    }
}
