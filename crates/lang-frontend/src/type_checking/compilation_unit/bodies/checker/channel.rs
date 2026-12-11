//! SPEC-0917：`koven.concurrent` channel 创建原语的 compilation-unit 类型检查。
//!
//! `concurrentChannelOpen<T>()` 只在授权标准源内可解析，以显式类型实参定型为该源声明的
//! `Channel<T>`；端点成员 `send`/`clone`/`receive` 见 `calls/channel_members.rs`。

use crate::{
    ast::{ExpressionId, TypeRefId},
    diagnostic::codes,
    name_resolution::{Namespace, SourceUnitId, UnitReferenceTarget},
    parser::{CallArgument, Expression},
    source::Span,
    type_checking::{
        CompilationUnitTypeError, ExpressionCategory, ExternalTypeBinding, IntrinsicCallable,
        TypeCheckingError, UnitCallDescriptor, UnitCallTarget, UnitCallableInstanceKey,
        UnitExpressionId, UnitTypeId, UnitTypeKind,
    },
};

use super::{BodyChecker, ExpressionCheck};

/// 授权源中由原语定型的 value class 名。
const CHANNEL_CLASS: &str = "Channel";

impl BodyChecker<'_> {
    /// `concurrentChannelOpen<T>()`：恰好一个类型实参、无实参，结果为授权源的 `Channel<T>`。
    #[allow(clippy::too_many_arguments)]
    pub(super) fn check_channel_open_call(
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
                IntrinsicCallable::ChannelOpen
            ))
        ) {
            return Ok(None);
        }
        let channel = self.authorized_channel_declaration();
        let ([element_ref], [], Some(declaration)) = (type_arguments, arguments, channel) else {
            self.emit(
                codes::CALL_ARGUMENT_ARITY,
                "channel open primitive requires one type argument and no arguments",
                call_span,
            )?;
            self.check_call_arguments_without_expected(source, arguments, return_type)?;
            return Ok(Some(ExpressionCheck {
                ty: self.error_type(),
                falls_through: true,
            }));
        };
        let element = self.resolve_body_type_ref(source, *element_ref)?;
        let channel = self.signatures.types_mut().intern(UnitTypeKind::Nominal {
            declaration,
            arguments: vec![element],
        });
        let callee_type = self.signatures.types_mut().intern(UnitTypeKind::Function {
            move_only: false,
            parameters: Vec::new(),
            return_type: channel,
        });
        let callee_id = UnitExpressionId::new(source, callee);
        self.parts.expression_types.insert(callee_id, callee_type);
        self.parts
            .expression_categories
            .insert(callee_id, ExpressionCategory::Temporary);
        self.parts.calls.push(UnitCallDescriptor {
            text_primitive: None,
            channel_primitive: Some(IntrinsicCallable::ChannelOpen),
            display_requirement: false,
            expression: UnitExpressionId::new(source, expression),
            instance: UnitCallableInstanceKey {
                target: UnitCallTarget::External(external),
                type_arguments: vec![element],
            },
            return_type: channel,
            receiver: None,
            result_source: crate::type_checking::CallableResultSource::Owned,
            range_construction: None,
            arguments: Vec::new(),
            aborts: false,
            prints_line: false,
        });
        Ok(Some(ExpressionCheck {
            ty: channel,
            falls_through: true,
        }))
    }

    /// 授权 `koven.concurrent` 源中声明的 `Channel` 类型。
    fn authorized_channel_declaration(&self) -> Option<crate::name_resolution::DeclarationId> {
        self.names
            .index()
            .declarations()
            .iter()
            .find(|declaration| {
                declaration.namespace() == Namespace::Type
                    && declaration.name() == CHANNEL_CLASS
                    && self
                        .environment
                        .is_authorized_concurrent_source(declaration.name_span().source_id())
            })
            .map(|declaration| declaration.id())
    }
}
