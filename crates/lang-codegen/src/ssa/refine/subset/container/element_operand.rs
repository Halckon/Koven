//! SPEC-1333：准入只读运算借用的 MoveOnly 元素；未支持的来源返回 `false`，由入口报不支持。
use lang_frontend::type_checking::UnitExpressionId;

use super::*;
use crate::ssa::refine::{
    BorrowedElement, element_operand::ResultRead, value_equality::ValueEquality,
};

impl Checker<'_, '_> {
    /// `None` 表示操作数不是借用读取的元素，调用方继续按原有规则判断。
    pub(in crate::ssa::refine::subset) fn element_operand(
        &mut self,
        operand: ExpressionId,
    ) -> Option<bool> {
        if let Some(read) = self.inputs.result_read(operand)
            && !read.copied
        {
            return Some(self.result_read(&read));
        }
        let read = self.inputs.element_operand(operand)?;
        let temporary = match read.target {
            UnitLoanTarget::Temporary(owner) => Some(*owner),
            UnitLoanTarget::Place(_) | UnitLoanTarget::This(_) => None,
        };
        let element = read.element;
        let ok = self.element_operand_place(&element, temporary);
        if ok && let Some(owner) = temporary {
            // 提前退出时，建造器先结束元素借用再释放临时容器。
            self.temporary_field_parents.insert(owner);
        }
        self.migrated |= ok;
        Some(ok)
    }

    /// SPEC-1521：借用结果调用照常准入，随后沿普通类或值类的字段借到操作数。
    pub(in crate::ssa::refine::subset) fn result_read(&mut self, read: &ResultRead) -> bool {
        let Some(mut ty) = self.expression_type(read.call) else {
            return false;
        };
        for field in &read.fields {
            if !self.nominal_field(ty, field.field()) {
                return false;
            }
            ty = self.c(field.ty());
        }
        let ok = self.storage_type(ty) && self.result_call(read.call, read.source);
        self.migrated |= ok;
        ok
    }

    /// 名义相等的一侧：借用比较可直接引用已知的具名 owner，其余操作数按通用规则准入。
    pub(in crate::ssa::refine::subset) fn nominal_equality_operand(
        &mut self,
        binary: ExpressionId,
        operand: ExpressionId,
        uses_loans: bool,
    ) -> bool {
        let root = self.ungrouped(operand);
        let named = matches!(
            self.inputs
                .parsed
                .ast()
                .expressions()
                .get(root)
                .map(|node| node.payload()),
            Ok(Expression::Name | Expression::This)
        ) && self.reference(root).is_some_and(|symbol| {
            // `inout` 形参的可空值与枚举没有可供比较的共享视图。
            let inline_inout = self.parameter_mode(symbol) == Some(ParameterMode::Inout)
                && self.symbol_type(symbol).is_some_and(|ty| {
                    matches!(self.kind(ty), Some(UnitTypeKind::Nullable(_)))
                        || self.box_enum_type(ty)
                });
            self.known.contains(&symbol) && !self.callables.contains(&symbol) && !inline_inout
        });
        if uses_loans && let Some(ty) = self.expression_type(operand) {
            if let Some((root, payload)) = self.inputs.rc_value_access(operand) {
                let ok = payload == ty
                    && self.storage_type(payload)
                    && self.rc_operation_on_owner(root).is_some();
                self.migrated |= ok;
                return ok;
            }
            if let Some(ok) = self.shared_field_operand(binary, operand, |_, field| field == ty) {
                return ok;
            }
        }
        (uses_loans && named)
            || self.case_refined_operand(root)
            || self.operand(binary, operand, false)
    }

