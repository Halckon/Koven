//! 顺序容器元素的可复制字段读取（SPEC-1375）：`xs[i].id`、`this.items[i].child.id`。
//!
//! place 模型不表示下标之后的字段，因此这里以整个元素作保守的访问范围：地址只求值一次，
//! 冲突按元素读取检查，字段值在成员表达式处复制完成，不留下借用。
use crate::{ast::ExpressionId, source::Span, type_checking::Copyability};

use super::{AccessKind, Checker, Flows, OwnershipCheckingError, State, UnitSymbolId};

/// 已通过检查的元素字段读取：元素地址表达式与容器的根绑定。
#[derive(Clone, Copy)]
pub(super) struct ElementFieldRead {
    pub(super) element: ExpressionId,
    pub(super) root: UnitSymbolId,
}

impl Checker<'_> {
    /// `expression` 是从具名容器元素出发、叶子可复制的字段链时，返回元素下标表达式。
    /// MoveOnly 叶子需要元素字段借用，仍按 `IndexPlace` 暂缓。
    pub(super) fn element_copy_field(
        &self,
        expression: ExpressionId,
    ) -> Result<Option<ExpressionId>, OwnershipCheckingError> {
        if self
            .typed
            .expression_type(self.unit_expression(expression))
            .is_none_or(|ty| self.typed.copyability(ty) != Copyability::Copyable)
        {
            return Ok(None);
        }
        self.projected_element(expression)
    }

    /// 只有地址正常求值且没有访问冲突时才登记读取；否则保留原有诊断或暂缓。
    // 独立且不内联：表达式遍历逐层递归，分支内的临时值会累加到每层栈帧。
    #[inline(never)]
    pub(super) fn check_element_copy_field(
        &mut self,
        member: ExpressionId,
        element: ExpressionId,
        span: Span,
        state: State,
    ) -> Result<Flows, OwnershipCheckingError> {
        let Some(address) = self.qualified_element_address(element)? else {
            return Ok(Flows::next(state));
        };
        let diagnostic_count = self.diagnostics.len();
        let mut flows = self.evaluate_element_address(address, state)?;
        if self.diagnostics.len() == diagnostic_count
            && let Some(state) = flows.next.as_mut()
            && let Some(place) = self.place(element)?
            && self.access_place(&place, AccessKind::Read, span, None, state)?
        {
            self.element_field_reads.insert(
                self.unit_expression(member),
                ElementFieldRead {
                    element,
                    root: place.root(),
                },
            );
        }
        Ok(flows)
    }
}
