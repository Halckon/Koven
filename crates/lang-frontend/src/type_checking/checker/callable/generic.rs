use std::collections::{BTreeMap, BTreeSet};

use crate::{
    ast::{ExpressionId, TypeRefId},
    name_resolution::SymbolId,
    parser::{CallArgument, Expression},
    source::Span,
    type_checking::{
        BuiltinType, CallableTarget, Capability, Copyability, DeferredReason,
        IntrinsicTypeConstructor, NominalId, NominalKind, TypeId, TypeKind, TypeParameterBound,
    },
};

use super::super::*;
use super::CallCandidate;

#[derive(Clone, Copy)]
pub(super) enum InstantiationFailure {
    Poisoned,
    Arity {
        primary: Span,
        parameter: Option<Span>,
    },
    Inference {
        primary: Span,
        parameter: SymbolId,
    },
    Bound {
        kind: BoundFailureKind,
        primary: Span,
        parameter: SymbolId,
    },
}

#[derive(Clone, Copy)]
pub(super) enum BoundFailureKind {
    RangeCarrier,
    Interface,
    Copyable,
    Transferable,
    Hashable,
    Equatable,
    Comparable,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::type_checking::checker) enum Transferability {
    Transferable,
    NotTransferable,
    Unknown,
    Error,
}

