//! 循环体内借用局部的来源范围（Guide v0.94 R-loop，SPEC-1021）。
use super::{Checker, OwnershipCheckingError, State};
use crate::{
    ast::ExpressionId,
    ownership_checking::borrow_result::origin_expression,
    type_checking::{IterationProvider, UnitSequentialIterationBinding},
};

impl Checker<'_> {
    /// 循环体内借用局部的来源是否在首批范围内。来源不是循环 binding 时由通用规则判定；是循环
    /// binding 时只接受顺序容器的单名称 element binding 本身（新借用是本轮 element 借用的子借用），
    /// Map 解构、value class 解构分量、element 的投影与其他 provider 的 binding 仍不支持。
    /// 来源经借用局部链按其已证明的来源归一。
    pub(super) fn loop_borrow_source_supported(
        &self,
        initializer: ExpressionId,
        state: &State,
    ) -> Result<bool, OwnershipCheckingError> {
        let Some(actual) = origin_expression(self.parsed, initializer, |call| {
            self.borrowed_call_source(call)
        })?
        else {
            // 来源不可证明的形状由后续来源检查报告。
            return Ok(true);
        };
        let Some(place) = self.place(actual)? else {
            return Ok(true);
        };
        let place = self.canonical_borrow_place(&place, state);
        let root = place.root();
        if let Some(row) = self
            .typed
            .sequential_iterations()
            .iter()
            .find(|row| row.binding().symbols().any(|symbol| symbol == root))
        {
            return Ok(matches!(row.provider(), IterationProvider::Sequential(_))
                && matches!(row.binding(), UnitSequentialIterationBinding::Name(symbol) if *symbol == root)
                && place.is_root());
        }
        Ok(!self
            .typed
            .map_iterations()
            .iter()
            .any(|row| row.bindings().contains(&root)))
    }
}
