//! SPEC-0915：`koven.concurrent` 线程表面的 compilation-unit 类型检查。
//!
//! - `concurrentThreadSpawn(body)`：只在授权标准源内可解析的原语，把零参数函数值定型为 `Thread<T>`；
//! - `thread(...)` 声明的 body 形参：跨线程 effect 只绑定授权源中的这一声明；
//! - `Thread<T>.join()`：内建成员，按值消费接收者并交付 `T`。

use crate::{
    ast::{ExpressionId, TypeRefId},
    diagnostic::codes,
    name_resolution::{DeclarationId, Namespace, SourceUnitId, UnitReferenceTarget},
    parser::{CallArgument, Expression},
    source::Span,
    type_checking::{
        CompilationUnitTypeError, ExpressionCategory, ExternalTypeBinding, IntrinsicCallable,
        IntrinsicTypeConstructor, ParameterMode, TypeCheckingError, UnitCallArgumentDescriptor,
        UnitCallDescriptor, UnitCallTarget, UnitCallableInstanceKey, UnitExpressionId,
        UnitFunctionParameterType, UnitTypeId, UnitTypeKind,
        argument_mapping::{MappedParameter, map_arguments},
    },
};

use super::{BodyChecker, ExpressionCheck};

/// 授权源中带跨线程 effect 的声明名；其第 0 个形参是线程 body。
const THREAD_FUNCTION: &str = "thread";

