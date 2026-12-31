//! SPEC-1393：判空、`is` 与 `when` 的主体是 MoveOnly 字段或枚举载荷。
//! 判定只读取字段的空标记与 case 标签，字段仍归原所有者。
use lang_frontend::{
    ast::ExpressionId,
    name_resolution::UnitSymbolId,
    parser::Expression,
    type_checking::{
        BuiltinType, Copyability, NominalKind, UnitExpressionId, UnitTypeId, UnitTypeKind,
    },
};

use super::RefineInputs;

/// 被判定的字段。`root` 是去掉可空后的枚举类型；其余类型只能判空。
#[derive(Clone, Copy)]
pub(super) struct TestedField {
    pub(super) ty: UnitTypeId,
    /// 去掉可空后的类型。
    pub(super) value: UnitTypeId,
    pub(super) root: Option<UnitTypeId>,
    pub(super) nullable: bool,
}

impl RefineInputs<'_> {
    /// 被判定的 MoveOnly 字段；Copyable 字段通常按值复制后判定。
    pub(super) fn tested_field(&self, operand: ExpressionId) -> Option<TestedField> {
        self.tested_place(operand)
            .filter(|field| self.typed.copyability(field.ty) == Copyability::MoveOnly)
    }

    /// `is` / `!is` 的字段操作数。Copyable 可空枚举的空值也要参与判定，不走普通枚举路径。
    pub(super) fn tested_case_operand(&self, operand: ExpressionId) -> Option<TestedField> {
        self.tested_place(operand).filter(|field| {
            field.nullable && field.root.is_some()
                || self.typed.copyability(field.ty) == Copyability::MoveOnly
        })
    }

    /// `p == null` 的 `p` 是 MoveOnly 可空绑定，且没有非空证明：被直接传入的闭包改写的 `var`
    /// 不会收窄，比较只读取空标记。
    pub(super) fn unproven_null_root(
        &self,
        comparison: ExpressionId,
        operand: ExpressionId,
    ) -> Option<UnitSymbolId> {
        let id = |expression| UnitExpressionId::new(self.source_unit, expression);
        let root =
            crate::ssa::borrow_result_support::ungroup(self.parsed, operand, self.span).ok()?;
        let node = self.parsed.ast().expressions().get(root).ok()?;
        let ty = self.concrete_expression_type(id(root))?;
        let span = node.span();
        (matches!(node.payload(), Expression::Name)
            && self.typed.null_comparison(id(comparison)).is_none()
            // 隐式 `this` 的字段按字段判空。
            && self.typed.aggregate_projection(id(root)).is_none()
            && matches!(self.typed.types().get(ty), Some(UnitTypeKind::Nullable(_)))
            && self.typed.copyability(ty) == Copyability::MoveOnly)
            .then(|| self.references.get(&(span.start(), span.end())).copied())
            .flatten()
    }

    pub(super) fn rc_value_access(
        &self,
        operand: ExpressionId,
    ) -> Option<(ExpressionId, UnitTypeId)> {
        let root =
            crate::ssa::borrow_result_support::ungroup(self.parsed, operand, self.span).ok()?;
        let descriptor = self
            .typed
            .rc_operation(UnitExpressionId::new(self.source_unit, root))
            .filter(|descriptor| {
                descriptor.kind() == lang_frontend::type_checking::RcOperationKind::Value
            })?;
        let payload = self.concrete(descriptor.payload_type())?;
        Some((root, payload))
    }

    fn tested_place(&self, operand: ExpressionId) -> Option<TestedField> {
        let ty = self.concrete_expression_type(UnitExpressionId::new(self.source_unit, operand))?;
        let copied_element =
            self.typed.copyability(ty) == Copyability::Copyable && self.is_element(operand);
        let box_value = self.box_value_access(operand).is_some();
        let rc_value = self.rc_value_access(operand).is_some();
        if !self.is_field_projection(operand) && !copied_element && !box_value && !rc_value {
            return None;
        }
        self.tested_type(ty)
    }

    fn tested_type(&self, ty: UnitTypeId) -> Option<TestedField> {
        let types = self.typed.types();
        let (value, nullable) = match types.get(ty)? {
            UnitTypeKind::Nullable(inner) => (*inner, true),
            _ => (ty, false),
        };
        let root = match types.get(value)? {
            UnitTypeKind::Nominal { declaration, .. } => self
                .typed
                .signatures()
                .declaration(*declaration)?
                .nominal()
                .is_some_and(|nominal| nominal.kind() == NominalKind::EnumClass)
                .then_some(value),
            _ => None,
        };
        Some(TestedField {
            ty,
            value,
            root,
            nullable,
        })
    }

    /// 容器元素 `xs[i]`。Copyable 元素与 Copyable 字段一样先复制再判定（SPEC-1523）。
    fn is_element(&self, operand: ExpressionId) -> bool {
        crate::ssa::borrow_result_support::ungroup(self.parsed, operand, self.span).is_ok_and(
            |root| {
                self.typed
                    .element_place(UnitExpressionId::new(self.source_unit, root))
                    .is_some()
            },
        )
    }

    /// `when` 主体按标签分派的字段。字段的借用在主体求值完成时归还，分支可以改写所有者。
    /// 带 String 等值条件的主体要跨条件借用文本，另走 String 主体路径。
    pub(super) fn tested_when_subject(
        &self,
        control: ExpressionId,
        subject: ExpressionId,
    ) -> Option<TestedField> {
        let presence_only = || {
            self.nullable_when_descriptor(UnitExpressionId::new(self.source_unit, control))
                .is_some()
        };
        let field = self.tested_place(subject).or_else(|| {
            // MoveOnly 可空元素只读空标记；元素始终留在容器里（SPEC-1523）。
            let element = self.concrete(self.move_only_element(subject)?.element)?;
            let field = self.tested_type(element)?;
            (field.nullable && presence_only()).then_some(field)
        })?;
        // Copyable 字段只有 `null` / `else` 两支时才只读标记，其余条件比较复制出的值。
        if self.typed.copyability(field.ty) != Copyability::MoveOnly {
            return (field.nullable && presence_only()).then_some(field);
        }
        (field.root.is_some()
            || field.nullable && (!self.is_nullable_string(field.ty) || presence_only()))
        .then_some(field)
    }

    /// `when (h.name)`：主体是 String 或 `String?` 字段，条件比较期间持续借用。
    pub(super) fn string_field_subject(&self, subject: ExpressionId) -> Option<UnitTypeId> {
        let field = self.tested_field(subject)?;
        (self.is_nullable_string(field.ty)
            || self.typed.types().get(field.ty)
                == Some(&UnitTypeKind::Builtin(BuiltinType::String)))
        .then_some(field.ty)
    }
}
