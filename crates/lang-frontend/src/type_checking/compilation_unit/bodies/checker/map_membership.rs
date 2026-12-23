//! SPEC-0857 Map 中缀成员判定 `key in map` / `key !in map` 的类型检查。
use super::{BodyChecker, ExpressionCheck, UnitExpressionId};
use crate::{
    ast::ExpressionId,
    diagnostic::codes,
    name_resolution::{Namespace, SourceUnitId, SymbolKind, UnitReferenceTarget, UnitSymbolId},
    parser::{BinaryOperator, Expression, WhenCondition},
    type_checking::{
        BuiltinType, CompilationUnitTypeError, Copyability, TypeCheckingError,
        UnitMapWhenMembershipDescriptor, UnitTypeId, UnitTypeKind, UnitWhenSelector,
    },
};

impl BodyChecker<'_> {
    /// 右操作数是 Map 时检查键类型并登记 contains 描述符；顺序容器交给 SPEC-0973 的检查；
    /// 否则返回 `None`，交回普通的二元运算检查。
    pub(super) fn check_map_membership(
        &mut self,
        source: SourceUnitId,
        expression: ExpressionId,
        operator: BinaryOperator,
        (left, left_result): (ExpressionId, ExpressionCheck),
        (right, right_result): (ExpressionId, ExpressionCheck),
    ) -> Result<Option<ExpressionCheck>, CompilationUnitTypeError> {
        if !matches!(operator, BinaryOperator::In | BinaryOperator::NotIn) {
            return Ok(None);
        }
        let Some((_, key_type, _)) = self.map_parts(right_result.ty) else {
            return self.check_sequential_membership(
                source,
                expression,
                (left, left_result),
                (right, right_result),
            );
        };
        self.check_map_membership_key(source, left, left_result.ty, key_type)?;
        use super::super::map::{UnitMapContainsDescriptor, UnitMapContainsForm};
        self.parts
            .map_descriptors
            .contains_calls
            .push(UnitMapContainsDescriptor::new(
                UnitExpressionId::new(source, expression),
                UnitExpressionId::new(source, right),
                UnitExpressionId::new(source, left),
                key_type,
                UnitMapContainsForm::Infix {
                    negated: operator == BinaryOperator::NotIn,
                },
            ));
        Ok(Some(ExpressionCheck {
            ty: self.builtin(BuiltinType::Boolean),
            falls_through: left_result.falls_through && right_result.falls_through,
        }))
    }

    fn check_map_membership_key(
        &mut self,
        source: SourceUnitId,
        key: ExpressionId,
        actual: UnitTypeId,
        expected: UnitTypeId,
    ) -> Result<bool, CompilationUnitTypeError> {
        if !self.is_error(actual)
            && !self.is_error(expected)
            && !self.is_deferred(expected)
            && !self.assignable(actual, expected)
        {
            let key_span = self
                .file(source)
                .ast()
                .expressions()
                .get(key)
                .map_err(TypeCheckingError::from)?
                .span();
            self.emit(
                codes::TYPE_MISMATCH,
                "expression type does not match the expected type",
                key_span,
            )?;
            return Ok(false);
        }
        Ok(true)
    }

    pub(super) fn check_map_when_membership(
        &mut self,
        source: SourceUnitId,
        selector: Option<UnitWhenSelector>,
        (subject, subject_type): (ExpressionId, UnitTypeId),
        (receiver, rhs): (ExpressionId, ExpressionCheck),
        negated: bool,
    ) -> Result<bool, CompilationUnitTypeError> {
        let Some((_, key_type, _)) = self.map_parts(rhs.ty) else {
            return Ok(true);
        };
        if !rhs.falls_through {
            return Ok(true);
        }
        let valid = self.check_map_membership_key(source, subject, subject_type, key_type)?;
        let borrowed_formals = selector.and_then(|selector| {
            self.shared_string_map_when_formals(
                source, selector, subject, receiver, key_type, rhs.ty,
            )
        });
        if valid
            && let Some(selector) = selector
            && self.body_path_reachable
            && subject_type == key_type
            // L1 authenticates only the concrete root Int? key. Other
            // nullable Hashable contracts remain outside this selector slice.
            && match self.signatures.types().get(key_type) {
                Some(UnitTypeKind::Nullable(inner)) => self.is_builtin(*inner, BuiltinType::Int),
                _ => true,
            }
            && (self.copyability_of(key_type) == Copyability::Copyable
                || borrowed_formals.is_some())
            && self.is_hashable_type(key_type)
            && super::type_graph::ConcreteTypes::default()
                .is_concrete(self.signatures.types(), rhs.ty)?
        {
            self.parts.map_descriptors.when_memberships.insert(
                selector,
                UnitMapWhenMembershipDescriptor {
                    selector,
                    subject: UnitExpressionId::new(source, subject),
                    receiver: UnitExpressionId::new(source, receiver),
                    key_type,
                    map_type: rhs.ty,
                    negated,
                    borrowed_formals,
                },
            );
        }
        Ok(valid)
    }

    // Only a single Contains selector on plain incoming Borrow function names,
    // followed by else. Do not admit owners, captures, computed keys or receivers.
    fn shared_string_map_when_formals(
        &self,
        source: SourceUnitId,
        selector: UnitWhenSelector,
        subject: ExpressionId,
        receiver: ExpressionId,
        key_type: UnitTypeId,
        map_type: UnitTypeId,
    ) -> Option<(UnitSymbolId, UnitSymbolId)> {
        if !self.is_builtin(key_type, BuiltinType::String)
            || selector.entry() != 0
            || selector.alternative() != 0
            || selector.control().source_unit() != source
        {
            return None;
        }
        let ast = self.file(source).ast();
        let control = ast
            .expressions()
            .get(selector.control().expression())
            .ok()?;
        let Expression::When {
            subject: Some(actual),
            entries,
            ..
        } = control.payload()
        else {
            return None;
        };
        let [first, otherwise] = entries.as_slice() else {
            return None;
        };
        if *actual != subject
            || first.else_span.is_some()
            || otherwise.else_span.is_none()
            || !otherwise.conditions.is_empty()
            || !matches!(first.conditions.as_slice(), [WhenCondition::Contains { expression, .. }] if *expression == receiver)
        {
            return None;
        }
        let formal = |id, expected| {
            let node = ast.expressions().get(id).ok()?;
            if !matches!(node.payload(), Expression::Name) {
                return None;
            }
            let UnitReferenceTarget::Symbol(symbol) =
                self.reference(source, node.span(), Namespace::Value)?
            else {
                return None;
            };
            let symbol = *symbol;
            let kind = self.names.source_units()[symbol.source_unit().index()]
                .resolution()
                .symbols()
                .get(symbol.symbol().index())?
                .kind();
            (symbol.source_unit() == source
                && kind == SymbolKind::ValueParameter
                && self.shared_map_when_formals.contains(&symbol)
                && self.signatures.symbol_type(symbol) == Some(expected))
            .then_some(symbol)
        };
        Some((formal(subject, key_type)?, formal(receiver, map_type)?))
    }
}