impl Checker<'_> {
    pub(in crate::type_checking::checker) fn construction_bound_satisfied(
        &mut self,
        actual: TypeId,
        bound: TypeParameterBound,
        substitutions: &BTreeMap<SymbolId, TypeId>,
    ) -> Result<bool, TypeCheckingError> {
        Ok(match bound {
            TypeParameterBound::Any | TypeParameterBound::Error => true,
            TypeParameterBound::Interface(interface) => {
                let expected = self.substitute_type(interface, substitutions)?;
                self.satisfies_interface(actual, expected)?
            }
            TypeParameterBound::Capability(Capability::Copyable) => {
                self.copyability_of(actual) == Copyability::Copyable
            }
            TypeParameterBound::Capability(Capability::Transferable) => {
                self.transferability_of(actual) == Transferability::Transferable
            }
            TypeParameterBound::Capability(Capability::Hashable) => self.is_hashable_type(actual),
            TypeParameterBound::Capability(Capability::Equatable) => self.is_equatable_type(actual),
            TypeParameterBound::Capability(Capability::Comparable) => {
                self.is_comparable_type(actual)
            }
        })
    }

    pub(super) fn check_inference_arguments(
        &mut self,
        callee: ExpressionId,
        arguments: &[CallArgument],
    ) -> Result<Vec<Option<TypeId>>, TypeCheckingError> {
        let mut ordinary = self.ordinary_call_receiver_exit(callee)?;
        let mut reachable = self.pending_call_receiver_exit(callee)?;
        arguments
            .iter()
            .map(|argument| {
                if self.is_lambda_literal(argument.value)? {
                    self.note_deferred_argument_entry(argument.value);
                    Ok(None)
                } else {
                    self.check_operand_flow(
                        argument.value,
                        None,
                        None,
                        &mut ordinary,
                        &mut reachable,
                    )
                    .map(|result| Some(result.ty))
                }
            })
            .collect()
    }

    pub(super) fn instantiate_candidate(
        &mut self,
        mut candidate: CallCandidate,
        mapping: &[usize],
        arguments: &[CallArgument],
        inference_types: &[Option<TypeId>],
        explicit: (&[TypeRefId], &[TypeId]),
        callee_span: Span,
    ) -> Result<Result<CallCandidate, InstantiationFailure>, TypeCheckingError> {
        let (type_refs, explicit_types) = explicit;
        if !matches!(candidate.target, CallableTarget::Source(_)) {
            return Ok(Ok(candidate));
        }
        let parameters = candidate.type_parameters.clone();
        let parameter_set = parameters.iter().copied().collect::<BTreeSet<_>>();
        let mut substitutions = BTreeMap::new();
        let mut origins = BTreeMap::new();

        if !explicit_types.is_empty() {
            if explicit_types.len() != parameters.len() {
                let primary = if explicit_types.len() > parameters.len() {
                    self.ast()
                        .type_refs()
                        .get(type_refs[parameters.len()])?
                        .span()
                } else {
                    callee_span
                };
                let parameter = parameters
                    .get(explicit_types.len())
                    .map(|parameter| self.symbol_spans[parameter.index()]);
                return Ok(Err(InstantiationFailure::Arity { primary, parameter }));
            }
            for ((&parameter, &actual), &type_ref) in
                parameters.iter().zip(explicit_types).zip(type_refs)
            {
                if self.is_error(actual) {
                    return Ok(Err(InstantiationFailure::Poisoned));
                }
                substitutions.insert(parameter, actual);
                origins.insert(parameter, self.ast().type_refs().get(type_ref)?.span());
            }
        }
        if let Some((template, actual)) = self.range_extension_receiver_types(&candidate)
            && let Err(parameter) = self.infer_type_arguments(
                template,
                actual,
                &parameter_set,
                &mut substitutions,
                &mut origins,
                callee_span,
            )
        {
            return Ok(Err(InstantiationFailure::Inference {
                primary: callee_span,
                parameter,
            }));
        }
        if explicit_types.is_empty() && !parameters.is_empty() {
            for (argument_index, &parameter_index) in mapping.iter().enumerate() {
                let Some(actual) = inference_types[argument_index] else {
                    continue;
                };
                if self.is_error(actual) {
                    return Ok(Err(InstantiationFailure::Poisoned));
                }
                let template = candidate.parameters[parameter_index].ty;
                let span = self
                    .ast()
                    .expressions()
                    .get(arguments[argument_index].value)?
                    .span();
                if let Err(parameter) = self.infer_type_arguments(
                    template,
                    actual,
                    &parameter_set,
                    &mut substitutions,
                    &mut origins,
                    span,
                ) {
                    return Ok(Err(InstantiationFailure::Inference {
                        primary: span,
                        parameter,
                    }));
                }
            }
            if let Some(&parameter) = parameters
                .iter()
                .find(|parameter| !substitutions.contains_key(parameter))
            {
                return Ok(Err(InstantiationFailure::Inference {
                    primary: callee_span,
                    parameter,
                }));
            }
        }

        if parameters.is_empty() && !explicit_types.is_empty() {
            return Ok(Err(InstantiationFailure::Arity {
                primary: self.ast().type_refs().get(type_refs[0])?.span(),
                parameter: None,
            }));
        }

        for &parameter in &parameters {
            let actual = substitutions[&parameter];
            let primary = origins.get(&parameter).copied().unwrap_or(callee_span);
            if crate::type_checking::range_type_uses::file_contains_range(&self.types, actual) {
                return Ok(Err(InstantiationFailure::Bound {
                    kind: BoundFailureKind::RangeCarrier,
                    primary,
                    parameter,
                }));
            }
            let bound = self
                .type_parameters
                .iter()
                .find(|descriptor| descriptor.symbol() == parameter)
                .map(|descriptor| descriptor.bound())
                .ok_or(TypeCheckingError::InvalidExternalBinding)?;
            let kind = match bound {
                TypeParameterBound::Any | TypeParameterBound::Error => None,
                TypeParameterBound::Interface(interface) => {
                    let expected = self.substitute_type(interface, &substitutions)?;
                    (!self.satisfies_interface(actual, expected)?)
                        .then_some(BoundFailureKind::Interface)
                }
                TypeParameterBound::Capability(Capability::Copyable) => {
                    (self.copyability_of(actual) != Copyability::Copyable)
                        .then_some(BoundFailureKind::Copyable)
                }
                TypeParameterBound::Capability(Capability::Transferable) => {
                    (self.transferability_of(actual) != Transferability::Transferable)
                        .then_some(BoundFailureKind::Transferable)
                }
                TypeParameterBound::Capability(Capability::Hashable) => {
                    (!self.is_hashable_type(actual)).then_some(BoundFailureKind::Hashable)
                }
                TypeParameterBound::Capability(Capability::Equatable) => {
                    (!self.is_equatable_type(actual)).then_some(BoundFailureKind::Equatable)
                }
                TypeParameterBound::Capability(Capability::Comparable) => {
                    (!self.is_comparable_type(actual)).then_some(BoundFailureKind::Comparable)
                }
            };
            if let Some(kind) = kind {
                return Ok(Err(InstantiationFailure::Bound {
                    kind,
                    primary,
                    parameter,
                }));
            }
        }

        for parameter in &mut candidate.parameters {
            parameter.ty = self.substitute_type(parameter.ty, &substitutions)?;
        }
        candidate.return_type = self.substitute_type(candidate.return_type, &substitutions)?;
        candidate
            .instance_arguments
            .extend(parameters.iter().map(|parameter| substitutions[parameter]));
        candidate.type_parameters.clear();
        Ok(Ok(candidate))
    }

    // Keep the single-candidate arity rejection and its evaluated operands together.
    pub(super) fn reject_instantiation(
        &mut self,
        callee: ExpressionId,
        arguments: &[CallArgument],
        candidate_count: usize,
        failure: Option<InstantiationFailure>,
    ) -> Result<ExprCheck, TypeCheckingError> {
        let falls_through = if candidate_count == 1 {
            let falls_through = if matches!(failure, Some(InstantiationFailure::Arity { .. })) {
                self.check_pending_untyped_arguments(callee, arguments)?
            } else {
                self.ordinary_call_receiver_exit(callee)?
                    && arguments
                        .iter()
                        .all(|argument| self.ordinary_checked_exit(argument.value))
            };
            if let Some(failure) = failure {
                self.emit_instantiation_failure(failure)?;
            }
            falls_through
        } else {
            self.emit(
                self.no_matching_overload_code,
                "no overload matches the call arguments",
                self.ast().expressions().get(callee)?.span(),
            )?;
            self.ordinary_call_receiver_exit(callee)?
                && arguments
                    .iter()
                    .all(|argument| self.ordinary_checked_exit(argument.value))
        };
        Ok(ExprCheck {
            ty: self.error_type(),
            falls_through,
        })
    }

    pub(super) fn emit_instantiation_failure(
        &mut self,
        failure: InstantiationFailure,
    ) -> Result<(), TypeCheckingError> {
        match failure {
            InstantiationFailure::Poisoned => Ok(()),
            InstantiationFailure::Arity { primary, parameter } => {
                if let Some(parameter) = parameter {
                    self.emit_with_label(
                        self.type_argument_arity_code,
                        "callable type argument count does not match its declaration",
                        primary,
                        parameter,
                        "unfilled callable type parameter declared here",
                    )
                } else {
                    self.emit(
                        self.type_argument_arity_code,
                        "callable does not accept these type arguments",
                        primary,
                    )
                }
            }
            InstantiationFailure::Inference { primary, parameter } => self.emit_with_label(
                self.generic_call_inference_code,
                "callable type arguments cannot be inferred completely and consistently",
                primary,
                self.symbol_spans[parameter.index()],
                "unresolved or conflicting type parameter declared here",
            ),
            InstantiationFailure::Bound {
                kind,
                primary,
                parameter,
            } => {
                let (code, message) = match kind {
                    BoundFailureKind::RangeCarrier => (
                        codes::catalog()?.resolve(codes::BORROW_RESULT_ESCAPE)?,
                        "range carrier cannot be a generic type argument",
                    ),
                    BoundFailureKind::Interface => (
                        self.type_argument_bound_code,
                        "type argument does not satisfy its interface bound",
                    ),
                    BoundFailureKind::Copyable => (
                        self.copyable_type_argument_bound_code,
                        "type argument does not satisfy its Copyable bound",
                    ),
                    BoundFailureKind::Transferable => (
                        self.transferable_type_argument_bound_code,
                        "type argument does not satisfy its Transferable bound",
                    ),
                    BoundFailureKind::Hashable => (
                        self.hashable_type_argument_bound_code,
                        "type argument does not satisfy its Hashable bound",
                    ),
                    BoundFailureKind::Equatable => (
                        self.hashable_type_argument_bound_code,
                        "type argument does not satisfy its Equatable bound",
                    ),
                    BoundFailureKind::Comparable => (
                        self.hashable_type_argument_bound_code,
                        "type argument does not satisfy its Comparable bound",
                    ),
                };
                self.emit_with_label(
                    code,
                    message,
                    primary,
                    self.symbol_spans[parameter.index()],
                    "type parameter bound declared here",
                )
            }
        }
    }

    pub(in crate::type_checking::checker) fn is_lambda_literal(
        &self,
        expression: ExpressionId,
    ) -> Result<bool, TypeCheckingError> {
        let node = self.ast().expressions().get(expression)?;
        match node.payload() {
            Expression::Lambda { .. } => Ok(true),
            Expression::Group { expression } => self.is_lambda_literal(*expression),
            _ => Ok(false),
        }
    }

    pub(in crate::type_checking::checker) fn transferability_of(
        &self,
        ty: TypeId,
    ) -> Transferability {
        self.transferability_with(ty, None)
    }

    fn transferability_with(
        &self,
        ty: TypeId,
        frame: Option<&TransferabilityFrame<'_>>,
    ) -> Transferability {
        match self.kind(ty) {
            TypeKind::Builtin(
                BuiltinType::Byte
                | BuiltinType::Short
                | BuiltinType::Int
                | BuiltinType::Long
                | BuiltinType::UByte
                | BuiltinType::UShort
                | BuiltinType::UInt
                | BuiltinType::ULong
                | BuiltinType::Float
                | BuiltinType::Double
                | BuiltinType::Boolean
                | BuiltinType::Char
                | BuiltinType::String
                | BuiltinType::Unit
                | BuiltinType::Nothing
                | BuiltinType::IntRange
                | BuiltinType::LongRange,
            )
            | TypeKind::IntegerLiteral(_) => Transferability::Transferable,
            TypeKind::Builtin(BuiltinType::Any) | TypeKind::Function { .. } => {
                Transferability::NotTransferable
            }
            TypeKind::Nullable(inner) => self.transferability_with(*inner, frame),
            TypeKind::Nominal { nominal, arguments } => {
                self.nominal_transferability(*nominal, arguments, frame)
            }
            TypeKind::Intrinsic {
                constructor:
                    IntrinsicTypeConstructor::Rc
                    | IntrinsicTypeConstructor::View
                    | IntrinsicTypeConstructor::Thread
                    | IntrinsicTypeConstructor::NetHandle
                    | IntrinsicTypeConstructor::FileHandle,
                ..
            } => Transferability::NotTransferable,
            TypeKind::Intrinsic {
                constructor:
                    IntrinsicTypeConstructor::Box
                    | IntrinsicTypeConstructor::Array
                    | IntrinsicTypeConstructor::List
                    | IntrinsicTypeConstructor::MutableList
                    | IntrinsicTypeConstructor::Map
                    | IntrinsicTypeConstructor::MutableMap
                    | IntrinsicTypeConstructor::Sender
                    | IntrinsicTypeConstructor::Receiver,
                arguments,
            } => arguments
                .iter()
                .fold(Transferability::Transferable, |state, argument| {
                    combine_transferability(state, self.transferability_with(*argument, frame))
                }),
            TypeKind::EnumCase { root, .. } => self.transferability_with(*root, frame),
            TypeKind::TypeParameter(parameter) => {
                if let Some((actual, parent)) = TransferabilityFrame::lookup(frame, *parameter) {
                    return self.transferability_with(actual, parent);
                }
                match self
                    .type_parameters
                    .iter()
                    .find(|descriptor| descriptor.symbol() == *parameter)
                    .map(|descriptor| descriptor.bound())
                {
                    Some(TypeParameterBound::Capability(Capability::Transferable)) => {
                        Transferability::Transferable
                    }
                    Some(TypeParameterBound::Error) => Transferability::Error,
                    Some(
                        TypeParameterBound::Any
                        | TypeParameterBound::Interface(_)
                        | TypeParameterBound::Capability(
                            Capability::Copyable
                            | Capability::Hashable
                            | Capability::Equatable
                            | Capability::Comparable,
                        ),
                    )
                    | None => Transferability::NotTransferable,
                }
            }
            TypeKind::Deferred(DeferredReason::AnyValueRepresentation) => {
                Transferability::NotTransferable
            }
            TypeKind::Deferred(_) => Transferability::Unknown,
            TypeKind::Error | TypeKind::StaticSelf(_) | TypeKind::Capability(_) => {
                Transferability::Error
            }
        }
    }

    fn nominal_transferability(
        &self,
        nominal: NominalId,
        arguments: &[TypeId],
        frame: Option<&TransferabilityFrame<'_>>,
    ) -> Transferability {
        if TransferabilityFrame::contains(frame, nominal) {
            return Transferability::Transferable;
        }
        let Some(descriptor) = self
            .nominals
            .iter()
            .find(|descriptor| descriptor.id() == nominal)
            .cloned()
        else {
            return Transferability::Error;
        };
        match descriptor.kind() {
            NominalKind::Object => Transferability::NotTransferable,
            NominalKind::Interface => Transferability::Error,
            NominalKind::ValueClass | NominalKind::Class | NominalKind::EnumClass => {
                let next = TransferabilityFrame {
                    parent: frame,
                    nominal,
                    bindings: descriptor
                        .type_parameters()
                        .iter()
                        .copied()
                        .zip(arguments.iter().copied())
                        .collect(),
                };
                let components = if descriptor.kind() == NominalKind::EnumClass {
                    self.enum_cases
                        .iter()
                        .filter(|case| case.root() == nominal)
                        .flat_map(|case| case.payloads().iter().map(|(_, ty)| *ty))
                        .collect::<Vec<_>>()
                } else {
                    let Some(fields) = descriptor
                        .fields()
                        .iter()
                        .map(|field| self.symbol_type(*field))
                        .collect::<Option<Vec<_>>>()
                    else {
                        return Transferability::Error;
                    };
                    fields
                };
                components
                    .into_iter()
                    .fold(Transferability::Transferable, |state, component| {
                        combine_transferability(
                            state,
                            self.transferability_with(component, Some(&next)),
                        )
                    })
            }
        }
    }
}

