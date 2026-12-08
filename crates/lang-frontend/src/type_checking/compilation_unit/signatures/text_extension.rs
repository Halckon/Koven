use super::*;
use crate::type_checking::{
    CallableResultSource, IntrinsicTypeConstructor, TextExtensionBinding, TextExtensionKind,
    text_extension::{TextExtensionReturn, TextSignatureType},
};

impl SignatureCollector<'_> {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn bind_text_extension(
        &self,
        source: SourceUnitId,
        target: UnitCallableTarget,
        name: Span,
        generic: bool,
        receiver: UnitCallableReceiver,
        parameters: &[UnitCallableParameter],
        result: UnitTypeId,
        contract: CallableResultSource,
    ) -> Option<TextExtensionBinding<UnitCallableTarget, UnitTypeId>> {
        if generic
            || !matches!(target, UnitCallableTarget::Declaration(_))
            || receiver.mode() != ParameterMode::Borrow
            || self.text_signature_type(receiver.ty()) != TextSignatureType::String
            || contract != CallableResultSource::Owned
            || parameters.iter().any(|p| p.mode() != ParameterMode::Borrow)
        {
            return None;
        }
        let kind = TextExtensionKind::from_name(self.sources.slice(name).ok()?)?;
        let parameters = parameters
            .iter()
            .map(|p| self.text_signature_type(p.ty()))
            .collect::<Vec<_>>();
        if !kind.matches_signature(&parameters, self.text_extension_return(result)) {
            return None;
        }
        let source = self.inputs[source.index()].source_id();
        TextExtensionBinding::bind(
            self.environment.is_authorized_text_source(source),
            source,
            target,
            receiver.ty(),
            receiver.declaration_span(),
            kind,
        )
    }

    fn text_extension_return(&self, ty: UnitTypeId) -> TextExtensionReturn {
        if self.is_string_array(ty) {
            TextExtensionReturn::StringArray
        } else if self.is_builtin_array(ty, BuiltinType::Char) {
            TextExtensionReturn::CharArray
        } else if self
            .text_result_success(ty)
            .is_some_and(|success| self.is_string_array(success))
        {
            TextExtensionReturn::StringArrayResult
        } else if self.types.get(ty) == Some(&UnitTypeKind::Builtin(BuiltinType::Boolean)) {
            TextExtensionReturn::Boolean
        } else {
            TextExtensionReturn::Standard(self.text_signature_type(ty))
        }
    }

    fn is_string_array(&self, ty: UnitTypeId) -> bool {
        self.is_builtin_array(ty, BuiltinType::String)
    }

    /// 判断是否为元素为指定内建类型的 `Array<T>`。
    fn is_builtin_array(&self, ty: UnitTypeId, element: BuiltinType) -> bool {
        matches!(self.types.get(ty), Some(UnitTypeKind::Intrinsic {
            constructor: IntrinsicTypeConstructor::Array,
            arguments,
        }) if matches!(arguments.as_slice(), [item] if self.types.get(*item)
            == Some(&UnitTypeKind::Builtin(element))))
    }

    fn text_result_success(&self, ty: UnitTypeId) -> Option<UnitTypeId> {
        let Some(UnitTypeKind::Nominal {
            declaration,
            arguments,
        }) = self.types.get(ty)
        else {
            return None;
        };
        let [success, error] = arguments.as_slice() else {
            return None;
        };
        (Some(*declaration) == self.names.builtin_result_declaration()
            && self.is_standard_text_error(*error))
        .then_some(*success)
    }

    fn text_signature_type(&self, ty: UnitTypeId) -> TextSignatureType {
        match self.types.get(ty) {
            Some(UnitTypeKind::Nominal { .. })
                if self.text_result_success(ty).is_some_and(|success| {
                    self.types.get(success) == Some(&UnitTypeKind::Builtin(BuiltinType::String))
                }) =>
            {
                TextSignatureType::TextResult
            }
            Some(UnitTypeKind::Builtin(BuiltinType::String)) => TextSignatureType::String,
            Some(UnitTypeKind::Builtin(BuiltinType::Int)) => TextSignatureType::Int,
            Some(UnitTypeKind::Nullable(inner))
                if self.types.get(*inner) == Some(&UnitTypeKind::Builtin(BuiltinType::String)) =>
            {
                TextSignatureType::NullableString
            }
            Some(UnitTypeKind::Intrinsic {
                constructor: IntrinsicTypeConstructor::Array,
                arguments,
            }) if matches!(arguments.as_slice(), [element] if self.types.get(*element)
                == Some(&UnitTypeKind::Builtin(BuiltinType::UByte))) =>
            {
                TextSignatureType::Bytes
            }
            _ => TextSignatureType::Other,
        }
    }

    /// Resolve the error by its declaration and host authority, never by a use-site spelling.
    fn is_standard_text_error(&self, ty: UnitTypeId) -> bool {
        let Some(UnitTypeKind::Nominal {
            declaration,
            arguments,
        }) = self.types.get(ty)
        else {
            return false;
        };
        let Some(source) = self.names.index().declarations().get(declaration.index()) else {
            return false;
        };
        arguments.is_empty()
            && source.name() == "TextError"
            && self
                .environment
                .is_authorized_text_source(source.name_span().source_id())
            && self
                .nominals
                .get(declaration)
                .is_some_and(|n| n.kind() == NominalKind::EnumClass)
    }
}
