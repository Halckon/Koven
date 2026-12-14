//! Compilation-unit Map factory admission and fact publication.
use crate::{
    ast::{ExpressionId, TypeRefId},
    diagnostic::codes,
    name_resolution::SourceUnitId,
    parser::CallArgument,
    source::Span,
    type_checking::{
        BuiltinType, CompilationUnitTypeError, IntrinsicCallable, IntrinsicTypeConstructor,
        TypeCheckingError, UnitExpressionId, UnitMapConstructionDescriptor, UnitTypeId,
        UnitTypeKind,
    },
};

use super::super::call_operand_flow::CallOperandFlow;
use super::{BodyChecker, ExpressionCheck};

impl BodyChecker<'_> {
    /// 检查多文件编译单元中 `mapOf()` / `mutableMapOf()` 构造调用，以及 v0.86 的非空形式
    /// `mapOf(p1, ..., pn)`：每个实参按 `Pair<K, V>` 按值移入，`K`、`V` 取自显式类型实参、
    /// expected Map 类型或（都没有时）首个实参的完整 `Pair` 类型。
    #[allow(clippy::too_many_arguments)]
    pub(in super::super) fn check_map_construction_call(
        &mut self,
        source: SourceUnitId,
        expression: ExpressionId,
        call_span: Span,
        _callee: ExpressionId,
        callable: IntrinsicCallable,
        type_arguments: &[TypeRefId],
        arguments: &[CallArgument],
        expected: Option<UnitTypeId>,
        return_type: UnitTypeId,
    ) -> Result<ExpressionCheck, CompilationUnitTypeError> {
        let target_constructor = match callable {
            IntrinsicCallable::MapOf => IntrinsicTypeConstructor::Map,
            IntrinsicCallable::MutableMapOf => IntrinsicTypeConstructor::MutableMap,
            _ => unreachable!(),
        };
        let diagnostics = self.diagnostics.len();
        let deferred = self.deferred_facts.len();
        let mut flow = CallOperandFlow::new(self.tracks_pending_call_flow());
        // 首个实参在“由首个 Pair 定型”时已检查，失败路径不得重复检查。
        let mut checked = 0;

        let (key_type, value_type) = if type_arguments.len() == 2 {
            let key = self.resolve_body_type_ref(source, type_arguments[0])?;
            let val = self.resolve_body_type_ref(source, type_arguments[1])?;
            (key, val)
        } else if type_arguments.is_empty() {
            if let Some(expected_ty) = expected.map(|ty| match self.signatures.types().get(ty) {
                Some(UnitTypeKind::Nullable(inner)) => *inner,
                _ => ty,
            }) && let Some((expected_ctor, k, v)) = self.map_parts(expected_ty)
                && expected_ctor == target_constructor
            {
                (k, v)
            } else if let Some(first) = arguments.first() {
                let first_result =
                    flow.check(self, source, first.value, None, None, return_type)?;
                checked = 1;
                match self.inferred_pair_parts(source, first.value, first_result.ty)? {
                    Some(parts) => parts,
                    None => {
                        return self.failed_map_construction(
                            source,
                            expression,
                            &[],
                            arguments,
                            checked,
                            flow,
                            return_type,
                        );
                    }
                }
            } else {
                self.emit(
                    codes::CANNOT_INFER_CONTAINER_ELEMENT,
                    "cannot infer Map key and value types without type arguments or contextual type",
                    call_span,
                )?;
                return self.failed_map_construction(
                    source,
                    expression,
                    &[],
                    arguments,
                    checked,
                    flow,
                    return_type,
                );
            }
        } else {
            self.emit(
                codes::TYPE_ARGUMENT_ARITY,
                "map construction accepts exactly two type arguments",
                call_span,
            )?;
            return self.failed_map_construction(
                source,
                expression,
                type_arguments,
                arguments,
                checked,
                flow,
                return_type,
            );
        };

        if self.is_error(key_type) || self.is_error(value_type) {
            return self.failed_map_construction(
                source,
                expression,
                &[],
                arguments,
                checked,
                flow,
                return_type,
            );
        }

        if !self.is_hashable_type(key_type)
            && !self.unbound_intrinsic_argument_head(
                source,
                type_arguments.first().copied(),
                key_type,
            )?
        {
            let key_span = if !type_arguments.is_empty() {
                self.file(source)
                    .ast()
                    .type_refs()
                    .get(type_arguments[0])
                    .map_err(TypeCheckingError::from)?
                    .span()
            } else {
                call_span
            };
            self.emit(
                codes::HASHABLE_TYPE_ARGUMENT_BOUND,
                "Map key type must be Hashable",
                key_span,
            )?;
            return self.failed_map_construction(
                source,
                expression,
                &[],
                arguments,
                checked,
                flow,
                return_type,
            );
        }

        if !self.could_be_structurally_storable_type(value_type) {
            let val_span = if !type_arguments.is_empty() {
                self.file(source)
                    .ast()
                    .type_refs()
                    .get(type_arguments[1])
                    .map_err(TypeCheckingError::from)?
                    .span()
            } else {
                call_span
            };
            self.emit(
                codes::INVALID_CONTAINER_ELEMENT,
                "container value type is not structurally storable",
                val_span,
            )?;
            return self.failed_map_construction(
                source,
                expression,
                &[],
                arguments,
                checked,
                flow,
                return_type,
            );
        }

        let entry_type = if arguments.is_empty() {
            None
        } else {
            let Some(pair) = self.names.builtin_pair_declaration() else {
                self.emit(
                    codes::CALL_ARGUMENT_ARITY,
                    "non-empty mapOf requires the standard Pair declaration",
                    call_span,
                )?;
                return self.failed_map_construction(
                    source,
                    expression,
                    &[],
                    arguments,
                    checked,
                    flow,
                    return_type,
                );
            };
            let entry = self.signatures.types_mut().intern(UnitTypeKind::Nominal {
                declaration: pair,
                arguments: vec![key_type, value_type],
            });
            for argument in &arguments[checked..] {
                if argument.named_prefix.is_some() || argument.mode_marker.is_some() {
                    let code = if argument.named_prefix.is_some() {
                        codes::INVALID_NAMED_ARGUMENT
                    } else {
                        codes::CALL_ARGUMENT_MODE
                    };
                    self.emit(
                        code,
                        "mapOf entries are repeated Value arguments",
                        argument.span,
                    )?;
                }
                flow.check(self, source, argument.value, Some(entry), None, return_type)?;
            }
            Some(entry)
        };
        if let Some(first) = arguments.first().filter(|_| checked == 1)
            && (first.named_prefix.is_some() || first.mode_marker.is_some())
        {
            self.emit(
                codes::INVALID_NAMED_ARGUMENT,
                "mapOf entries are repeated Value arguments",
                first.span,
            )?;
        }
        let id = UnitExpressionId::new(source, expression);
        if entry_type.is_some() {
            flow.record_completion(self, id);
        }
        let falls_through = flow.falls_through();
        if self.diagnostics.len() != diagnostics {
            return Ok(ExpressionCheck {
                ty: self.error_type(),
                falls_through,
            });
        }

        if self.contains_unresolved_call_type(key_type)
            || self.contains_unresolved_call_type(value_type)
        {
            let mut result = self.deferred_container_construction(
                id,
                target_constructor,
                vec![key_type, value_type],
            );
            result.falls_through = falls_through;
            return Ok(result);
        }

        let map_ty = self.signatures.types_mut().intern(UnitTypeKind::Intrinsic {
            constructor: target_constructor,
            arguments: vec![key_type, value_type],
        });
        if self.has_pending_storage_value_since(deferred) {
            self.note_pending_storage_value(id, map_ty);
            return Ok(ExpressionCheck {
                ty: map_ty,
                falls_through,
            });
        }

        self.parts
            .map_descriptors
            .constructions
            .push(UnitMapConstructionDescriptor::new(
                id, callable, map_ty, key_type, value_type, entry_type,
            ));

        Ok(ExpressionCheck {
            ty: map_ty,
            falls_through,
        })
    }

    /// 由首个实参的静态类型取 `Pair<K, V>` 的两个分量；不是标准 `Pair` 报 L0084，
    /// 分量只有 `Nothing` / 无上下文 `null` 类型时不能定型（L0126）。错误类型不重复报告。
    fn inferred_pair_parts(
        &mut self,
        source: SourceUnitId,
        argument: ExpressionId,
        ty: UnitTypeId,
    ) -> Result<Option<(UnitTypeId, UnitTypeId)>, CompilationUnitTypeError> {
        if self.is_error(ty) {
            return Ok(None);
        }
        let span = self
            .file(source)
            .ast()
            .expressions()
            .get(argument)
            .map_err(TypeCheckingError::from)?
            .span();
        let pair = self.names.builtin_pair_declaration();
        let parts = match self.signatures.types().get(ty) {
            Some(UnitTypeKind::Nominal {
                declaration,
                arguments,
            }) if Some(*declaration) == pair && arguments.len() == 2 => {
                Some((arguments[0], arguments[1]))
            }
            _ => None,
        };
        let Some((key, value)) = parts else {
            self.emit(
                codes::TYPE_MISMATCH,
                "mapOf entries must be standard Pair values",
                span,
            )?;
            return Ok(None);
        };
        if [key, value].iter().any(|&part| {
            self.is_builtin(part, BuiltinType::Nothing) || self.is_nullable_nothing(part)
        }) {
            self.emit(
                codes::CANNOT_INFER_CONTAINER_ELEMENT,
                "cannot infer Map key and value types from a bottom or null Pair component",
                span,
            )?;
            return Ok(None);
        }
        Ok(Some((key, value)))
    }

    /// 失败路径：解析剩余类型实参、检查尚未检查的实参，发布完成点并返回错误类型。
    #[allow(clippy::too_many_arguments)]
    fn failed_map_construction(
        &mut self,
        source: SourceUnitId,
        expression: ExpressionId,
        type_arguments: &[TypeRefId],
        arguments: &[CallArgument],
        checked: usize,
        mut flow: CallOperandFlow,
        return_type: UnitTypeId,
    ) -> Result<ExpressionCheck, CompilationUnitTypeError> {
        for &type_ref in type_arguments {
            self.resolve_body_type_ref(source, type_ref)?;
        }
        for argument in &arguments[checked..] {
            flow.check(self, source, argument.value, None, None, return_type)?;
        }
        flow.record_completion(self, UnitExpressionId::new(source, expression));
        Ok(ExpressionCheck {
            ty: self.error_type(),
            falls_through: flow.falls_through(),
        })
    }
}
