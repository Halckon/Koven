//! SPEC-0973 顺序容器包含性 `element in c` / `element !in c`（Guide 12，v0.92）的类型检查。
//!
//! 右操作数为 `Array`/`List`/`MutableList`/`View` 时，绑定可信标准源中按 receiver 声明的非扩展顶层
//! 比较函数 `containsElement(source, element)`，登记为普通调用：实参按源码顺序 `[left, right]`
//! 求值并映射到 `(element, source)` 槽位，所以先左后右；`!in` 的取反由后端按运算符完成。
//! 绑定不经过名字解析，不受 import 与用户同名声明影响。
use super::super::{
    UnitCallArgumentDescriptor, UnitCallDescriptor, UnitCallTarget, UnitCallableInstanceKey,
    UnitSequentialWhenMembershipDescriptor, UnitWhenSelector,
};
use super::{BodyChecker, ExpressionCheck, UnitExpressionId};
use crate::{
    ast::ExpressionId,
    diagnostic::codes,
    name_resolution::{DeclarationId, SourceUnitId, SymbolKind},
    type_checking::{
        BuiltinType, CallableResultSource, CompilationUnitTypeError, IntrinsicTypeConstructor,
        TypeCheckingError, UnitTypeId, UnitTypeKind,
    },
};

/// 可信标准源中编译器绑定的比较函数名；只在可信来源内按名查找，不进入用户作用域。
const HELPER: &str = "containsElement";

