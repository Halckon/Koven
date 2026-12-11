//! Copyable 局部（字段级 place 提案 K4）：出现在独占位置（带 `&` 的实参、用户方法的 Inout receiver）
//! 的 Copyable 局部与形参建跟踪槽，其余 Copyable 值仍不跟踪。建槽后它的所有用法都按跟踪槽投影；
//! Own 实参与各类移交是复制，由内核按瞬时读取判定（不清空槽，只与已生效的独占借用冲突）。
//! 无法投影的用法（如 lambda 捕获）沿用跟踪槽的范围外处理。
use super::Builder;
use koven_offline_kernel::input::TypeClass;
use lang_frontend::{
    name_resolution::{UnitReferenceTarget, UnitSymbolId},
    parser::{Expression, ParameterModeMarker},
    type_checking::{ParameterMode, UnitCallReceiverOrigin, UnitTypeId},
};

impl Builder<'_> {
    /// 函数区间内出现在独占位置的名称所指的符号（含 lambda 体内）：带 `&` 的调用实参与用户方法的
    /// Inout receiver。只取直接是名称的表达式；字段、元素等其余形状由原有处理决定。
    pub(super) fn exclusive_names(&self) -> Result<Vec<UnitSymbolId>, String> {
        let mut found = Vec::new();
        for (id, node) in self.src.ast.expressions().iter() {
            let span = node.span();
            if span.start() < self.span.start || self.span.end < span.end() {
                continue;
            }
            let Expression::Call { arguments, .. } = node.payload() else {
                continue;
            };
            let mut places: Vec<_> = arguments
                .iter()
                .filter(|argument| {
                    matches!(argument.mode_marker, Some(ParameterModeMarker::Inout(_)))
                })
                .map(|argument| argument.value)
                .collect();
            if let Some(call) = self.src.typed.call(self.src.id(id))
                && let Some(receiver) = call.receiver()
                && receiver.mode() == ParameterMode::Inout
                && let UnitCallReceiverOrigin::Expression(expr) = receiver.origin()
            {
                places.push(expr.expression());
            }
            for place in places {
                let node = self.src.expression(place)?;
                if !matches!(node.payload(), Expression::Name) {
                    continue;
                }
                if let [reference] = self.src.names.references_at(self.src.unit, node.span())
                    && let UnitReferenceTarget::Symbol(symbol) = reference.target()
                    && !found.contains(symbol)
                {
                    found.push(*symbol);
                }
            }
        }
        Ok(found)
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