    /// 已收窄到 enum case 的名字或 `this`：读取的仍是整个枚举值。
    fn case_refined_operand(&mut self, root: ExpressionId) -> bool {
        let Some(ty) = self.expression_type(root) else {
            return false;
        };
        let owner = ValueEquality::storage(self.inputs, ty);
        if owner == ty || !self.plain(root) {
            return false;
        }
        match self
            .inputs
            .parsed
            .ast()
            .expressions()
            .get(root)
            .map(|node| node.payload())
        {
            Ok(Expression::Name) => {
                self.reference(root)
                    .and_then(|symbol| self.symbol_type(symbol))
                    == Some(owner)
                    && self.name(root)
            }
            Ok(Expression::This) => self.this_expression(root),
            _ => false,
        }
    }

    /// `xss[i][j]`、`xss[i].size` 的来源容器本身是 MoveOnly 元素，读取期间只借用外层元素。
    /// 临时外层容器的释放点尚无对应的借用清理，仍按未支持处理。
    pub(in crate::ssa::refine::subset) fn nested_element_container(
        &mut self,
        receiver: ExpressionId,
    ) -> bool {
        let Some(parent) = self.inputs.move_only_element(receiver) else {
            return false;
        };
        let mut root = parent.receiver;
        while let Some(outer) = self.inputs.move_only_element(root.expression()) {
            root = outer.receiver;
        }
        self.inputs.typed.expression_category(root) != Some(ExpressionCategory::Temporary)
            && self.element_operand_place(&parent, None)
    }

    /// 嵌套元素的具名根容器与到达 `receiver` 的下标层数。
    pub(super) fn nested_element_root(
        &self,
        receiver: ExpressionId,
    ) -> Option<(UnitSymbolId, usize)> {
        let mut outer = self.inputs.move_only_element(receiver)?.receiver;
        let mut depth = 1;
        while let Some(parent) = self.inputs.move_only_element(outer.expression()) {
            outer = parent.receiver;
            depth += 1;
        }
        let container = self.expression_type_of(outer)?;
        let root = self.named_container_binding(outer.expression(), container)?;
        Some((root, depth))
    }

    /// SPEC-1523：`g[1].size`、`g[1][0]` 的内层容器是外层的 MoveOnly 元素，只就地借用。
    pub(in crate::ssa::refine::subset) fn nested_container(
        &mut self,
        receiver: ExpressionId,
    ) -> bool {
        self.inputs
            .move_only_element(receiver)
            .is_some_and(|element| self.element_operand_place(&element, None))
    }

    pub(in crate::ssa::refine::subset) fn element_operand_place(
        &mut self,
        element: &BorrowedElement,
        temporary: Option<UnitExpressionId>,
    ) -> bool {
        let Some(container_ty) = self.expression_type_of(element.receiver) else {
            return false;
        };
        let element_ty = self.c(element.element);
        let expected = if element.range {
            self.range_view_element(container_ty)
        } else {
            self.container_element(container_ty)
        };
        if expected != Some(element_ty) {
            return false;
        }
        let receiver = element.receiver.expression();
        let root = self.ungrouped(receiver);
        let index = element.index.expression();
        let place = if element.range {
            self.named_container_owner(receiver, container_ty, true)
                .is_some()
        } else if self
            .named_container_binding(receiver, container_ty)
            .is_some()
            || self.narrowed_container(receiver, container_ty)
        {
            true
        } else if let Some(parent) = self.inputs.move_only_element(receiver) {
            // `xss[i][j]`：外层元素本身也只借用。
            self.element_operand_place(&parent, temporary)
        } else if let Some((rc_root, payload)) = self.inputs.rc_value_access(receiver) {
            payload == container_ty
                && self.storage_type(payload)
                && self.rc_operation_on_owner(rc_root).is_some()
        } else if self
            .inputs
            .typed
            .aggregate_projection(self.id(root))
            .is_some()
        {
            self.stable_index_field_type(receiver) == Some(container_ty)
                || self.shared_field_read_type(receiver, temporary) == Some(container_ty)
        } else {
            self.inputs.typed.expression_category(element.receiver)
                == Some(ExpressionCategory::Temporary)
                && self.expression(receiver)
        };
        place && self.is_int_index(index) && self.expression(index)
    }
}
