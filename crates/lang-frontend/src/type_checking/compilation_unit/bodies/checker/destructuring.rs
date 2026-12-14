//! SPEC-0197 compilation-unit 局部 value-class 结构化解构。

use std::collections::BTreeMap;

use crate::{
    ast::{ExpressionId, StatementId},
    diagnostic::codes,
    name_resolution::{Namespace, SourceUnitId, UnitSymbolId},
    parser::NameMarker,
    source::Span,
    type_checking::{
        BuiltinType, CompilationUnitTypeError, Copyability, DeferredReason, DestructuringMode,
        NominalKind, UnitDestructuringComponent, UnitDestructuringDescriptor, UnitExpressionId,
        UnitStatementId, UnitTypeId, UnitTypeKind,
    },
};

use super::{BodyChecker, ExpressionCheck};

impl BodyChecker<'_> {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn check_local_destructuring(
        &mut self,
        source: SourceUnitId,
        statement: StatementId,
        bindings: &[NameMarker],
        left_paren_span: Span,
        right_paren_span: Option<Span>,
        initializer: ExpressionId,
        return_type: UnitTypeId,
    ) -> Result<ExpressionCheck, CompilationUnitTypeError> {
        let deferred = self.deferred_facts.len();
        let checked = self.check_expression(source, initializer, None, None, return_type)?;
        let pending_exit = self.has_pending_expression_exit(source, initializer, checked)?;
        self.note_pending_statement_exit(source, statement, pending_exit);
        let source_type = checked.ty;
        let result = ExpressionCheck {
            ty: self.builtin(BuiltinType::Unit),
            falls_through: checked.falls_through,
        };
        let UnitTypeKind::Nominal {
            declaration,
            arguments,
        } = self
            .signatures
            .types()
            .get(source_type)
            .cloned()
            .unwrap_or(UnitTypeKind::Error)
        else {
            // Guide v0.73/v0.74 (SPEC-0923/0924): builtin, literal, nullable and function
            // sources have no component to match; reject instead of deferring to L0165.
            let componentless = self.componentless_source(source_type);
            if let Some(label) = componentless {
                self.report_componentless_destructuring(
                    source,
                    left_paren_span,
                    right_paren_span,
                    initializer,
                    label,
                )?;
            }
            let fallback = if self.is_error(source_type) || componentless.is_some() {
                self.error_type()
            } else {
                self.deferred_type(DeferredReason::Destructuring)
            };
            for &binding in bindings {
                self.set_marker_symbol(source, binding, fallback);
            }
            return Ok(result);
        };
        let Some(nominal) = self
            .signatures
            .declaration(declaration)
            .and_then(|signature| signature.nominal())
            .cloned()
        else {
            return Err(CompilationUnitTypeError::MissingDeclarationSymbol);
        };
        if nominal.kind() != NominalKind::ValueClass {
            let deferred = self.deferred_type(DeferredReason::Destructuring);
            for &binding in bindings {
                self.set_marker_symbol(source, binding, deferred);
            }
            return Ok(result);
        }

        let substitutions = nominal
            .type_parameters()
            .iter()
            .copied()
            .zip(arguments)
            .collect::<BTreeMap<_, _>>();
        let component_types = nominal
            .fields()
            .iter()
            .map(|field| self.substitute_type(field.ty(), &substitutions))
            .collect::<Result<Vec<_>, _>>()?;
        let initializer = UnitExpressionId::new(source, initializer);
        let (copyability, pending_fields) = self.copyability_and_pending_fields(source_type);
        let pending = pending_fields
            || self.storage_value_is_pending(initializer)
            || self.replacement_value_pending(initializer, source_type, deferred);
        let declaration_span = self.names.index().declarations()[declaration.index()].name_span();
        let matches = crate::type_checking::destructuring::local_field_matches(
            self.sources,
            bindings,
            nominal.fields().iter().map(|field| field.name()),
        )?;
        let private_pattern = matches.iter().any(|(_, index)| {
            index.is_some_and(|index| {
                self.member_access_error(source, declaration, nominal.fields()[index].visibility())
                    .is_some()
            })
        });
        let mut typed_components = vec![None; component_types.len()];
        let mut markers_valid = matches.len() == bindings.len();
        for (span, index) in matches {
            let Some(symbol) = self.symbol_at(source, span, Namespace::Value) else {
                markers_valid = false;
                continue;
            };
            let Some(index) = index else {
                markers_valid = false;
                let error = self.error_type();
                self.record_symbol_type(symbol, error);
                self.set_immutable_binding_pending(symbol, false);
                self.emit_maybe_label(
                    codes::UNRESOLVED_NAME,
                    "unknown value class destructuring field",
                    span,
                    Some(declaration_span),
                    "field must be declared by this value class",
                )?;
                continue;
            };
            let field = &nominal.fields()[index];
            if let Some((code, message)) =
                self.member_access_error(source, declaration, field.visibility())
            {
                self.emit_member_access_error(code, message, span, field.span())?;
            }
            if private_pattern {
                // No binding receives a value when the complete split is inaccessible.
                let error = self.error_type();
                self.record_symbol_type(symbol, error);
                self.set_immutable_binding_pending(symbol, false);
                continue;
            }
            let ty = component_types[index];
            self.record_symbol_type(symbol, ty);
            self.set_immutable_binding_pending(symbol, pending);
            markers_valid &= typed_components[index]
                .replace(UnitDestructuringComponent::new(symbol, ty))
                .is_none();
        }

        if bindings.len() != component_types.len() {
            let end = right_paren_span.map_or(left_paren_span.end(), |span| span.end());
            let pattern = self
                .sources
                .span(left_paren_span.source_id(), left_paren_span.start(), end)
                .map_err(crate::type_checking::TypeCheckingError::from)?;
            self.emit_maybe_label(
                codes::DESTRUCTURING_ARITY,
                "value class destructuring must bind every component exactly once",
                pattern,
                Some(declaration_span),
                format!("expected {} bindings", component_types.len()),
            )?;
        } else if markers_valid && !private_pattern && !pending {
            let mode = match copyability {
                Copyability::Copyable => Some(DestructuringMode::Copy),
                Copyability::MoveOnly => Some(DestructuringMode::Consume),
                Copyability::Unknown | Copyability::Error => None,
            };
            if let Some(mode) = mode {
                self.parts
                    .destructurings
                    .push(UnitDestructuringDescriptor::new(
                        UnitStatementId::new(source, statement),
                        source_type,
                        mode,
                        typed_components.into_iter().flatten().collect(),
                        self.body_path_reachable && pending_exit,
                    ));
            }
        }

        Ok(result)
    }

    pub(super) fn substitute_type(
        &mut self,
        ty: UnitTypeId,
        substitutions: &BTreeMap<UnitSymbolId, UnitTypeId>,
    ) -> Result<UnitTypeId, CompilationUnitTypeError> {
        super::type_graph::substitute(
            self.signatures.types_mut(),
            ty,
            substitutions,
            &mut BTreeMap::new(),
        )
    }

    /// Sources that can never supply destructuring components, with the label text for
    /// L0172. Intrinsic containers, type parameters, enum cases and non-value-class
    /// nominals depend on general `componentN()` selection and stay deferred.
    fn componentless_source(&self, ty: UnitTypeId) -> Option<&'static str> {
        match self.signatures.types().get(ty)? {
            UnitTypeKind::Builtin(BuiltinType::Nothing) => {
                Some("this initializer never produces a value")
            }
            UnitTypeKind::Builtin(_)
            | UnitTypeKind::IntegerLiteral(_)
            | UnitTypeKind::Nullable(_)
            | UnitTypeKind::Function { .. } => Some("this value has no components to destructure"),
            _ => None,
        }
    }

    /// L0172: primary is the destructuring pattern, the label is the initializer.
    fn report_componentless_destructuring(
        &mut self,
        source: SourceUnitId,
        left_paren_span: Span,
        right_paren_span: Option<Span>,
        initializer: ExpressionId,
        label_message: &'static str,
    ) -> Result<(), CompilationUnitTypeError> {
        let end = right_paren_span.map_or(left_paren_span.end(), |span| span.end());
        let pattern = self
            .sources
            .span(left_paren_span.source_id(), left_paren_span.start(), end)
            .map_err(crate::type_checking::TypeCheckingError::from)?;
        let label = self
            .file(source)
            .ast()
            .expressions()
            .get(initializer)
            .ok()
            .map(|node| node.span());
        self.emit_maybe_label(
            codes::DESTRUCTURING_WITHOUT_COMPONENTS,
            "destructuring source has no components",
            pattern,
            label,
            label_message,
        )
    }
}
