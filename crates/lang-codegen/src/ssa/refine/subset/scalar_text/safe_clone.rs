//! Admission for `receiver?.clone()` over `String` and `String?` receivers.
use super::*;

impl Checker<'_, '_> {
    /// 非空接收者沿用普通 `clone()`；可空接收者可以是借用形参、就地借用的
    /// `owner.field`，或一次求值的自有临时值。
    pub(super) fn safe_string_clone(
        &mut self,
        expression: ExpressionId,
        receiver: ExpressionId,
        receiver_ty: UnitTypeId,
        result_ty: UnitTypeId,
    ) -> bool {
        let Some(UnitTypeKind::Nullable(inner)) = self.kind(result_ty) else {
            return false;
        };
        let inner = self.c(*inner);
        if !self.string(inner) {
            return false;
        }
        let non_null = receiver_ty == inner;
        if !non_null && receiver_ty != result_ty {
            return false;
        }
        self.note_nullable(receiver_ty);
        self.note_nullable(result_ty);
        if non_null {
            return self.string_clone_receiver(expression, receiver, receiver_ty);
        }
        let root = self.ungrouped(receiver);
        if matches!(
            self.inputs
                .parsed
                .ast()
                .expressions()
                .get(root)
                .map(|node| node.payload()),
            Ok(Expression::Name)
        ) && let Some(symbol) = self.reference(root)
            && self.parameter_mode(symbol) == Some(ParameterMode::Borrow)
        {
            let ok = self.known.contains(&symbol) && self.inputs.is_nullable_string(receiver_ty);
            self.migrated |= ok;
            return ok;
        }
        // `mk().s?.clone()`：父临时对象保留到复制完成后析构。
        let parent = self.temporary_operand_parent(receiver);
        let field = self.inputs.is_nullable_string(receiver_ty)
            && self.shared_field_read_type(receiver, parent) == Some(receiver_ty);
        if let Some(parent) = parent.filter(|_| field) {
            self.temporary_field_parents.insert(parent);
        }
        // 容器元素是借出的位置，不能当作自有临时值判空后释放。
        let element = matches!(
            self.inputs
                .parsed
                .ast()
                .expressions()
                .get(root)
                .map(|node| node.payload()),
            Ok(Expression::Index { .. })
        );
        let ok = field
            || if element {
                self.borrowed_container_element(expression, receiver, receiver_ty)
            } else {
                self.expression(receiver)
            };
        self.migrated |= ok;
        ok
    }
}
