//! Diagnostics and recovery after ordinary call candidate selection.
use super::*;

impl BodyChecker<'_> {
    pub(super) fn has_argument_errors_since(&self, start: ArgumentCheckStart) -> bool {
        self.diagnostics[start.diagnostics..]
            .iter()
            .any(|diagnostic| diagnostic.severity() == Severity::Error)
    }

    pub(super) fn emit_call_argument_mismatch(
        &mut self,
        source: SourceUnitId,
        argument: &CallArgument,
        parameter_span: Option<Span>,
        expected: UnitTypeId,
        actual: UnitTypeId,
    ) -> Result<(), CompilationUnitTypeError> {
        let primary = self
            .file(source)
            .ast()
            .expressions()
            .get(argument.value)
            .map_err(TypeCheckingError::from)?
            .span();
        self.emit_maybe_label(
            codes::TYPE_MISMATCH,
            "expression type does not match the expected type",
            primary,
            parameter_span,
            format!(
                "expected {}, found {}",
                self.type_name(expected),
                self.type_name(actual)
            ),
        )
    }

    pub(super) fn validate_inout_argument(
        &mut self,
        source: SourceUnitId,
        argument: &CallArgument,
        parameter: &MappedParameter<UnitTypeId>,
    ) -> Result<bool, CompilationUnitTypeError> {
        let Some(marker @ ParameterModeMarker::Inout(_)) = argument.mode_marker else {
            return Ok(true);
        };
        if parameter.mode != crate::type_checking::ParameterMode::Inout
            || self.is_mutable_inout_place(source, argument.value)?
        {
            return Ok(true);
        }
        self.emit_mapping_error(MappingError::Mode {
            primary: parameter_mode_span(marker),
            parameter: parameter.span,
        })?;
        Ok(false)
    }

    pub(super) fn overload_failure(
        &mut self,
        callee_span: crate::source::Span,
        no_match: bool,
    ) -> Result<ExpressionCheck, CompilationUnitTypeError> {
        self.emit(
            if no_match {
                codes::NO_MATCHING_OVERLOAD
            } else {
                codes::AMBIGUOUS_CALL
            },
            if no_match {
                "no overload matches the call arguments"
            } else {
                "call is ambiguous between multiple overloads"
            },
            callee_span,
        )?;
        Ok(ExpressionCheck {
            ty: self.error_type(),
            falls_through: true,
        })
    }

    pub(super) fn ambiguous_overload(
        &mut self,
        callee_span: crate::source::Span,
        declarations: &[crate::source::Span],
    ) -> Result<ExpressionCheck, CompilationUnitTypeError> {
        let code = codes::catalog()?.resolve(codes::AMBIGUOUS_CALL)?;
        let mut diagnostic = Diagnostic::new(
            self.sources,
            Severity::Error,
            code,
            "call remains ambiguous after argument type checking",
            callee_span,
        )?;
        for &span in declarations {
            diagnostic.add_label(self.sources, span, "matching callable declared here")?;
        }
        self.diagnostics.push(diagnostic);
        Ok(ExpressionCheck {
            ty: self.error_type(),
            falls_through: true,
        })
    }

    pub(in crate::type_checking::compilation_unit::bodies::checker) fn emit_mapping_error(
        &mut self,
        error: MappingError,
    ) -> Result<(), CompilationUnitTypeError> {
        match error {
            MappingError::Named(primary) => self.emit(
                codes::INVALID_NAMED_ARGUMENT,
                "named argument does not map uniquely to a callable parameter",
                primary,
            ),
            MappingError::Arity(primary) => self.emit(
                codes::CALL_ARGUMENT_ARITY,
                "call must fill every parameter exactly once",
                primary,
            ),
            MappingError::Mode { primary, parameter } => self.emit_maybe_label(
                codes::CALL_ARGUMENT_MODE,
                "argument marker does not match the parameter contract",
                primary,
                parameter,
                "parameter contract declared here",
            ),
        }
    }
}
