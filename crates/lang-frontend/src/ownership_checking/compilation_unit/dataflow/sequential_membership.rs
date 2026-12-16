//! SPEC-0973：顺序容器 `element in c` 由类型阶段登记为对可信比较函数的普通调用；
//! 所有权按同一调用合同检查，左右操作数即按源码顺序的两个实参。
use super::{Checker, ExpressionId};
use crate::parser::CallArgument;

impl Checker<'_> {
    /// 二元 `in`/`!in` 节点携带调用描述符时，返回按源码顺序 `[left, right]` 的实参。
    pub(super) fn sequential_membership_arguments(
        &self,
        id: ExpressionId,
    ) -> Option<Vec<CallArgument>> {
        self.typed
            .call(self.unit_expression(id))?
            .source_arguments(self.parsed)
    }
}
