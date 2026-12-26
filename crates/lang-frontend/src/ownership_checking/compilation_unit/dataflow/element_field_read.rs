//! 顺序容器元素的字段读取：Copyable 叶子按值复制，String 只读操作借用整个元素。
//!
//! place 模型不表示下标之后的字段，因此这里以整个元素作保守的访问范围：地址只求值一次，
//! 复制在成员表达式处完成，共享借用则持续到对应的调用或运算结束。
use crate::{
    ast::ExpressionId,
    source::Span,
    type_checking::{BuiltinType, Copyability},
};

use super::{
    AccessKind, Checker, Flows, OwnershipCheckingError, State, UnitOwnershipPlace, UnitSymbolId,
};

/// 已通过检查的元素字段读取：元素地址表达式与容器的根绑定。
#[derive(Clone, Copy)]
pub(super) struct ElementFieldRead {
    pub(super) element: ExpressionId,
    pub(super) root: UnitSymbolId,
}

impl Checker<'_> {
    /// 只用于已选择共享借用的 String 操作。保留 typed 字段路径，以整个元素检查冲突，
    /// 不把元素后的字段加入通用 place，也不授予移动、写入或借用返回能力。
    pub(super) fn string_field_element(
        &self,
        operand: ExpressionId,
    ) -> Result<Option<ExpressionId>, OwnershipCheckingError> {
        let Some(string) = self.typed.types().builtin(BuiltinType::String) else {
            return Ok(None);
        };
        if self.typed.expression_type(self.unit_expression(operand)) != Some(string) {
            return Ok(None);
        }
        self.projected_element(operand)
    }

    /// 只在共享操作数求值成功后登记活跃性所需的元素身份；调用者仍须校验访问权限。
    pub(super) fn receiver_read_place(
        &mut self,
        operand: ExpressionId,
        shared: bool,
    ) -> Result<Option<UnitOwnershipPlace>, OwnershipCheckingError> {
        if shared
            && let Some(element) = self.string_field_element(operand)?
            && let Some(place) = self.place(element)?
        {
            let field = self.unit_expression(self.element_read_root(operand)?);
            self.element_field_reads.insert(
                field,
                ElementFieldRead {
                    element,
                    root: place.root(),
                },
            );
            return Ok(Some(place));
        }
        self.loan_place(operand)
    }

    /// `expression` 是从具名容器元素出发、叶子可复制的字段链时，返回元素下标表达式。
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

    /// 析构规划复用求值时已登记的来源，不重新判断成员表达式能否借用。
    pub(super) fn element_read_source(
        &self,
        operand: ExpressionId,
    ) -> Result<ExpressionId, OwnershipCheckingError> {
        let field = self.unit_expression(self.element_read_root(operand)?);
        Ok(self
            .element_field_reads
            .get(&field)
            .map_or(operand, |read| read.element))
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