struct TransferabilityFrame<'a> {
    parent: Option<&'a TransferabilityFrame<'a>>,
    nominal: NominalId,
    bindings: BTreeMap<SymbolId, TypeId>,
}

impl<'a> TransferabilityFrame<'a> {
    fn contains(mut frame: Option<&'a Self>, nominal: NominalId) -> bool {
        while let Some(node) = frame {
            if node.nominal == nominal {
                return true;
            }
            frame = node.parent;
        }
        false
    }

    fn lookup(mut frame: Option<&'a Self>, symbol: SymbolId) -> Option<(TypeId, Option<&'a Self>)> {
        while let Some(node) = frame {
            if let Some(&actual) = node.bindings.get(&symbol) {
                return Some((actual, node.parent));
            }
            frame = node.parent;
        }
        None
    }
}

fn combine_transferability(left: Transferability, right: Transferability) -> Transferability {
    match (left, right) {
        (Transferability::Error, _) | (_, Transferability::Error) => Transferability::Error,
        (Transferability::Unknown, _) | (_, Transferability::Unknown) => Transferability::Unknown,
        (Transferability::NotTransferable, _) | (_, Transferability::NotTransferable) => {
            Transferability::NotTransferable
        }
        (Transferability::Transferable, Transferability::Transferable) => {
            Transferability::Transferable
        }
    }
}
