//! Copyable 局部（字段级 place 提案 K4）：出现在独占位置（带 `&` 的实参、用户方法的 Inout receiver、
//! 赋值目标及一级字段赋值目标的根，后两者见 K5）的 Copyable 局部与形参建跟踪槽，其余 Copyable 值仍不跟踪。建槽后它的所有用法都按跟踪槽投影；
//! Own 实参与各类移交是复制，由内核按瞬时读取判定（不清空槽，只与已生效的独占借用冲突）。
//! 无法投影的用法（如 lambda 捕获）沿用跟踪槽的范围外处理。
use super::Builder;
use koven_offline_kernel::input::TypeClass;
use lang_frontend::{
    ast::ExpressionId,
    name_resolution::{UnitReferenceTarget, UnitSymbolId},
    parser::{Expression, ParameterModeMarker},
    type_checking::{ParameterMode, UnitCallReceiverOrigin, UnitTypeId},
};

impl Builder<'_> {
    /// 区间内出现在独占位置的表达式：带 `&` 的调用实参、用户方法的 Inout receiver、赋值目标，以及
    /// 字段赋值目标 `r.f = v` 的根 `r`（K5 写入）。
    pub(super) fn exclusive_places(
        &self,
        (start, end): (usize, usize),
    ) -> Result<Vec<ExpressionId>, String> {
        let mut places = Vec::new();
        for (id, node) in self.src.ast.expressions().iter() {
            let span = node.span();
            if span.start() < start || end < span.end() {
                continue;
            }
            if let Expression::Assignment { target, .. } = node.payload() {
                places.push(*target);
                if let Expression::Member { receiver, .. } = self.src.expression(*target)?.payload()
                {
                    places.push(*receiver);
                }
                continue;
            }
            let Expression::Call { arguments, .. } = node.payload() else {
                continue;
            };
            places.extend(
                arguments
                    .iter()
                    .filter(|argument| {
                        matches!(argument.mode_marker, Some(ParameterModeMarker::Inout(_)))
                    })
                    .map(|argument| argument.value),
            );
            if let Some(call) = self.src.typed.call(self.src.id(id))
                && let Some(receiver) = call.receiver()
                && receiver.mode() == ParameterMode::Inout
                && let UnitCallReceiverOrigin::Expression(expr) = receiver.origin()
            {
                places.push(expr.expression());
            }
        }
        Ok(places)
    }

    /// 名称表达式所指的符号。
    pub(super) fn symbol_of(&self, expr: ExpressionId) -> Result<Option<UnitSymbolId>, String> {
        let node = self.src.expression(expr)?;
        if !matches!(node.payload(), Expression::Name) {
            return Ok(None);
        }
        Ok(
            match self.src.names.references_at(self.src.unit, node.span()) {
                [reference] => match reference.target() {
                    UnitReferenceTarget::Symbol(symbol) => Some(*symbol),
                    _ => None,
                },
                _ => None,
            },
        )
    }

    /// 函数区间内出现在独占位置的名称所指的符号（含 lambda 体内）。只取直接是名称的表达式；字段、
    /// 元素等其余形状由原有处理决定。
    pub(super) fn exclusive_names(&self) -> Result<Vec<UnitSymbolId>, String> {
        let mut found = Vec::new();
        for place in self.exclusive_places((self.span.start, self.span.end))? {
            if let Some(symbol) = self.symbol_of(place)?
                && !found.contains(&symbol)
            {
                found.push(symbol);
            }
        }
        Ok(found)
    }

    /// lambda 体不逐项投影（`value`）：体内有独占位置时，只涉及 Copyable 值的可写性与别名错误
    /// （L0134、L0135）会被整体跳过，报告范围外。外层 Copyable 局部在闭包存活期间被写入时，写入
    /// 是赋值目标，局部已建槽，由跟踪值的捕获检查报告范围外。
    pub(super) fn reject_opaque_lambda(&self, lambda: ExpressionId) -> Result<(), String> {
        let span = self.src.expression(lambda)?.span();
        if !self
            .exclusive_places((span.start(), span.end()))?
            .is_empty()
        {
            return Err("general: lambda borrows exclusively".into());
        }
        Ok(())
    }

    /// 出现在独占位置的 Copyable 符号：返回其类型与类别，供建跟踪槽；其余返回 None。
    pub(super) fn tracked_copyable(
        &self,
        symbol: UnitSymbolId,
    ) -> Result<Option<(UnitTypeId, TypeClass)>, String> {
        if !self.exclusive_copyables.contains(&symbol) {
            return Ok(None);
        }
        let ty = self
            .src
            .typed
            .symbol_type(symbol)
            .ok_or("general: unresolved symbol type")?;
        Ok((self.class_of(ty)? == TypeClass::Copyable).then_some((ty, TypeClass::Copyable)))
    }
}