impl BodyChecker<'_> {
    /// 授权 `koven.concurrent` 源中的 `thread` 声明：其第 0 形参获得跨线程 effect。
    /// 用户源中同名、同签名的函数不获得该 effect（Guide 07）。
    pub(super) fn is_trusted_thread_entry(&self, declaration: DeclarationId) -> bool {
        let name_span = self.names.index().declarations()[declaration.index()].name_span();
        self.environment
            .is_authorized_concurrent_source(name_span.source_id())
            && self.sources.slice(name_span) == Ok(THREAD_FUNCTION)
    }

    /// 线程表面的调用分派：spawn 原语与 `Thread.join()`；其余调用返回 `None`。
    #[allow(clippy::too_many_arguments)]
    pub(super) fn check_thread_surface_call(
        &mut self,
        source: SourceUnitId,
        expression: ExpressionId,
        call_span: Span,
        callee: ExpressionId,
        type_arguments: &[TypeRefId],
        arguments: &[CallArgument],
        return_type: UnitTypeId,
    ) -> Result<Option<ExpressionCheck>, CompilationUnitTypeError> {
        if let Some(result) = self.check_thread_spawn_call(
            source,
            expression,
            call_span,
            callee,
            type_arguments,
            arguments,
            return_type,
        )? {
            return Ok(Some(result));
        }
        if let Some(result) = self.check_channel_open_call(
            source,
            expression,
            call_span,
            callee,
            type_arguments,
            arguments,
            return_type,
        )? {
            return Ok(Some(result));
        }
        self.check_thread_join_call(
            source,
            expression,
            callee,
            type_arguments,
            arguments,
            return_type,
        )
    }

    /// `concurrentThreadSpawn(body)`：零参数函数值 `() -> T` 定型为 `Thread<T>`。
    #[allow(clippy::too_many_arguments)]
    fn check_thread_spawn_call(
        &mut self,
        source: SourceUnitId,
        expression: ExpressionId,
        call_span: Span,
        callee: ExpressionId,
        type_arguments: &[TypeRefId],
        arguments: &[CallArgument],
        return_type: UnitTypeId,
    ) -> Result<Option<ExpressionCheck>, CompilationUnitTypeError> {
        let node = self
            .file(source)
            .ast()
            .expressions()
            .get(callee)
            .map_err(TypeCheckingError::from)?;
        if !matches!(node.payload(), Expression::Name) {
            return Ok(None);
        }
        let Some(UnitReferenceTarget::External(external)) = self
            .reference(source, node.span(), Namespace::Value)
            .cloned()
        else {
            return Ok(None);
        };
        if !matches!(
            self.environment.binding(external),
            Some(ExternalTypeBinding::IntrinsicCallable(
                IntrinsicCallable::ThreadSpawn
            ))
        ) {
            return Ok(None);
        }
        let shape_ok = type_arguments.is_empty()
            && matches!(
                arguments,
                [CallArgument {
                    named_prefix: None,
                    mode_marker: None,
                    ..
                }]
            );
        if !shape_ok {
            self.emit(
                codes::CALL_ARGUMENT_ARITY,
                "thread spawn primitive requires exactly one positional body argument",
                call_span,
            )?;
            self.check_call_arguments_without_expected(source, arguments, return_type)?;
            return Ok(Some(ExpressionCheck {
                ty: self.error_type(),
                falls_through: true,
            }));
        }
        let body = arguments[0].value;
        let checked = self.check_expression(source, body, None, None, return_type)?;
        let result = match self.signatures.types().get(checked.ty) {
            Some(UnitTypeKind::Function {
                parameters,
                return_type,
                ..
            }) if parameters.is_empty() => *return_type,
            _ => {
                if !self.is_error(checked.ty) {
                    self.emit(
                        codes::TYPE_MISMATCH,
                        "thread spawn primitive requires a nullary function value",
                        arguments[0].span,
                    )?;
                }
                return Ok(Some(ExpressionCheck {
                    ty: self.error_type(),
                    falls_through: checked.falls_through,
                }));
            }
        };
        let thread = self.signatures.types_mut().intern(UnitTypeKind::Intrinsic {
            constructor: IntrinsicTypeConstructor::Thread,
            arguments: vec![result],
        });
        let callee_type = self.signatures.types_mut().intern(UnitTypeKind::Function {
            move_only: false,
            parameters: vec![UnitFunctionParameterType::new(
                ParameterMode::Value,
                checked.ty,
            )],
            return_type: thread,
        });
        let callee_id = UnitExpressionId::new(source, callee);
        self.parts.expression_types.insert(callee_id, callee_type);
        self.parts
            .expression_categories
            .insert(callee_id, ExpressionCategory::Temporary);
        let category = self.expression_category(source, body);
        self.parts.calls.push(UnitCallDescriptor {
            text_primitive: None,
            channel_primitive: None,
            display_requirement: false,
            expression: UnitExpressionId::new(source, expression),
            instance: UnitCallableInstanceKey {
                target: UnitCallTarget::External(external),
                type_arguments: vec![result],
            },
            return_type: thread,
            receiver: None,
            result_source: crate::type_checking::CallableResultSource::Owned,
            range_construction: None,
            arguments: vec![UnitCallArgumentDescriptor {
                argument_index: 0,
                parameter_index: 0,
                category,
                mode: ParameterMode::Value,
                parameter_type: checked.ty,
                cross_thread: false,
            }],
            aborts: false,
            prints_line: false,
        });
        Ok(Some(ExpressionCheck {
            ty: thread,
            falls_through: checked.falls_through,
        }))
    }

    /// `Thread<T>.join()`：不接受类型实参与实参，按值消费接收者并交付 `T`。
    fn check_thread_join_call(
        &mut self,
        source: SourceUnitId,
        expression: ExpressionId,
        callee: ExpressionId,
        type_arguments: &[TypeRefId],
        arguments: &[CallArgument],
        return_type: UnitTypeId,
    ) -> Result<Option<ExpressionCheck>, CompilationUnitTypeError> {
        let Expression::Member {
            receiver,
            name_span,
            safe: false,
            ..
        } = *self
            .file(source)
            .ast()
            .expressions()
            .get(callee)
            .map_err(TypeCheckingError::from)?
            .payload()
        else {
            return Ok(None);
        };
        if self
            .sources
            .slice(name_span)
            .map_err(TypeCheckingError::from)?
            != "join"
            || self.is_resolved_package_receiver(source, receiver)?
        {
            return Ok(None);
        }
        let call = UnitExpressionId::new(source, expression);
        self.parts.thread_join_receivers.remove(&call);
        let deferred = self.deferred_facts.len();
        let checked = self.check_expression(source, receiver, None, None, return_type)?;
        let Some(result) = self.intrinsic_thread_result(checked.ty) else {
            return Ok(None);
        };
        if !type_arguments.is_empty() {
            self.emit(
                codes::TYPE_ARGUMENT_ARITY,
                "Thread.join accepts no type arguments",
                name_span,
            )?;
            self.check_call_arguments_without_expected(source, arguments, return_type)?;
            return Ok(Some(ExpressionCheck {
                ty: self.error_type(),
                falls_through: checked.falls_through,
            }));
        }
        let span = self
            .file(source)
            .ast()
            .expressions()
            .get(expression)
            .map_err(TypeCheckingError::from)?
            .span();
        let parameters: [MappedParameter<UnitTypeId>; 0] = [];
        if let Err(error) =
            map_arguments(self.sources, &parameters, arguments, span, |_| Ok(false))?
        {
            self.emit_mapping_error(error)?;
            self.check_call_arguments_without_expected(source, arguments, return_type)?;
            return Ok(Some(ExpressionCheck {
                ty: self.error_type(),
                falls_through: checked.falls_through,
            }));
        }
        let function = self.signatures.types_mut().intern(UnitTypeKind::Function {
            move_only: false,
            parameters: Vec::new(),
            return_type: result,
        });
        self.record_expression(source, callee, function);
        self.parts.expression_categories.insert(
            UnitExpressionId::new(source, callee),
            ExpressionCategory::Temporary,
        );
        let receiver = UnitExpressionId::new(source, receiver);
        if self.storage_value_is_pending(receiver)
            || self.replacement_value_pending(receiver, checked.ty, deferred)
        {
            self.note_pending_storage_value(call, result);
        } else {
            self.parts.thread_join_receivers.insert(call, receiver);
        }
        Ok(Some(ExpressionCheck {
            ty: result,
            falls_through: checked.falls_through,
        }))
    }

    fn intrinsic_thread_result(&self, ty: UnitTypeId) -> Option<UnitTypeId> {
        match self.signatures.types().get(ty)? {
            UnitTypeKind::Intrinsic {
                constructor: IntrinsicTypeConstructor::Thread,
                arguments,
            } => match arguments.as_slice() {
                [result] => Some(*result),
                _ => None,
            },
            _ => None,
        }
    }
}
