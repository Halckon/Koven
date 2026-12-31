//! SPEC-0197 compilation-unit 核心顺序容器构造和成员类型。

use crate::{
    ast::{ExpressionId, TypeRefId},
    diagnostic::codes,
    name_resolution::{Namespace, SourceUnitId, UnitReferenceTarget},
    parser::{CallArgument, Expression, LiteralKind, ParameterModeMarker},
    source::Span,
    type_checking::{
        BuiltinType, CompilationUnitTypeError, ContainerConstructionKind, DeferredReason,
        ExternalTypeBinding, IntrinsicCallable, IntrinsicTypeConstructor, ParameterMode,
        SequentialContainerKind, TypeCheckingError, UnitContainerConstructionDescriptor,
        UnitExpressionId, UnitFunctionParameterType, UnitTypeId, UnitTypeKind,
    },
};

use super::{
    BodyChecker, ExpressionCheck, ExpressionExpected, call_operand_flow::CallOperandFlow,
    while_flow::PendingControlSite,
};

mod get_or_null;

#[derive(Clone, Copy)]
struct ContainerCall<'a> {
    source: SourceUnitId,
    expression: ExpressionId,
    callee: ExpressionId,
    span: Span,
    type_arguments: &'a [TypeRefId],
    arguments: &'a [CallArgument],
    expected: Option<UnitTypeId>,
    expected_span: Option<Span>,
    return_type: UnitTypeId,
    diagnostics: usize,
    deferred: usize,
}

#[derive(Clone, Copy)]
enum Target {
    ListForm(SequentialContainerKind),
    Named(SequentialContainerKind),
    Map(IntrinsicCallable),
}

struct CheckedConstruction {
    container: SequentialContainerKind,
    shape: ContainerConstructionKind,
    element: UnitTypeId,
    modes: Vec<ParameterMode>,
    valid: bool,
}

