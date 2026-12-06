//! SPEC-0197 compilation-unit 源码 nominal 与 enum case construction。

use std::collections::{BTreeMap, BTreeSet};

use crate::{
    ast::{ExpressionId, TypeRefId},
    diagnostic::codes,
    name_resolution::{DeclarationId, Namespace, SourceUnitId, UnitReferenceTarget, UnitSymbolId},
    parser::{CallArgument, Expression},
    source::Span,
    type_checking::{
        CompilationUnitTypeError, ExternalTypeBinding, IntrinsicTypeConstructor, NominalKind,
        ParameterMode, TypeCheckingError, UnitConstructionArgumentDescriptor,
        UnitConstructionDescriptor, UnitConstructionInstanceKey, UnitConstructionTarget,
        UnitExpressionId, UnitFieldSignature, UnitTypeId, UnitTypeKind,
        argument_mapping::{MappedParameter, map_arguments},
    },
};

use super::{BodyChecker, ExpressionCheck, ExpressionExpected};

use super::call_operand_flow::CallOperandFlow;
use bounds::BoundCheck;

mod bounds;
mod intrinsic;
mod pair;

#[derive(Clone, Copy)]
enum Target {
    Nominal(DeclarationId),
    EnumCase(UnitSymbolId),
    Box,
    Rc,
    Invalid,
}

#[derive(Clone)]
struct Shape {
    target: UnitConstructionTarget,
    root: DeclarationId,
    parameters: Vec<UnitFieldSignature>,
    type_parameters: Vec<UnitSymbolId>,
    result_template: UnitTypeId,
}

struct ConstructionInstance {
    arguments: Vec<UnitTypeId>,
    substitutions: BTreeMap<UnitSymbolId, UnitTypeId>,
    pending_bounds: bool,
}

