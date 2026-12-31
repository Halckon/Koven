//! 构造调用的目标解析：callee 名称 → 源码 nominal、enum case、`Box`/`Rc` 或不可构造目标。

use crate::{
    ast::ExpressionId,
    name_resolution::{Namespace, SourceUnitId, UnitReferenceTarget, UnitSymbolId},
    parser::Expression,
    source::Span,
    type_checking::{
        CompilationUnitTypeError, ExternalTypeBinding, IntrinsicTypeConstructor, TypeCheckingError,
    },
};

use super::{BodyChecker, Target};

impl BodyChecker<'_> {
    pub(super) fn construction_target(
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
        let lookup_span = match node.payload() {
            Expression::Member {
                receiver,
                name_span,
                safe: false,
                ..
            } => {
                if let Some(case) = self.enum_case_by_value_symbol(source, *name_span) {
                    return Ok(Some(Target::EnumCase(case)));
                }
                let qualifier_node = self
                    .file(source)
                    .ast()
                    .expressions()
                    .get(*receiver)
                    .map_err(TypeCheckingError::from)?;
                let qualifier_span = match qualifier_node.payload() {
                    Expression::Member { name_span, .. } => *name_span,
                    _ => qualifier_node.span(),
                };
                if !self.is_package_reference(source, qualifier_span) {
                    return Ok(None);
                }
                *name_span
            }
            Expression::Name => node.span(),
            _ => return Ok(None),
        };
        if let Some(case) = self.enum_case_by_value_symbol(source, lookup_span) {
            return Ok(Some(Target::EnumCase(case)));
        }
        if !matches!(
            self.reference(source, lookup_span, Namespace::Value),
            None | Some(UnitReferenceTarget::Unresolved)
        ) {
            return Ok(None);
        }
        Ok(match self.reference(source, lookup_span, Namespace::Type) {
            Some(UnitReferenceTarget::Declaration(declaration)) => self
                .signatures
                .declaration(*declaration)
                .and_then(|signature| signature.nominal())
                .map(|nominal| {
                    if self.is_constructible_nominal(source, *declaration, nominal.kind()) {
                        Target::Nominal(*declaration)
                    } else {
                        Target::Invalid
                    }
                }),
            Some(UnitReferenceTarget::External(external)) => {
                match self.environment.binding(*external) {
                    Some(ExternalTypeBinding::Intrinsic(IntrinsicTypeConstructor::Box)) => {
                        Some(Target::Box)
                    }
                    Some(ExternalTypeBinding::Intrinsic(IntrinsicTypeConstructor::Rc)) => {
                        Some(Target::Rc)
                    }
                    // SPEC-0915：`Thread` 只能由 `thread` 创建，不提供构造器；
                    // SPEC-0927：`NetHandle` 只由授权网络原语产生。
                    Some(
                        ExternalTypeBinding::Builtin(_)
                        | ExternalTypeBinding::Capability(_)
                        | ExternalTypeBinding::Intrinsic(
                            IntrinsicTypeConstructor::Thread
                            | IntrinsicTypeConstructor::Sender
                            | IntrinsicTypeConstructor::Receiver
                            | IntrinsicTypeConstructor::NetHandle
                            | IntrinsicTypeConstructor::FileHandle,
                        ),
                    ) => Some(Target::Invalid),
                    _ => None,
                }
            }
            Some(UnitReferenceTarget::Symbol(_)) | Some(UnitReferenceTarget::Symbols(_)) => {
                Some(Target::Invalid)
            }
            _ => None,
        })
    }

    pub(super) fn enum_case_by_value_symbol(
        &self,
        source: SourceUnitId,
        span: Span,
    ) -> Option<UnitSymbolId> {
        let UnitReferenceTarget::Symbol(symbol) = self.reference(source, span, Namespace::Value)?
        else {
            return None;
        };
        self.names
            .index()
            .declarations()
            .iter()
            .find_map(|declaration| {
                self.signatures
                    .declaration(declaration.id())?
                    .nominal()?
                    .enum_cases()
                    .iter()
                    .any(|case| case.value_symbol() == *symbol)
                    .then_some(*symbol)
            })
    }
}