impl BodyChecker<'_> {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn check_intrinsic_container_call(
        &mut self,
        source: SourceUnitId,
        expression: ExpressionId,
        call_span: Span,
        callee: ExpressionId,
        type_arguments: &[TypeRefId],
        arguments: &[CallArgument],
        expectation: Option<ExpressionExpected<'_>>,
        expected_span: Option<Span>,
        return_type: UnitTypeId,
    ) -> Result<Option<ExpressionCheck>, CompilationUnitTypeError> {
        let Some(target) = self.container_target(source, callee)? else {
            if let Some(get_or_null) = self.check_container_get_or_null_call(
                source,
                expression,
                call_span,
                callee,
                type_arguments,
                arguments,
                return_type,
            )? {
                return Ok(Some(get_or_null));
            }
            if let Some(map_method) = self.check_map_method_call(
                source,
                expression,
                call_span,
                callee,
                type_arguments,
                arguments,
                return_type,
            )? {
                return Ok(Some(map_method));
            }
            if let Some(append) = self.check_container_append_call(
                source,
                expression,
                call_span,
                callee,
                type_arguments,
                arguments,
                return_type,
            )? {
                return Ok(Some(append));
            }
            if let Some(clear) = self.check_container_clear_call(
                source,
                expression,
                call_span,
                callee,
                type_arguments,
                arguments,
                return_type,
            )? {
                return Ok(Some(clear));
            }
            if let Some(remove_last) = self.check_container_remove_last_call(
                source,
                expression,
                call_span,
                callee,
                type_arguments,
                arguments,
                return_type,
            )? {
                return Ok(Some(remove_last));
            }
            if let Some(remove_first) = self.check_container_remove_first_call(
                source,
                expression,
                call_span,
                callee,
                type_arguments,
                arguments,
                return_type,
            )? {
                return Ok(Some(remove_first));
            }
            if let Some(insert_at) = self.check_container_insert_at_call(
                source,
                expression,
                call_span,
                callee,
                type_arguments,
                arguments,
                return_type,
            )? {
                return Ok(Some(insert_at));
            }
            if let Some(swap) = self.check_container_swap_call(
                source,
                expression,
                call_span,
                callee,
                type_arguments,
                arguments,
                return_type,
            )? {
                return Ok(Some(swap));
            }
            return self.check_container_remove_at_call(
                source,
                expression,
                call_span,
                callee,
                type_arguments,
                arguments,
                return_type,
            );
        };
        let expected = expectation
            .map(|expected| expected.resolve(self))
            .transpose()?;
        let call = ContainerCall {
            source,
            expression,
            callee,
            span: call_span,
            type_arguments,
            arguments,
            expected,
            expected_span,
            return_type,
            diagnostics: self.diagnostics.len(),
            deferred: self.deferred_facts.len(),
        };
        match target {
            Target::Map(callable) => self
                .check_map_construction_call(
                    source,
                    expression,
                    call_span,
                    callee,
                    callable,
                    type_arguments,
                    arguments,
                    expected,
                    return_type,
                )
                .map(Some),
            Target::ListForm(kind) => self.check_list_form_construction(call, kind).map(Some),
            Target::Named(kind) => self
                .check_named_container_construction(call, kind)
                .map(Some),
        }
    }

    pub(super) fn is_list_form_callee(
        &self,
        source: SourceUnitId,
        callee: ExpressionId,
    ) -> Result<bool, CompilationUnitTypeError> {
        Ok(matches!(
            self.container_target(source, callee)?,
            Some(Target::ListForm(_))
        ))
    }

    fn container_target(
        &self,
        source: SourceUnitId,
        callee: ExpressionId,
    ) -> Result<Option<Target>, CompilationUnitTypeError> {
        let node = self
            .file(source)
            .ast()
            .expressions()
            .get(callee)
            .map_err(TypeCheckingError::from)?;
        if !matches!(node.payload(), Expression::Name) {
            return Ok(None);
        }
        let span = node.span();
        let value_target = self.reference(source, span, Namespace::Value);
        if let Some(callable) = self.intrinsic_container_callable(value_target) {
            let target = match callable {
                IntrinsicCallable::ArrayOf => Target::ListForm(SequentialContainerKind::Array),
                IntrinsicCallable::ListOf => Target::ListForm(SequentialContainerKind::List),
                IntrinsicCallable::MutableListOf => {
                    Target::ListForm(SequentialContainerKind::MutableList)
                }
                IntrinsicCallable::MapOf | IntrinsicCallable::MutableMapOf => Target::Map(callable),
                IntrinsicCallable::Replace
                | IntrinsicCallable::Swap
                | IntrinsicCallable::RangeView
                | IntrinsicCallable::Primitive(_)
                | IntrinsicCallable::ThreadSpawn
                | IntrinsicCallable::ChannelOpen
                | IntrinsicCallable::ChannelSend
                | IntrinsicCallable::SenderClone
                | IntrinsicCallable::ChannelReceive => return Ok(None),
            };
            return Ok(Some(target));
        }
        if !matches!(value_target, None | Some(UnitReferenceTarget::Unresolved)) {
            return Ok(None);
        }
        let Some(UnitReferenceTarget::External(external)) =
            self.reference(source, span, Namespace::Type)
        else {
            return Ok(None);
        };
        let Some(ExternalTypeBinding::Intrinsic(constructor)) = self.environment.binding(*external)
        else {
            return Ok(None);
        };
        Ok(Self::sequential_kind(*constructor).map(Target::Named))
    }

    fn intrinsic_container_callable(
        &self,
        target: Option<&UnitReferenceTarget>,
    ) -> Option<IntrinsicCallable> {
        match target {
            Some(UnitReferenceTarget::External(external)) => {
                match self.environment.binding(*external) {
                    Some(ExternalTypeBinding::IntrinsicCallable(callable)) => Some(*callable),
                    _ => None,
                }
            }
            Some(UnitReferenceTarget::ExternalOverloadSet(externals)) => {
                externals
                    .iter()
                    .find_map(|external| match self.environment.binding(*external) {
                        Some(ExternalTypeBinding::IntrinsicCallable(callable)) => Some(*callable),
                        _ => None,
                    })
            }
            _ => None,
        }
    }

    fn check_list_form_construction(
        &mut self,
        call: ContainerCall<'_>,
        kind: SequentialContainerKind,
    ) -> Result<ExpressionCheck, CompilationUnitTypeError> {
        if call.type_arguments.len() > 1 {
            self.emit(
                codes::TYPE_ARGUMENT_ARITY,
                "list-form container construction accepts at most one type argument",
                call.span,
            )?;
            return self.failed_container_construction(call);
        }
        let invalid_shape = call
            .arguments
            .iter()
            .find(|argument| argument.named_prefix.is_some() || argument.mode_marker.is_some());
        if let Some(argument) = invalid_shape {
            let code = if argument.named_prefix.is_some() {
                codes::INVALID_NAMED_ARGUMENT
            } else {
                codes::CALL_ARGUMENT_MODE
            };
            self.emit(
                code,
                "list-form elements are repeated Value arguments",
                argument.span,
            )?;
        }
        let explicit = call
            .type_arguments
            .first()
            .map(|type_ref| self.resolve_body_type_ref(call.source, *type_ref))
            .transpose()?;
        let contextual = call.expected.and_then(|ty| {
            let inner = match self.signatures.types().get(ty) {
                Some(UnitTypeKind::Nullable(inner)) => *inner,
                _ => ty,
            };
            self.container_parts(inner)
                .filter(|(expected_kind, _)| *expected_kind == kind)
                .map(|(_, element)| element)
        });
        if explicit.is_none()
            && contextual.is_none()
            && call.arguments.is_empty()
            && matches!(
                call.expected.and_then(|ty| self.signatures.types().get(ty)),
                Some(UnitTypeKind::Deferred(
                    DeferredReason::ContextualArgument | DeferredReason::Call
                ))
            )
        {
            let element = self.deferred_type(DeferredReason::ContextualArgument);
            return Ok(self.deferred_container_construction(
                UnitExpressionId::new(call.source, call.expression),
                Self::container_constructor(kind),
                vec![element],
            ));
        }
        let mut flow = CallOperandFlow::new(self.tracks_pending_call_flow());
        let element = if let Some(element) = explicit.or(contextual) {
            element
        } else if let Some(first) = call.arguments.first() {
            let first_result = if self.is_null_literal(call.source, first.value)? {
                let nothing = self.builtin(BuiltinType::Nothing);
                let nullable_nothing = self
                    .signatures
                    .types_mut()
                    .intern(UnitTypeKind::Nullable(nothing));
                flow.check(
                    self,
                    call.source,
                    first.value,
                    Some(nullable_nothing),
                    None,
                    call.return_type,
                )?
            } else {
                flow.check(self, call.source, first.value, None, None, call.return_type)?
            };
            if self.is_builtin(first_result.ty, BuiltinType::Nothing)
                || self.is_nullable_nothing(first_result.ty)
            {
                let span = self
                    .file(call.source)
                    .ast()
                    .expressions()
                    .get(first.value)
                    .map_err(TypeCheckingError::from)?
                    .span();
                self.emit(
                    codes::CANNOT_INFER_CONTAINER_ELEMENT,
                    "cannot infer a storable element type from a bottom or null first element",
                    span,
                )?;
                self.error_type()
            } else {
                self.widen_inferred_storage_type(first_result.ty)
            }
        } else {
            self.emit(
                codes::CANNOT_INFER_CONTAINER_ELEMENT,
                "empty list-form construction requires an expected or explicit element type",
                call.span,
            )?;
            self.error_type()
        };
        let mut valid = self.validate_container_element(element, call.span)?;
        for (index, argument) in call.arguments.iter().enumerate() {
            if index == 0 && explicit.is_none() && contextual.is_none() {
                valid &= !self.construction_type_contains_poison(element);
                continue;
            }
            let result = flow.check(
                self,
                call.source,
                argument.value,
                Some(element),
                None,
                call.return_type,
            )?;
            valid &= !self.construction_type_contains_poison(result.ty);
        }
        valid &= invalid_shape.is_none();
        self.finish_container_construction(
            call,
            CheckedConstruction {
                container: kind,
                shape: ContainerConstructionKind::ListForm,
                element,
                modes: vec![ParameterMode::Value; call.arguments.len()],
                valid,
            },
            flow,
        )
    }

    fn check_named_container_construction(
        &mut self,
        call: ContainerCall<'_>,
        kind: SequentialContainerKind,
    ) -> Result<ExpressionCheck, CompilationUnitTypeError> {
        if call.type_arguments.len() != 1 {
            self.emit(
                codes::TYPE_ARGUMENT_ARITY,
                "core container construction requires exactly one type argument",
                call.span,
            )?;
            return self.failed_container_construction(call);
        }
        let element = self.resolve_body_type_ref(call.source, call.type_arguments[0])?;
        let mut valid = self.validate_container_element(element, call.span)?;
        let (shape, modes) = match kind {
            SequentialContainerKind::Array | SequentialContainerKind::List => (
                ContainerConstructionKind::RuntimeLength,
                vec![ParameterMode::Borrow, ParameterMode::Borrow],
            ),
            SequentialContainerKind::MutableList => {
                (ContainerConstructionKind::EmptyMutableList, Vec::new())
            }
        };
        let mut flow = CallOperandFlow::new(self.tracks_pending_call_flow());
        if call.arguments.len() != modes.len() {
            self.emit(
                codes::INVALID_CONTAINER_CONSTRUCTION,
                "core container construction has the wrong number of arguments",
                call.span,
            )?;
            for argument in call.arguments {
                flow.check(
                    self,
                    call.source,
                    argument.value,
                    None,
                    None,
                    call.return_type,
                )?;
            }
            valid = false;
        } else {
            let int = self.builtin(BuiltinType::Int);
            let initializer = self.signatures.types_mut().intern(UnitTypeKind::Function {
                move_only: false,
                parameters: vec![UnitFunctionParameterType::new(ParameterMode::Borrow, int)],
                return_type: element,
            });
            for (index, argument) in call.arguments.iter().enumerate() {
                if argument.named_prefix.is_some()
                    || !matches!(
                        argument.mode_marker,
                        None | Some(ParameterModeMarker::Borrow(_))
                    )
                {
                    self.emit(
                        codes::INVALID_CONTAINER_CONSTRUCTION,
                        "core container argument does not match its fixed parameter contract",
                        argument.span,
                    )?;
                    valid = false;
                }
                let expected = if index == 0 { int } else { initializer };
                let result = flow.check(
                    self,
                    call.source,
                    argument.value,
                    Some(expected),
                    None,
                    call.return_type,
                )?;
                valid &= !self.construction_type_contains_poison(result.ty);
            }
        }
        self.finish_container_construction(
            call,
            CheckedConstruction {
                container: kind,
                shape,
                element,
                modes,
                valid,
            },
            flow,
        )
    }

    fn finish_container_construction(
        &mut self,
        call: ContainerCall<'_>,
        construction: CheckedConstruction,
        flow: CallOperandFlow,
    ) -> Result<ExpressionCheck, CompilationUnitTypeError> {
        let falls_through = flow.falls_through();
        if self.tracks_pending_call_flow() {
            self.note_pending_exit(
                PendingControlSite::Expression(UnitExpressionId::new(call.source, call.expression)),
                flow.has_pending_exit(),
            );
        }
        if self.diagnostics.len() == call.diagnostics
            && self.contains_unresolved_call_type(construction.element)
            && self.could_be_structurally_storable_type(construction.element)
        {
            let mut result = self.deferred_container_construction(
                UnitExpressionId::new(call.source, call.expression),
                Self::container_constructor(construction.container),
                vec![construction.element],
            );
            result.falls_through = falls_through;
            return Ok(result);
        }
        if !construction.valid
            || self.construction_type_contains_poison(construction.element)
            || self.diagnostics.len() != call.diagnostics
        {
            return Ok(ExpressionCheck {
                ty: self.error_type(),
                falls_through,
            });
        }
        let constructor = Self::container_constructor(construction.container);
        let container_type = self.signatures.types_mut().intern(UnitTypeKind::Intrinsic {
            constructor,
            arguments: vec![construction.element],
        });
        if falls_through
            && !self.validate_construction_result(
                container_type,
                call.expected,
                call.span,
                call.expected_span,
            )?
        {
            return Ok(self.failed_construction());
        }
        if self.has_pending_storage_value_since(call.deferred) {
            self.note_pending_storage_value(
                UnitExpressionId::new(call.source, call.expression),
                container_type,
            );
            return Ok(ExpressionCheck {
                ty: container_type,
                falls_through,
            });
        }
        self.parts
            .container_constructions
            .push(UnitContainerConstructionDescriptor::new(
                UnitExpressionId::new(call.source, call.expression),
                construction.shape,
                construction.container,
                container_type,
                construction.element,
                construction.modes,
            ));
        self.record_container_callee(call.source, call.callee);
        Ok(ExpressionCheck {
            ty: container_type,
            falls_through,
        })
    }

    fn failed_container_construction(
        &mut self,
        call: ContainerCall<'_>,
    ) -> Result<ExpressionCheck, CompilationUnitTypeError> {
        for &type_ref in call.type_arguments {
            self.resolve_body_type_ref(call.source, type_ref)?;
        }
        let mut flow = CallOperandFlow::new(self.tracks_pending_call_flow());
        for argument in call.arguments {
            flow.check(
                self,
                call.source,
                argument.value,
                None,
                None,
                call.return_type,
            )?;
        }
        flow.record_completion(self, UnitExpressionId::new(call.source, call.expression));
        Ok(ExpressionCheck {
            ty: self.error_type(),
            falls_through: flow.falls_through(),
        })
    }

    fn validate_container_element(
        &mut self,
        element: UnitTypeId,
        span: Span,
    ) -> Result<bool, CompilationUnitTypeError> {
        if self.construction_type_contains_poison(element) {
            return Ok(false);
        }
        if crate::type_checking::range_type_uses::unit_contains_range(
            self.signatures.types(),
            element,
        ) {
            self.emit(
                codes::BORROW_RESULT_ESCAPE,
                "range carrier cannot be a container element",
                span,
            )?;
            return Ok(false);
        }
        if self.is_structurally_storable_type(element) {
            return Ok(true);
        }
        self.emit(
            codes::INVALID_CONTAINER_ELEMENT,
            "sequential container element type is not structurally storable",
            span,
        )?;
        Ok(false)
    }

    pub(super) fn is_null_literal(
        &self,
        source: SourceUnitId,
        expression: ExpressionId,
    ) -> Result<bool, CompilationUnitTypeError> {
        Ok(matches!(
            self.file(source)
                .ast()
                .expressions()
                .get(expression)
                .map_err(TypeCheckingError::from)?
                .payload(),
            Expression::Literal(LiteralKind::Null)
        ))
    }

    pub(super) fn is_nullable_nothing(&self, ty: UnitTypeId) -> bool {
        matches!(
            self.signatures.types().get(ty),
            Some(UnitTypeKind::Nullable(inner))
                if self.is_builtin(*inner, BuiltinType::Nothing)
        )
    }

    pub(super) fn container_parts(
        &self,
        ty: UnitTypeId,
    ) -> Option<(SequentialContainerKind, UnitTypeId)> {
        let UnitTypeKind::Intrinsic {
            constructor,
            arguments,
        } = self.signatures.types().get(ty)?
        else {
            return None;
        };
        let kind = Self::sequential_kind(*constructor)?;
        match arguments.as_slice() {
            [element] => Some((kind, *element)),
            _ => None,
        }
    }

    fn sequential_kind(constructor: IntrinsicTypeConstructor) -> Option<SequentialContainerKind> {
        match constructor {
            IntrinsicTypeConstructor::Array => Some(SequentialContainerKind::Array),
            IntrinsicTypeConstructor::List => Some(SequentialContainerKind::List),
            IntrinsicTypeConstructor::MutableList => Some(SequentialContainerKind::MutableList),
            IntrinsicTypeConstructor::Box
            | IntrinsicTypeConstructor::Rc
            | IntrinsicTypeConstructor::Map
            | IntrinsicTypeConstructor::MutableMap
            | IntrinsicTypeConstructor::View
            | IntrinsicTypeConstructor::Thread
            | IntrinsicTypeConstructor::Sender
            | IntrinsicTypeConstructor::Receiver
            | IntrinsicTypeConstructor::NetHandle
            | IntrinsicTypeConstructor::FileHandle => None,
        }
    }

    fn container_constructor(kind: SequentialContainerKind) -> IntrinsicTypeConstructor {
        match kind {
            SequentialContainerKind::Array => IntrinsicTypeConstructor::Array,
            SequentialContainerKind::List => IntrinsicTypeConstructor::List,
            SequentialContainerKind::MutableList => IntrinsicTypeConstructor::MutableList,
        }
    }
}