impl BodyChecker<'_> {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn check_source_construction_call(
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
        let Some(target) = self.construction_target(source, callee)? else {
            return Ok(None);
        };
        let callee_span = self
            .file(source)
            .ast()
            .expressions()
            .get(callee)
            .map_err(TypeCheckingError::from)?
            .span();
        if matches!(target, Target::Invalid) {
            if let Some(check) = self.check_char_construction(
                source,
                expression,
                callee,
                callee_span,
                type_arguments,
                arguments,
                return_type,
            )? {
                return Ok(Some(check));
            }
            self.check_construction_operands(source, arguments, return_type)?;
            self.emit(
                codes::INVALID_CONSTRUCTION_TARGET,
                "this type identity cannot be constructed",
                callee_span,
            )?;
            return Ok(Some(ExpressionCheck {
                ty: self.error_type(),
                falls_through: self.call_operands_fall_through(source, callee, arguments)?,
            }));
        }
        if matches!(target, Target::Box | Target::Rc) {
            let expected = expectation
                .map(|expected| expected.resolve(self))
                .transpose()?;
            return self
                .check_intrinsic_construction(
                    source,
                    expression,
                    call_span,
                    callee_span,
                    type_arguments,
                    arguments,
                    target,
                    expected,
                    expected_span,
                    return_type,
                )
                .map(Some);
        }
        let shape = self.source_construction_shape(target)?;
        if shape.parameters.is_empty() && matches!(target, Target::EnumCase(_)) {
            return Ok(None);
        }
        let mapped = shape
            .parameters
            .iter()
            .map(|parameter| MappedParameter {
                name: Some(parameter.name().to_owned()),
                mode: ParameterMode::Value,
                ty: parameter.ty(),
                span: Some(parameter.span()),
            })
            .collect::<Vec<_>>();
        let mapping =
            match map_arguments(self.sources, &mapped, arguments, call_span, |argument| {
                Ok(self.is_syntactic_place(source, argument))
            })? {
                Ok(mapping) => mapping,
                Err(error) => {
                    self.emit_mapping_error(error)?;
                    self.check_rejected_construction_operands(
                        source,
                        type_arguments,
                        arguments,
                        return_type,
                    )?;
                    return Ok(Some(ExpressionCheck {
                        ty: self.error_type(),
                        falls_through: self
                            .call_operands_fall_through(source, callee, arguments)?,
                    }));
                }
            };
        // Resolve an explicit Result constructor before applying the Unit-lambda discard rule.
        let expected = expectation
            .filter(|expected| {
                !matches!(expected, ExpressionExpected::UnitLambdaTail(_))
                    || !self.is_builtin_result_value(shape.result_template)
            })
            .map(|expected| expected.resolve(self))
            .transpose()?;
        let diagnostics = self.diagnostics.len();
        let deferred = self.deferred_facts.len();
        let Some(instance) = self.infer_construction_instance(
            UnitExpressionId::new(source, expression),
            callee_span,
            type_arguments,
            arguments,
            &mapping,
            &shape,
            expected,
            return_type,
        )?
        else {
            return Ok(Some(ExpressionCheck {
                ty: self.error_type(),
                falls_through: self.call_operands_fall_through(source, callee, arguments)?,
            }));
        };
        let result_type = self.substitute_type(shape.result_template, &instance.substitutions)?;
        self.finish_construction(
            source,
            expression,
            shape,
            instance,
            result_type,
            arguments,
            &mapping,
            expected,
            expected_span,
            return_type,
            diagnostics,
            deferred,
        )
        .map(Some)
    }

    pub(super) fn check_bare_enum_construction(
        &mut self,
        source: SourceUnitId,
        expression: ExpressionId,
        reference_span: Span,
        expectation: Option<ExpressionExpected<'_>>,
        expected_span: Option<Span>,
    ) -> Result<Option<ExpressionCheck>, CompilationUnitTypeError> {
        let Some(case) = self.enum_case_by_value_symbol(source, reference_span) else {
            return Ok(None);
        };
        let shape = self.source_construction_shape(Target::EnumCase(case))?;
        if !shape.parameters.is_empty() {
            self.emit_maybe_label(
                codes::CALL_ARGUMENT_ARITY,
                "enum case constructor requires payload arguments",
                reference_span,
                Some(self.unit_symbol_span(case)?),
                "enum case declared here",
            )?;
            return Ok(Some(self.failed_construction()));
        }
        let expected = expectation
            .map(|expected| expected.resolve(self))
            .transpose()?;
        let Some(instance) =
            self.infer_empty_construction_instance(reference_span, &shape, expected)?
        else {
            return Ok(Some(self.failed_construction()));
        };
        let result_type = self.substitute_type(shape.result_template, &instance.substitutions)?;
        let expression_span = self
            .file(source)
            .ast()
            .expressions()
            .get(expression)
            .map_err(TypeCheckingError::from)?
            .span();
        if !self.validate_construction_result(
            result_type,
            expected,
            expression_span,
            expected_span,
        )? {
            return Ok(Some(self.failed_construction()));
        }
        let expression = UnitExpressionId::new(source, expression);
        if instance.pending_bounds {
            self.note_pending_storage_value(expression, result_type);
            return Ok(Some(ExpressionCheck {
                ty: result_type,
                falls_through: true,
            }));
        }
        self.parts.constructions.push(UnitConstructionDescriptor {
            expression,
            instance: UnitConstructionInstanceKey {
                target: shape.target,
                type_arguments: instance.arguments,
            },
            result_type,
            arguments: Vec::new(),
        });
        Ok(Some(ExpressionCheck {
            ty: result_type,
            falls_through: true,
        }))
    }

    fn construction_target(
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
                    if matches!(nominal.kind(), NominalKind::Class | NominalKind::ValueClass) {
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
                    Some(ExternalTypeBinding::Builtin(_) | ExternalTypeBinding::Capability(_)) => {
                        Some(Target::Invalid)
                    }
                    _ => None,
                }
            }
            Some(UnitReferenceTarget::Symbol(_)) | Some(UnitReferenceTarget::Symbols(_)) => {
                Some(Target::Invalid)
            }
            _ => None,
        })
    }

    fn enum_case_by_value_symbol(&self, source: SourceUnitId, span: Span) -> Option<UnitSymbolId> {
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

    fn source_construction_shape(&self, target: Target) -> Result<Shape, CompilationUnitTypeError> {
        match target {
            Target::Nominal(declaration) => {
                let nominal = self
                    .signatures
                    .declaration(declaration)
                    .and_then(|item| item.nominal())
                    .ok_or(CompilationUnitTypeError::MissingDeclarationSymbol)?;
                Ok(Shape {
                    target: UnitConstructionTarget::Nominal(declaration),
                    root: declaration,
                    parameters: nominal.fields().to_vec(),
                    type_parameters: nominal.type_parameters().to_vec(),
                    result_template: nominal.ty(),
                })
            }
            Target::EnumCase(symbol) => self
                .names
                .index()
                .declarations()
                .iter()
                .find_map(|declaration| {
                    let nominal = self.signatures.declaration(declaration.id())?.nominal()?;
                    let case = nominal
                        .enum_cases()
                        .iter()
                        .find(|case| case.value_symbol() == symbol)?;
                    let UnitTypeKind::EnumCase { root, .. } =
                        self.signatures.types().get(case.case_type())?
                    else {
                        return None;
                    };
                    Some(Shape {
                        target: UnitConstructionTarget::EnumCase(symbol),
                        root: declaration.id(),
                        parameters: case.payloads().to_vec(),
                        type_parameters: nominal.type_parameters().to_vec(),
                        result_template: *root,
                    })
                })
                .ok_or(CompilationUnitTypeError::MissingDeclarationSymbol),
            Target::Box | Target::Rc | Target::Invalid => {
                unreachable!("intrinsic or invalid construction has no source shape")
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn infer_construction_instance(
        &mut self,
        expression: UnitExpressionId,
        callee_span: Span,
        type_refs: &[TypeRefId],
        arguments: &[CallArgument],
        mapping: &[usize],
        shape: &Shape,
        expected: Option<UnitTypeId>,
        return_type: UnitTypeId,
    ) -> Result<Option<ConstructionInstance>, CompilationUnitTypeError> {
        let source = expression.source_unit();
        let mut substitutions = BTreeMap::new();
        let mut origins = BTreeMap::new();
        let mut recovering_type_arguments = false;
        if !type_refs.is_empty() {
            if type_refs.len() != shape.type_parameters.len() {
                self.emit(
                    codes::TYPE_ARGUMENT_ARITY,
                    "constructor type argument count does not match its declaration",
                    callee_span,
                )?;
                self.check_construction_operands(source, arguments, return_type)?;
                return Ok(None);
            }
            for (&parameter, &type_ref) in shape.type_parameters.iter().zip(type_refs) {
                let actual = self.resolve_body_type_ref(source, type_ref)?;
                recovering_type_arguments |= self.construction_type_contains_poison(actual);
                substitutions.insert(parameter, actual);
                origins.insert(
                    parameter,
                    self.file(source)
                        .ast()
                        .type_refs()
                        .get(type_ref)
                        .map_err(TypeCheckingError::from)?
                        .span(),
                );
            }
        } else if !shape.type_parameters.is_empty() {
            if let Some(parameter) = self.add_expected_construction_arguments(
                shape,
                expected,
                callee_span,
                &mut substitutions,
                &mut origins,
            )? {
                let rejected = self.reject_construction_inference(callee_span, parameter)?;
                self.check_construction_operands(source, arguments, return_type)?;
                return Ok(rejected);
            }
            if !shape
                .type_parameters
                .iter()
                .all(|parameter| substitutions.contains_key(parameter))
            {
                let parameter_set = shape
                    .type_parameters
                    .iter()
                    .copied()
                    .collect::<BTreeSet<_>>();
                let mut poisoned = false;
                let mut partial_operands = Vec::new();
                let mut flow = CallOperandFlow::new(self.tracks_pending_call_flow());
                for (argument_index, argument) in arguments.iter().enumerate() {
                    if self.is_lambda_syntax(source, argument.value) {
                        continue;
                    }
                    let actual = flow
                        .check(self, source, argument.value, None, None, return_type)?
                        .ty;
                    let template = shape.parameters[mapping[argument_index]].ty();
                    let span = self
                        .file(source)
                        .ast()
                        .expressions()
                        .get(argument.value)
                        .map_err(TypeCheckingError::from)?
                        .span();
                    if self.construction_type_contains_poison(actual) {
                        poisoned = true;
                        if self.contains_unresolved_call_type(actual) {
                            partial_operands.push((template, actual, span));
                        }
                        continue;
                    }
                    let actual = self.widen_inferred_storage_type(actual);
                    if let Err(parameter) = self.infer_unit_type_arguments(
                        template,
                        actual,
                        &parameter_set,
                        &mut substitutions,
                        &mut origins,
                        span,
                    ) {
                        let rejected =
                            self.reject_construction_inference(callee_span, parameter)?;
                        self.check_construction_operands(source, arguments, return_type)?;
                        return Ok(rejected);
                    }
                }
                if poisoned {
                    if !partial_operands.is_empty()
                        && self
                            .add_expected_construction_arguments(
                                shape,
                                expected,
                                callee_span,
                                &mut substitutions,
                                &mut origins,
                            )?
                            .is_none()
                    {
                        self.check_recovered_operand_bounds(
                            partial_operands,
                            &parameter_set,
                            &substitutions,
                            &origins,
                            callee_span,
                        )?;
                    }
                    self.check_construction_operands(source, arguments, return_type)?;
                    return Ok(None);
                }
                if let Some(&parameter) = shape
                    .type_parameters
                    .iter()
                    .find(|parameter| !substitutions.contains_key(parameter))
                {
                    let rejected = self.reject_construction_inference(callee_span, parameter)?;
                    self.check_construction_operands(source, arguments, return_type)?;
                    return Ok(rejected);
                }
            }
        } else if !type_refs.is_empty() {
            self.emit(
                codes::TYPE_ARGUMENT_ARITY,
                "constructor does not accept type arguments",
                callee_span,
            )?;
            self.check_construction_operands(source, arguments, return_type)?;
            return Ok(None);
        }
        let bounds = self.check_construction_bounds(
            &shape.type_parameters,
            &substitutions,
            &origins,
            callee_span,
            recovering_type_arguments,
        )?;
        if recovering_type_arguments || bounds == BoundCheck::Rejected {
            self.check_construction_operands(source, arguments, return_type)?;
            return Ok(None);
        }
        if !self.construction_storage_satisfied(
            shape,
            &substitutions,
            &origins,
            callee_span,
            Some(expression),
        )? {
            let error = self.error_type();
            let mut flow = CallOperandFlow::new(self.tracks_pending_call_flow());
            for argument in arguments {
                flow.check(self, source, argument.value, Some(error), None, return_type)?;
            }
            return Ok(None);
        }
        Ok(Some(ConstructionInstance {
            arguments: shape
                .type_parameters
                .iter()
                .map(|parameter| substitutions[parameter])
                .collect(),
            substitutions,
            pending_bounds: bounds == BoundCheck::Pending,
        }))
    }

    fn infer_empty_construction_instance(
        &mut self,
        span: Span,
        shape: &Shape,
        expected: Option<UnitTypeId>,
    ) -> Result<Option<ConstructionInstance>, CompilationUnitTypeError> {
        let mut substitutions = BTreeMap::new();
        let mut origins = BTreeMap::new();
        if let Some(parameter) = self.add_expected_construction_arguments(
            shape,
            expected,
            span,
            &mut substitutions,
            &mut origins,
        )? {
            return self.reject_construction_inference(span, parameter);
        }
        if let Some(&parameter) = shape
            .type_parameters
            .iter()
            .find(|parameter| !substitutions.contains_key(parameter))
        {
            return self.reject_construction_inference(span, parameter);
        }
        let bounds = self.check_construction_bounds(
            &shape.type_parameters,
            &substitutions,
            &origins,
            span,
            false,
        )?;
        if bounds == BoundCheck::Rejected {
            return Ok(None);
        }
        if !self.construction_storage_satisfied(shape, &substitutions, &origins, span, None)? {
            return Ok(None);
        }
        Ok(Some(ConstructionInstance {
            arguments: shape
                .type_parameters
                .iter()
                .map(|parameter| substitutions[parameter])
                .collect(),
            substitutions,
            pending_bounds: bounds == BoundCheck::Pending,
        }))
    }

    fn add_expected_construction_arguments(
        &self,
        shape: &Shape,
        expected: Option<UnitTypeId>,
        origin: Span,
        substitutions: &mut BTreeMap<UnitSymbolId, UnitTypeId>,
        origins: &mut BTreeMap<UnitSymbolId, Span>,
    ) -> Result<Option<UnitSymbolId>, CompilationUnitTypeError> {
        if self.candidate_local_expected {
            return Ok(None);
        }
        let expected = expected.map(|ty| match self.signatures.types().get(ty) {
            Some(UnitTypeKind::Nullable(inner)) => *inner,
            _ => ty,
        });
        let Some(UnitTypeKind::Nominal {
            declaration,
            arguments,
        }) = expected.and_then(|ty| self.signatures.types().get(ty))
        else {
            return Ok(None);
        };
        if *declaration != shape.root
            || arguments.len() != shape.type_parameters.len()
            || !arguments
                .iter()
                .all(|argument| self.complete_construction_expected(*argument))
        {
            return Ok(None);
        }
        for (&parameter, &actual) in shape.type_parameters.iter().zip(arguments) {
            if let Some(previous) = substitutions.insert(parameter, actual)
                && previous != actual
            {
                substitutions.remove(&parameter);
                return Ok(Some(parameter));
            }
            origins.entry(parameter).or_insert(origin);
        }
        Ok(None)
    }

    fn construction_storage_satisfied(
        &mut self,
        shape: &Shape,
        substitutions: &BTreeMap<UnitSymbolId, UnitTypeId>,
        origins: &BTreeMap<UnitSymbolId, Span>,
        fallback: Span,
        expression: Option<UnitExpressionId>,
    ) -> Result<bool, CompilationUnitTypeError> {
        let arguments = shape
            .type_parameters
            .iter()
            .map(|parameter| substitutions[parameter])
            .collect::<Vec<_>>();
        if let Some(parameter) = self.invalid_nominal_storage_argument(shape.root, &arguments) {
            let diagnostic = self.diagnostics.len();
            self.emit_maybe_label(
                codes::INVALID_CONTAINER_ELEMENT,
                "type argument cannot satisfy instantiated storage requirements",
                origins.get(&parameter).copied().unwrap_or(fallback),
                Some(self.unit_symbol_span(parameter)?),
                "stored type parameter declared here",
            )?;
            if let Some(expression) = expression
                && !self.storage_recovery_scopes.is_empty()
                && let Some(instance) = self.signatures.types().find(&UnitTypeKind::Nominal {
                    declaration: shape.root,
                    arguments,
                })
                && let Some(&origin) = self
                    .storage_recovery_scopes
                    .iter()
                    .rev()
                    .find_map(|scope| scope.get(&instance))
            {
                self.note_repeated_storage_error(expression, diagnostic, origin);
            }
            return Ok(false);
        }
        Ok(true)
    }

    fn reject_construction_inference<T>(
        &mut self,
        primary: Span,
        parameter: UnitSymbolId,
    ) -> Result<Option<T>, CompilationUnitTypeError> {
        self.emit_maybe_label(
            codes::CONSTRUCTION_INFERENCE,
            "constructor type arguments cannot be inferred completely and consistently",
            primary,
            Some(self.unit_symbol_span(parameter)?),
            "unresolved or conflicting constructor type parameter declared here",
        )?;
        Ok(None)
    }

    pub(super) fn construction_type_contains_poison(&self, ty: UnitTypeId) -> bool {
        fn contains(
            checker: &BodyChecker<'_>,
            ty: UnitTypeId,
            active: &mut BTreeSet<UnitTypeId>,
        ) -> bool {
            if !active.insert(ty) {
                return false;
            }
            let result = match checker.signatures.types().get(ty) {
                Some(UnitTypeKind::Error | UnitTypeKind::Deferred(_)) | None => true,
                Some(UnitTypeKind::Nullable(inner)) => contains(checker, *inner, active),
                Some(UnitTypeKind::Function {
                    parameters,
                    return_type,
                    ..
                }) => {
                    parameters
                        .iter()
                        .any(|parameter| contains(checker, parameter.ty(), active))
                        || contains(checker, *return_type, active)
                }
                Some(
                    UnitTypeKind::Nominal { arguments, .. }
                    | UnitTypeKind::Intrinsic { arguments, .. },
                ) => arguments
                    .iter()
                    .any(|argument| contains(checker, *argument, active)),
                Some(UnitTypeKind::EnumCase { root, .. }) => contains(checker, *root, active),
                Some(
                    UnitTypeKind::Builtin(_)
                    | UnitTypeKind::TypeParameter(_)
                    | UnitTypeKind::StaticSelf(_)
                    | UnitTypeKind::Capability(_)
                    | UnitTypeKind::IntegerLiteral(_),
                ) => false,
            };
            active.remove(&ty);
            result
        }

        contains(self, ty, &mut BTreeSet::new())
    }

    pub(super) fn validate_construction_result(
        &mut self,
        actual: UnitTypeId,
        expected: Option<UnitTypeId>,
        primary: Span,
        expected_span: Option<Span>,
    ) -> Result<bool, CompilationUnitTypeError> {
        let Some(expected) = expected else {
            return Ok(true);
        };
        if self.assignable(actual, expected)
            || self.is_error(actual)
            || self.is_error(expected)
            || self.is_deferred(actual)
            || self.is_deferred(expected)
            || (self.contains_unresolved_call_type(actual)
                || self.contains_unresolved_call_type(expected))
                && self.call_argument_could_match(actual, expected, true)
        {
            return Ok(true);
        }
        self.emit_maybe_label(
            codes::TYPE_MISMATCH,
            "expression type does not match the expected type",
            primary,
            expected_span,
            format!(
                "expected {}, found {}",
                self.type_name(expected),
                self.type_name(actual)
            ),
        )?;
        Ok(false)
    }

    #[allow(clippy::too_many_arguments)]
    fn finish_construction(
        &mut self,
        source: SourceUnitId,
        expression: ExpressionId,
        shape: Shape,
        instance: ConstructionInstance,
        result_type: UnitTypeId,
        arguments: &[CallArgument],
        mapping: &[usize],
        expected: Option<UnitTypeId>,
        expected_span: Option<Span>,
        return_type: UnitTypeId,
        diagnostics: usize,
        deferred: usize,
    ) -> Result<ExpressionCheck, CompilationUnitTypeError> {
        let mut valid = true;
        let mut flow = CallOperandFlow::new(self.tracks_pending_call_flow());
        let mut pending_parameter = false;
        let mut descriptors = Vec::with_capacity(arguments.len());
        for (evaluation_index, argument) in arguments.iter().enumerate() {
            let parameter_index = mapping[evaluation_index];
            let parameter = &shape.parameters[parameter_index];
            let parameter_type = self.substitute_type(parameter.ty(), &instance.substitutions)?;
            let parameter_pending = self.contains_unresolved_call_type(parameter_type);
            pending_parameter |= parameter_pending;
            let parameter_poisoned = self.construction_type_contains_poison(parameter_type);
            let argument_key = UnitExpressionId::new(source, argument.value);
            let already_checked = self.parts.expression_types.contains_key(&argument_key);
            let checked = flow.check(
                self,
                source,
                argument.value,
                Some(parameter_type),
                Some(parameter.span()),
                return_type,
            )?;
            if already_checked
                && checked.falls_through
                && !(self.is_error(checked.ty)
                    || self.is_deferred(checked.ty)
                    || self.assignable(checked.ty, parameter_type)
                    || parameter_pending
                        && self.call_argument_could_match(checked.ty, parameter_type, true))
            {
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
                    Some(parameter.span()),
                    format!(
                        "expected {}, found {}",
                        self.type_name(parameter_type),
                        self.type_name(checked.ty)
                    ),
                )?;
                valid = false;
            }
            valid &= (!parameter_poisoned || parameter_pending)
                && !self.is_error(checked.ty)
                && !self.is_deferred(checked.ty);
            descriptors.push((
                parameter_index,
                UnitConstructionArgumentDescriptor {
                    parameter_index,
                    parameter_symbol: Some(parameter.symbol()),
                    parameter_name: parameter.name().to_owned(),
                    parameter_type,
                    argument: argument_key,
                    evaluation_index,
                    category: self.expression_category(source, argument.value),
                },
            ));
        }
        flow.record_completion(self, UnitExpressionId::new(source, expression));
        let falls_through = flow.falls_through();
        if !valid || self.diagnostics.len() != diagnostics {
            return Ok(ExpressionCheck {
                ty: self.error_type(),
                falls_through,
            });
        }
        let expression_span = self
            .file(source)
            .ast()
            .expressions()
            .get(expression)
            .map_err(TypeCheckingError::from)?
            .span();
        if falls_through
            && !self.validate_construction_result(
                result_type,
                expected,
                expression_span,
                expected_span,
            )?
        {
            return Ok(self.failed_construction());
        }
        if instance.pending_bounds
            || pending_parameter
            || self.has_pending_storage_value_since(deferred)
        {
            self.note_pending_storage_value(UnitExpressionId::new(source, expression), result_type);
            return Ok(ExpressionCheck {
                ty: result_type,
                falls_through,
            });
        }
        descriptors.sort_by_key(|(index, _)| *index);
        self.parts.constructions.push(UnitConstructionDescriptor {
            expression: UnitExpressionId::new(source, expression),
            instance: UnitConstructionInstanceKey {
                target: shape.target,
                type_arguments: instance.arguments,
            },
            result_type,
            arguments: descriptors
                .into_iter()
                .map(|(_, descriptor)| descriptor)
                .collect(),
        });
        Ok(ExpressionCheck {
            ty: result_type,
            falls_through,
        })
    }

    pub(super) fn check_construction_operands(
        &mut self,
        source: SourceUnitId,
        arguments: &[CallArgument],
        return_type: UnitTypeId,
    ) -> Result<(), CompilationUnitTypeError> {
        self.check_call_arguments_without_expected(source, arguments, return_type)
    }

    pub(super) fn check_rejected_construction_operands(
        &mut self,
        source: SourceUnitId,
        type_arguments: &[TypeRefId],
        arguments: &[CallArgument],
        return_type: UnitTypeId,
    ) -> Result<(), CompilationUnitTypeError> {
        for &type_ref in type_arguments {
            self.resolve_body_type_ref(source, type_ref)?;
        }
        self.check_construction_operands(source, arguments, return_type)
    }

    pub(super) fn failed_construction(&mut self) -> ExpressionCheck {
        ExpressionCheck {
            ty: self.error_type(),
            falls_through: true,
        }
    }

    pub(super) fn deferred_container_construction(
        &mut self,
        expression: UnitExpressionId,
        constructor: IntrinsicTypeConstructor,
        arguments: Vec<UnitTypeId>,
    ) -> ExpressionCheck {
        let ty = self.signatures.types_mut().intern(UnitTypeKind::Intrinsic {
            constructor,
            arguments,
        });
        self.note_pending_storage_value(expression, ty);
        ExpressionCheck {
            ty,
            falls_through: true,
        }
    }
}
