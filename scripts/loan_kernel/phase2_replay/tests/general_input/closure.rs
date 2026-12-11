//! 闭包捕获 L1（闭包捕获提案 §3）：lambda 直接作 Borrow 实参时，每个捕获在 lambda 的实参位置投影为
//! 本次调用的操作数（共享捕获为根上的 Shared 实参，mutating 捕获为 Inout 实参），调用返回后不保留；
//! move lambda 在形成处对 Copyable 捕获读取、对移动专属捕获移出。lambda 体不投影到外层的 Input，
//! 只检查体内对捕获的使用都落在已证明的只读位置，其余写法报告范围外（前端 L0133/L0134/L0135）。
use super::{Builder, Val};
use koven_offline_kernel::input::{Argument, Mode, Op, Parameter, Root, TypeClass};
use lang_frontend::{
    ast::ExpressionId,
    name_resolution::UnitSymbolId,
    parser::Expression,
    type_checking::{ParameterMode, UnitCallReceiverOrigin},
};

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
        &self,
        expr: ExpressionId,
        parameters: &mut Vec<Parameter>,
        arguments: &mut Vec<Argument>,
    ) -> Result<bool, String> {
        let Expression::Lambda { move_span, .. } = self.src.expression(expr)?.payload() else {
            return Ok(false);
        };
        if move_span.is_some() {
            return Ok(false);
        }
        let captures = self.captures(expr)?;
        if captures.is_empty() {
            return Ok(false);
        }
        self.check_lambda_body(expr, &captures)?;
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
                // 只读，体内的移出与独占使用已由体内检查报告范围外，调用期间没有可冲突的访问。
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
                receiver,
            });
        }
        Ok(true)
    }

    /// move lambda 的形成（Guide 07 Move Closure）：Copyable 捕获复制快照（读取），移动专属捕获从
    /// 源移出；源为借用形参或借用局部时前端报 L0138，报告范围外。闭包值没有 loan。
    pub(super) fn form_move_lambda(&mut self, expr: ExpressionId) -> Result<(), String> {
        let captures = self.captures(expr)?;
        if captures.iter().any(|capture| capture.exclusive) {
            return Err("general: move lambda writes a captured place".into());
        }
        self.check_lambda_body(expr, &captures)?;
        for capture in captures {
            match capture.value {
                Val::Place(local, at)
                    if self.types[self.locals[local].ty] == TypeClass::Copyable =>
                {
                    self.read(local, at);
                }
                Val::Place(local, at) => self.push(Op::Move(local), at),
                _ => return Err("general: move lambda captures a borrowed value".into()),
            }
        }
        Ok(())
    }

    /// 捕获集合（Guide 07 Capture 身份）：体内解析到外层跟踪槽、借用形参或借用局部的名称，按符号
    /// 去重，取首次引用。体内直接赋值的捕获为 mutating；只接受本函数 Copyable 可变局部（前端对
    /// `inout` 形参报 L0135，移动专属捕获的写入另有存储条件），其余赋值目标报告范围外。
    fn captures(&self, lambda: ExpressionId) -> Result<Vec<Capture>, String> {
        let span = self.src.expression(lambda)?.span();
        let mut captures: Vec<Capture> = Vec::new();
        let mut targets = Vec::new();
        // 首次引用按源码区间取，与前端的捕获候选排序一致（只影响主区间）。
        let mut nodes: Vec<_> = self.src.ast.expressions().iter().collect();
        nodes.sort_by_key(|(_, node)| (node.span().start(), node.span().end()));
        for (id, node) in nodes {
            let inner = node.span();
            if inner.start() < span.start() || span.end() < inner.end() || id == lambda {
                continue;
            }
            match node.payload() {
                Expression::Lambda { .. } => {
                    return Err("general: nested lambda in a lambda".into());
                }
                Expression::This => return Err("general: lambda captures this".into()),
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
                // 体内自己的局部的赋值由体内检查处理；字段、下标等目标报告范围外。
                if matches!(self.src.expression(target)?.payload(), Expression::Name) {
                    continue;
                }
                return Err("general: lambda writes a captured place".into());
            };
            let Val::Place(local, _) = capture.value else {
                return Err("general: lambda writes a captured place".into());
            };
            let slot = &self.locals[local];
            if !slot.mutable
                || slot.root != Root::Owned
                || self.types[slot.ty] != TypeClass::Copyable
            {
                return Err("general: lambda writes a captured place".into());
            }
            capture.exclusive = true;
        }
        Ok(captures)
    }

    /// 体内对捕获的使用都要落在已证明的位置，否则前端的 L0133（移出捕获）、L0134/L0135（对共享捕获的
    /// 独占使用）会被静默跳过：
    /// - 独占位置只允许 mutating 捕获自身的直接赋值目标；
    /// - 移动专属捕获只能作一般调用的 Borrow 实参或 Borrow receiver、Copyable 字段读取的 receiver，
    ///   或作 Borrow 实参的字段的 receiver；
    /// - 体内自己的移动专属值与借用调用沿用原有的范围外处理。
    fn check_lambda_body(&self, lambda: ExpressionId, captures: &[Capture]) -> Result<(), String> {
        let span = self.src.expression(lambda)?.span();
        self.reject_hidden_borrow_calls(lambda)?;
        let captured = |symbol: Option<UnitSymbolId>| {
            captures
                .iter()
                .find(|capture| Some(capture.symbol) == symbol)
        };
        for place in self.exclusive_places((span.start(), span.end()))? {
            let symbol = self.symbol_of(place)?;
            let assigned = self.src.ast.expressions().iter().any(|(_, node)| {
                matches!(node.payload(), Expression::Assignment { target, .. } if *target == place)
            });
            if !(assigned && captured(symbol).is_some_and(|capture| capture.exclusive)) {
                return Err("general: lambda borrows exclusively".into());
            }
        }
        let borrowed = self.borrow_positions(span)?;
        for (id, node) in self.src.ast.expressions().iter() {
            let inner = node.span();
            if inner.start() < span.start()
                || span.end() < inner.end()
                || !matches!(node.payload(), Expression::Name)
            {
                continue;
            }
            let symbol = self.symbol_of(id)?;
            let Some(symbol) = symbol else { continue };
            let Some(capture) = captured(Some(symbol)) else {
                if self.move_only(symbol)?.is_some() {
                    return Err("general: lambda owns move-only values".into());
                }
                continue;
            };
            let copyable = match capture.value {
                Val::Place(local, _) => self.types[self.locals[local].ty] == TypeClass::Copyable,
                _ => false,
            };
            if !copyable && !borrowed.contains(&id) && !self.read_member_receiver(id, &borrowed)? {
                return Err("general: lambda uses a captured value outside a proven read".into());
            }
            // Copyable 捕获作方法 receiver 时只接受已证明的 Borrow receiver：内建操作的 Inout receiver
            // 不在 `exclusive_places` 中，不能依赖它们恰好都是移动专属类型。
            if copyable && self.method_receiver(id)? && !borrowed.contains(&id) {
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
    fn borrow_positions(
        &self,
        span: lang_frontend::source::Span,
    ) -> Result<Vec<ExpressionId>, String> {
        let mut found = Vec::new();
        for (id, node) in self.src.ast.expressions().iter() {
            let inner = node.span();
            if inner.start() < span.start() || span.end() < inner.end() {
                continue;
            }
            let Expression::Call { arguments, .. } = node.payload() else {
                continue;
            };
            let Some(call) = self.src.typed.call(self.src.id(id)) else {
                continue;
            };
            if let Some(receiver) = call.receiver()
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
                if binding.mode() == ParameterMode::Borrow && syntax.mode_marker.is_none() {
                    found.push(syntax.value);
                }
            }
        }
        Ok(found)
    }

    /// 名称是否为字段读取的 receiver：字段是 Copyable（读取即复制），或字段本身作 Borrow 实参。
    /// 方法调用的 callee 不算。
    fn read_member_receiver(
        &self,
        name: ExpressionId,
        borrowed: &[ExpressionId],
    ) -> Result<bool, String> {
        for (id, node) in self.src.ast.expressions().iter() {
            let Expression::Member { receiver, .. } = node.payload() else {
                continue;
            };
            if *receiver != name {
                continue;
            }
            let callee = self.src.ast.expressions().iter().any(|(_, node)| {
                matches!(node.payload(), Expression::Call { callee, .. } if *callee == id)
            });
            if callee {
                return Ok(false);
            }
            if borrowed.contains(&id) {
                return Ok(true);
            }
            let copyable = self
                .src
                .typed
                .expression_type(self.src.id(id))
                .is_some_and(|ty| {
                    self.src.typed.copyability(ty)
                        == lang_frontend::type_checking::Copyability::Copyable
                });
            return Ok(copyable);
        }
        Ok(false)
    }
}
