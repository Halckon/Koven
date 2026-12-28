//! SPEC-0197 compilation-unit 顶层 variable/constant initializer 类型检查。

use crate::{
    ast::TypeRefId,
    diagnostic::codes,
    name_resolution::{DeclarationId, SourceUnitId, SymbolKind, UnitSymbolId},
    parser::{Item, VariableKind},
    source::Span,
    type_checking::{
        BuiltinType, DeferredReason, TypeCheckingError, UnitExpressionId, UnitTypeId, UnitTypeKind,
        constant_value::accepts_constant_type,
    },
};

use super::{BodyChecker, CompilationUnitTypeError};

impl BodyChecker<'_> {
    pub(super) fn check_top_level_initializer(
        &mut self,
        declaration: DeclarationId,
        source: SourceUnitId,
        item: &Item,
        item_span: Span,
    ) -> Result<(), CompilationUnitTypeError> {
        let (type_ref, initializer) = match item {
            Item::Variable {
                type_ref,
                initializer,
                ..
            }
            | Item::Constant {
                type_ref,
                initializer,
                ..
            } => (*type_ref, *initializer),
            _ => return Err(CompilationUnitTypeError::MissingDeclarationSymbol),
        };
        if let Item::Variable { kind, .. } = item {
            // Guide v0.46: top-level values are `const val` only. The initializer is still
            // checked below so later diagnostics recover, but the unit cannot validate.
            let keyword = self.top_level_variable_keyword(item_span, *kind)?;
            self.emit(
                codes::UNSUPPORTED_TOP_LEVEL_RUNTIME_VALUE,
                "top-level runtime values are not supported; use `const val` or construct the value in `main` and pass it as an argument",
                keyword,
            )?;
        }
        let signature = self
            .signatures
            .declaration(declaration)
            .cloned()
            .ok_or(CompilationUnitTypeError::MissingDeclarationSymbol)?;
        self.check_value_initializer(source, signature.symbol(), type_ref, initializer)
    }

    pub(super) fn check_value_initializer(
        &mut self,
        source: SourceUnitId,
        symbol: UnitSymbolId,
        type_ref: Option<TypeRefId>,
        initializer: crate::ast::ExpressionId,
    ) -> Result<(), CompilationUnitTypeError> {
        if self.constant_prechecked.contains(&symbol) {
            return Ok(());
        }
        let constant = self.names.source_units()[source.index()]
            .resolution()
            .symbols()[symbol.symbol().index()]
        .kind()
            == SymbolKind::Constant;
        let ordinary_ok =
            self.check_value_initializer_type(source, symbol, type_ref, initializer, constant)?;
        if ordinary_ok && constant {
            self.qualify_constant_initializer(
                symbol,
                type_ref,
                UnitExpressionId::new(source, initializer),
            )?;
        }
        Ok(())
    }

    pub(super) fn check_value_initializer_type(
        &mut self,
        source: SourceUnitId,
        symbol: UnitSymbolId,
        type_ref: Option<TypeRefId>,
        initializer: crate::ast::ExpressionId,
        constant: bool,
    ) -> Result<bool, CompilationUnitTypeError> {
        let expected = type_ref
            .map(|_| {
                self.signatures
                    .symbol_type(symbol)
                    .ok_or(CompilationUnitTypeError::MissingDeclarationSymbol)
            })
            .transpose()?;
        let expected_span = type_ref
            .map(|type_ref| self.top_level_type_ref_span(source, type_ref))
            .transpose()?;

        self.flow_facts.clear();
        self.flow_versions.clear();
        self.current_return_span = None;
        let return_type = self.error_type();
        let before = self.diagnostics.len();
        // Any and Any? are not constant types. Do not let an expected runtime
        // Any representation hide their annotation diagnostic with a spurious
        // initializer mismatch. Still check the initializer for independent errors.
        let contextual = expected.filter(|ty| !constant || !self.is_universal_annotation(*ty));
        let result = self.check_expression(
            source,
            initializer,
            contextual,
            expected_span.filter(|_| contextual.is_some()),
            return_type,
        )?;
        self.record_symbol_type(symbol, expected.unwrap_or(result.ty));
        Ok(self.diagnostics.len() == before)
    }

    fn is_universal_annotation(&self, ty: UnitTypeId) -> bool {
        let types = self.signatures.types();
        let inner = match types.get(ty) {
            Some(UnitTypeKind::Nullable(inner)) => *inner,
            _ => ty,
        };
        matches!(
            types.get(inner),
            Some(
                UnitTypeKind::Builtin(BuiltinType::Any)
                    | UnitTypeKind::Deferred(DeferredReason::AnyValueRepresentation)
            )
        )
    }

    pub(super) fn qualify_constant_initializer(
        &mut self,
        symbol: UnitSymbolId,
        type_ref: Option<TypeRefId>,
        root: UnitExpressionId,
    ) -> Result<(), CompilationUnitTypeError> {
        let source = root.source_unit();
        let expected_span = type_ref
            .map(|type_ref| self.top_level_type_ref_span(source, type_ref))
            .transpose()?;
        if expected_span.is_some_and(|annotation| self.signature_error_in(annotation)) {
            return Ok(());
        }
        // An inferred type can depend on the failed declaration. An
        // explicit type annotation keeps its own qualification check.
        if type_ref.is_none() && self.constant_recovery_nodes.contains_key(&symbol) {
            return self.check_constant_expression(symbol, root);
        }
        let ty = self.parts.symbol_types[&symbol];
        if self.constant_type_has_error(ty) {
            return Ok(());
        }
        if !self.constant_type_is_allowed(ty) {
            let span = match expected_span {
                Some(span) => span,
                None => self
                    .file(source)
                    .ast()
                    .expressions()
                    .get(root.expression())
                    .map_err(TypeCheckingError::from)?
                    .span(),
            };
            self.emit(
                codes::INVALID_CONSTANT_TYPE,
                "constant type must be Boolean, an integer, Float, Double, Char, or String",
                span,
            )?;
        } else {
            self.check_constant_expression(symbol, root)?;
        }
        Ok(())
    }

    pub(super) fn constant_type_is_allowed(&self, ty: UnitTypeId) -> bool {
        match self.signatures.types().get(ty) {
            Some(UnitTypeKind::Error) => true,
            Some(UnitTypeKind::Deferred(reason)) => {
                *reason != DeferredReason::AnyValueRepresentation
            }
            Some(UnitTypeKind::Builtin(ty)) => accepts_constant_type(*ty),
            _ => false,
        }
    }

    /// Recovery types can carry an upstream Error through a cross-file constant reference.
    fn constant_type_has_error(&self, root: UnitTypeId) -> bool {
        let mut pending = vec![root];
        let mut visited = std::collections::BTreeSet::new();
        while let Some(ty) = pending.pop() {
            if !visited.insert(ty) {
                continue;
            }
            match self.signatures.types().get(ty) {
                Some(UnitTypeKind::Error) | None => return true,
                Some(UnitTypeKind::Nullable(inner) | UnitTypeKind::StaticSelf(inner)) => {
                    pending.push(*inner)
                }
                Some(
                    UnitTypeKind::Nominal { arguments, .. }
                    | UnitTypeKind::Intrinsic { arguments, .. },
                ) => pending.extend(arguments),
                Some(UnitTypeKind::Function {
                    parameters,
                    return_type,
                    ..
                }) => {
                    pending.push(*return_type);
                    pending.extend(parameters.iter().map(|parameter| parameter.ty()));
                }
                Some(UnitTypeKind::EnumCase { root, .. }) => pending.push(*root),
                _ => {}
            }
        }
        false
    }

    /// `val`/`var` 关键字范围：未包裹的 Variable item 恰好从该关键字开始。
    fn top_level_variable_keyword(
        &self,
        item_span: Span,
        kind: VariableKind,
    ) -> Result<Span, CompilationUnitTypeError> {
        let length = match kind {
            VariableKind::Val | VariableKind::Var => 3,
            VariableKind::BorrowVal(marker) | VariableKind::BorrowVar(marker) => {
                return Ok(marker);
            }
        };
        self.sources
            .span(
                item_span.source_id(),
                item_span.start(),
                item_span.start() + length,
            )
            .map_err(TypeCheckingError::from)
            .map_err(CompilationUnitTypeError::from)
    }

    // Signature resolution may preserve the outer type of an invalid annotation.
    pub(super) fn signature_error_in(&self, annotation: Span) -> bool {
        self.signatures.diagnostics().iter().any(|diagnostic| {
            let span = diagnostic.primary_span();
            span.source_id() == annotation.source_id()
                && annotation.start() <= span.start()
                && span.end() <= annotation.end()
        })
    }

    pub(super) fn top_level_type_ref_span(
        &self,
        source: SourceUnitId,
        type_ref: TypeRefId,
    ) -> Result<Span, CompilationUnitTypeError> {
        self.file(source)
            .ast()
            .type_refs()
            .get(type_ref)
            .map(|node| node.span())
            .map_err(TypeCheckingError::from)
            .map_err(CompilationUnitTypeError::from)
    }
}
