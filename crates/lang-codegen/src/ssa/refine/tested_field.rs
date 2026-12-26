//! SPEC-1393：判空、`is` 与 `when` 的主体是 MoveOnly 字段或枚举载荷。
//! 判定只读取字段的空标记与 case 标签，字段仍归原所有者。
use lang_frontend::{
    ast::ExpressionId,
    name_resolution::UnitSymbolId,
    ownership_checking::{BorrowBindingStorage, OwnershipBindingKind},
    type_checking::{
        BuiltinType, Copyability, NominalKind, ParameterMode, UnitExpressionId, UnitTypeId,
        UnitTypeKind,
    },
};

use super::RefineInputs;

/// 被判定的字段。`root` 是去掉可空后的枚举类型；其余类型只能判空。
#[derive(Clone, Copy)]
pub(super) struct TestedField {
    pub(super) ty: UnitTypeId,
    pub(super) root: Option<UnitTypeId>,
    pub(super) nullable: bool,
}

impl RefineInputs<'_> {
    pub(super) fn tested_field(&self, operand: ExpressionId) -> Option<TestedField> {
        if !self.is_field_projection(operand) {
            return None;
        }
        let ty = self.concrete_expression_type(UnitExpressionId::new(self.source_unit, operand))?;
        if self.typed.copyability(ty) != Copyability::MoveOnly {
            return None;
        }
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
        Some(TestedField { ty, root, nullable })
    }

    /// `when` 主体按标签分派的字段。字段的借用在主体求值完成时归还，分支可以改写所有者。
    /// 带 String 等值条件的主体要跨条件借用文本，另走 String 主体路径。
    pub(super) fn tested_when_subject(
        &self,
        control: ExpressionId,
        subject: ExpressionId,
    ) -> Option<TestedField> {
        let field = self.tested_field(subject)?;
        let presence_only = || {
            self.nullable_when_descriptor(UnitExpressionId::new(self.source_unit, control))
                .is_some()
        };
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

    /// `borrow val e = h.e`：名字直接持有既有存储的共享借用。
    pub(super) fn lexical_borrow(&self, symbol: UnitSymbolId) -> bool {
        let bindings = self.owned.borrow_results().bindings();
        bindings
            .binary_search_by_key(&symbol, |binding| binding.binding())
            .is_ok_and(|index| bindings[index].storage() == BorrowBindingStorage::BorrowedStorage)
    }

    /// 共享借用形参与 `borrow val` 都以借用槽表示，判空和收窄规则相同。
    pub(super) fn shared_loan_name(&self, symbol: UnitSymbolId) -> bool {
        self.owned.binding_kind(symbol) == Some(OwnershipBindingKind::Shared)
            && self
                .parameters
                .iter()
                .zip(&self.modes)
                .any(|(formal, mode)| *formal == symbol && *mode == ParameterMode::Borrow)
            || self.lexical_borrow(symbol)
    }
}
