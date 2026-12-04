//! Check the binary spelling of the trusted standard Pair construction.

use super::{super::operators::BinaryExpression, *};

impl BodyChecker<'_> {
    pub(in super::super) fn check_pair_operator(
        &mut self,
        source: SourceUnitId,
        binary: BinaryExpression,
        declaration: DeclarationId,
        expected: Option<UnitTypeId>,
        expected_span: Option<Span>,
        return_type: UnitTypeId,
    ) -> Result<ExpressionCheck, CompilationUnitTypeError> {
        let shape = self.source_construction_shape(Target::Nominal(declaration))?;
        if shape.parameters.len() != 2 || shape.type_parameters.len() != 2 {
            return Err(CompilationUnitTypeError::MissingDeclarationSymbol);
        }
        let argument = |value| {
            Ok::<_, TypeCheckingError>(CallArgument {
                span: self.file(source).ast().expressions().get(value)?.span(),
                named_prefix: None,
                mode_marker: None,
                value,
            })
        };
        let arguments = [argument(binary.left)?, argument(binary.right)?];
        let mapping = [0, 1];
        let diagnostics = self.diagnostics.len();
        let deferred = self.deferred_facts.len();
        let expression = UnitExpressionId::new(source, binary.expression);
        let Some(instance) = self.infer_construction_instance(
            expression,
            binary.operator_span,
            &[],
            &arguments,
            &mapping,
            &shape,
            expected,
            return_type,
        )?
        else {
            return Ok(ExpressionCheck {
                ty: self.error_type(),
                falls_through: arguments
                    .iter()
                    .all(|argument| self.operand_falls_through(source, argument.value)),
            });
        };
        let result_type = self.substitute_type(shape.result_template, &instance.substitutions)?;
        self.finish_construction(
            source,
            binary.expression,
            shape,
            instance,
            result_type,
            &arguments,
            &mapping,
            expected,
            expected_span,
            return_type,
            diagnostics,
            deferred,
        )
    }
}