impl BodyChecker<'_> {
    /// 顺序容器的 `(constructor, element)`；其他类型返回 `None`。
    pub(super) fn sequential_parts(
        &self,
        ty: UnitTypeId,
    ) -> Option<(IntrinsicTypeConstructor, UnitTypeId)> {
        let Some(UnitTypeKind::Intrinsic {
            constructor,
            arguments,
        }) = self.signatures.types().get(ty)
        else {
            return None;
        };
        (matches!(
            constructor,
            IntrinsicTypeConstructor::Array
                | IntrinsicTypeConstructor::List
                | IntrinsicTypeConstructor::MutableList
                | IntrinsicTypeConstructor::View
        ) && arguments.len() == 1)
            .then(|| (*constructor, arguments[0]))
    }

    /// `in` 右操作数为 Map 或顺序容器时，左侧整数字面量的 expected：键或元素类型。
    pub(super) fn membership_element(&self, ty: UnitTypeId) -> Option<UnitTypeId> {
        self.map_parts(ty)
            .map(|(_, key, _)| key)
            .or_else(|| self.sequential_parts(ty).map(|(_, element)| element))
    }

    /// `in`/`!in` 的右操作数是顺序容器（或其可空类型）时完成检查并返回 Boolean；
    /// 否则返回 `None`，交回普通二元检查。运算符已由 Map 包含性入口确认。
    pub(super) fn check_sequential_membership(
        &mut self,
        source: SourceUnitId,
        expression: ExpressionId,
        (left, left_result): (ExpressionId, ExpressionCheck),
        (right, right_result): (ExpressionId, ExpressionCheck),
    ) -> Result<Option<ExpressionCheck>, CompilationUnitTypeError> {
        let result = ExpressionCheck {
            ty: self.builtin(BuiltinType::Boolean),
            falls_through: left_result.falls_through && right_result.falls_through,
        };
        if let Some(UnitTypeKind::Nullable(inner)) = self.signatures.types().get(right_result.ty)
            && self.sequential_parts(*inner).is_some()
        {
            // 可空容器不自动解包：按类型不匹配报在右操作数上。
            let span = self.expression_span(source, right)?;
            self.emit(
                codes::TYPE_MISMATCH,
                "expression type does not match the expected type",
                span,
            )?;
            return Ok(Some(result));
        }
        let Some((constructor, element)) = self.sequential_parts(right_result.ty) else {
            return Ok(None);
        };
        if self.is_error(left_result.ty) || self.is_error(element) || self.is_deferred(element) {
            return Ok(Some(result));
        }
        if !self.is_equatable_type(element) {
            let span = self.expression_span(source, right)?;
            self.emit(
                codes::HASHABLE_TYPE_ARGUMENT_BOUND,
                "type argument does not satisfy its Equatable bound",
                span,
            )?;
            return Ok(Some(result));
        }
        if !self.assignable(left_result.ty, element) {
            let span = self.expression_span(source, left)?;
            self.emit(
                codes::TYPE_MISMATCH,
                "expression type does not match the expected type",
                span,
            )?;
            return Ok(Some(result));
        }
        // 宿主未加载可信标准源时不登记调用；后端缺少调用事实时结构化失败。
        if let Some(helper) = self.sequential_membership_helper(constructor) {
            self.record_sequential_membership(
                source,
                expression,
                helper,
                [(left, element), (right, right_result.ty)],
            );
        }
        Ok(Some(result))
    }

    /// SPEC-0981：subject 充当左侧，不重新定型；诊断报在容器上。右侧不是顺序容器时返回 `None`。
    pub(super) fn check_sequential_when_membership(
        &mut self,
        source: SourceUnitId,
        selector: Option<UnitWhenSelector>,
        (subject, subject_type): (ExpressionId, UnitTypeId),
        (receiver, rhs): (ExpressionId, ExpressionCheck),
        negated: bool,
    ) -> Result<Option<bool>, CompilationUnitTypeError> {
        if let Some(UnitTypeKind::Nullable(inner)) = self.signatures.types().get(rhs.ty)
            && self.sequential_parts(*inner).is_some()
        {
            let span = self.expression_span(source, receiver)?;
            self.emit(
                codes::TYPE_MISMATCH,
                "expression type does not match the expected type",
                span,
            )?;
            return Ok(Some(false));
        }
        let Some((constructor, element)) = self.sequential_parts(rhs.ty) else {
            return Ok(None);
        };
        if self.is_error(subject_type)
            || self.is_deferred(subject_type)
            || self.is_error(element)
            || self.is_deferred(element)
        {
            return Ok(Some(true));
        }
        let span = self.expression_span(source, receiver)?;
        if !self.is_equatable_type(element) {
            self.emit(
                codes::HASHABLE_TYPE_ARGUMENT_BOUND,
                "type argument does not satisfy its Equatable bound",
                span,
            )?;
            return Ok(Some(false));
        }
        if !self.assignable(subject_type, element) {
            let label = self.expression_span(source, subject)?;
            self.emit_maybe_label(
                codes::INVALID_WHEN_CONDITION,
                "when condition does not match its subject form or type",
                span,
                Some(label),
                "when subject appears here",
            )?;
            return Ok(Some(false));
        }
        // 宿主未加载可信标准源时不登记；后端缺少事实时结构化失败。
        if let Some(selector) = selector
            && let Some(helper) = self.sequential_membership_helper(constructor)
        {
            self.parts.sequential_when_memberships.insert(
                selector,
                UnitSequentialWhenMembershipDescriptor {
                    selector,
                    subject: UnitExpressionId::new(source, subject),
                    receiver: UnitExpressionId::new(source, receiver),
                    element_type: element,
                    container_type: rhs.ty,
                    helper,
                    negated,
                },
            );
        }
        Ok(Some(true))
    }

    pub(super) fn expression_span(
        &self,
        source: SourceUnitId,
        expression: ExpressionId,
    ) -> Result<crate::source::Span, CompilationUnitTypeError> {
        Ok(self
            .file(source)
            .ast()
            .expressions()
            .get(expression)
            .map_err(TypeCheckingError::from)?
            .span())
    }

    /// 可信标准源中首参数为 `constructor<T>` 的顶层 `containsElement`。
    fn sequential_membership_helper(
        &self,
        constructor: IntrinsicTypeConstructor,
    ) -> Option<DeclarationId> {
        let index = self.names.index();
        index
            .declarations()
            .iter()
            .filter(|declaration| {
                declaration.name() == HELPER && declaration.kind() == SymbolKind::Function
            })
            .filter(|declaration| {
                index
                    .source_units()
                    .iter()
                    .find(|unit| unit.id() == declaration.source_unit())
                    .is_some_and(|unit| {
                        self.environment
                            .is_trusted_extension_source(unit.source_id())
                    })
            })
            .map(|declaration| declaration.id())
            .find(|&id| {
                self.signatures
                    .declaration(id)
                    .and_then(|signature| signature.callable())
                    .filter(|callable| {
                        callable.receiver().is_none()
                            && callable.type_parameters().len() == 1
                            && callable.parameters().len() == 2
                    })
                    .and_then(|callable| self.signatures.types().get(callable.parameters()[0].ty()))
                    .is_some_and(|ty| {
                        matches!(ty, UnitTypeKind::Intrinsic { constructor: found, .. }
                            if *found == constructor)
                    })
            })
    }

    /// 以 `[left, right]` 源码顺序登记对 `helper<element>(source = right, element = left)` 的调用。
    fn record_sequential_membership(
        &mut self,
        source: SourceUnitId,
        expression: ExpressionId,
        helper: DeclarationId,
        [(left, element), (right, container)]: [(ExpressionId, UnitTypeId); 2],
    ) {
        let Some(callable) = self
            .signatures
            .declaration(helper)
            .and_then(|signature| signature.callable())
        else {
            return;
        };
        let modes = [
            callable.parameters()[0].mode(),
            callable.parameters()[1].mode(),
        ];
        let return_type = self.builtin(BuiltinType::Boolean);
        let arguments = [(left, 1, element), (right, 0, container)]
            .into_iter()
            .enumerate()
            .map(
                |(argument_index, (value, parameter_index, parameter_type))| {
                    UnitCallArgumentDescriptor {
                        argument_index,
                        parameter_index,
                        category: self.expression_category(source, value),
                        mode: modes[parameter_index],
                        parameter_type,
                        cross_thread: false,
                    }
                },
            )
            .collect();
        self.parts.calls.push(UnitCallDescriptor {
            expression: UnitExpressionId::new(source, expression),
            instance: UnitCallableInstanceKey {
                target: UnitCallTarget::Declaration(helper),
                type_arguments: vec![element],
            },
            return_type,
            result_source: CallableResultSource::Owned,
            range_construction: None,
            text_primitive: None,
            channel_primitive: None,
            display_requirement: false,
            receiver: None,
            arguments,
            aborts: false,
            prints_line: false,
        });
    }
}
