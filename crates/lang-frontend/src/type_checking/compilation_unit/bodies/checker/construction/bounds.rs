//! Type argument bounds for source nominal and enum construction.

use std::collections::{BTreeMap, BTreeSet};

use crate::{
    diagnostic::codes,
    name_resolution::UnitSymbolId,
    source::Span,
    type_checking::{
        Capability, CompilationUnitTypeError, Copyability, UnitTypeId, UnitTypeParameterBound,
    },
};

use super::{super::copyability::UnitTransferability, BodyChecker};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum BoundCheck {
    Complete,
    Pending,
    Rejected,
}

impl BodyChecker<'_> {
    pub(super) fn check_recovered_operand_bounds(
        &mut self,
        operands: Vec<(UnitTypeId, UnitTypeId, Span)>,
        parameters: &BTreeSet<UnitSymbolId>,
        known: &BTreeMap<UnitSymbolId, UnitTypeId>,
        known_origins: &BTreeMap<UnitSymbolId, Span>,
        fallback: Span,
    ) -> Result<(), CompilationUnitTypeError> {
        let known_parameters = known.keys().copied().collect::<Vec<_>>();
        if self.check_construction_bounds(
            &known_parameters,
            known,
            known_origins,
            fallback,
            true,
        )? == BoundCheck::Rejected
        {
            return Ok(());
        }
        // Partial operands provide diagnostic evidence only. Never use them
        // as the inferred instance or replace a type fixed by another root.
        for (template, actual, span) in operands {
            let mut substitutions = BTreeMap::new();
            let mut origins = BTreeMap::new();
            if self
                .infer_unit_type_arguments(
                    template,
                    actual,
                    parameters,
                    &mut substitutions,
                    &mut origins,
                    span,
                )
                .is_ok()
            {
                let inferred = substitutions
                    .keys()
                    .copied()
                    .filter(|parameter| !known.contains_key(parameter))
                    .collect::<Vec<_>>();
                if self.check_construction_bounds(
                    &inferred,
                    &substitutions,
                    &origins,
                    span,
                    true,
                )? == BoundCheck::Rejected
                {
                    break;
                }
            }
        }
        Ok(())
    }

    pub(super) fn check_construction_bounds(
        &mut self,
        parameters: &[UnitSymbolId],
        substitutions: &BTreeMap<UnitSymbolId, UnitTypeId>,
        origins: &BTreeMap<UnitSymbolId, Span>,
        fallback: Span,
        recovering_type_arguments: bool,
    ) -> Result<BoundCheck, CompilationUnitTypeError> {
        let mut result = BoundCheck::Complete;
        for &parameter in parameters {
            let actual = substitutions[&parameter];
            let bound = self
                .signatures
                .type_parameter(parameter)
                .ok_or(CompilationUnitTypeError::MissingDeclarationSymbol)?
                .bound();
            // Explicit poisoned types still permit structural capability proofs.
            // Other bounds retain the original type-argument recovery path.
            if recovering_type_arguments
                && !matches!(
                    bound,
                    UnitTypeParameterBound::Capability(
                        Capability::Copyable | Capability::Transferable
                    )
                )
            {
                continue;
            }
            let primary = origins.get(&parameter).copied().unwrap_or(fallback);
            let failure: Option<(&str, std::borrow::Cow<'static, str>)> = match bound {
                UnitTypeParameterBound::Any | UnitTypeParameterBound::Error => None,
                UnitTypeParameterBound::Interface(interface) => {
                    let expected = self.substitute_type(interface, substitutions)?;
                    (!self.satisfies_interface(actual, expected)?).then(|| {
                        (
                            codes::TYPE_ARGUMENT_BOUND,
                            std::borrow::Cow::Owned(self.interface_bound_message(
                                "constructor type argument",
                                actual,
                                expected,
                                primary,
                            )),
                        )
                    })
                }
                UnitTypeParameterBound::Capability(Capability::Copyable) => {
                    match self.copyability_of(actual) {
                        Copyability::Copyable => None,
                        Copyability::Unknown => {
                            result = BoundCheck::Pending;
                            None
                        }
                        Copyability::Error if recovering_type_arguments => None,
                        Copyability::Error | Copyability::MoveOnly => Some((
                            codes::COPYABLE_TYPE_ARGUMENT_BOUND,
                            std::borrow::Cow::Borrowed(
                                "constructor type argument does not satisfy its Copyable bound",
                            ),
                        )),
                    }
                }
                UnitTypeParameterBound::Capability(Capability::Transferable) => {
                    match self.transferability_of(actual) {
                        UnitTransferability::Transferable => None,
                        UnitTransferability::Unknown => {
                            result = BoundCheck::Pending;
                            None
                        }
                        UnitTransferability::Error if recovering_type_arguments => None,
                        UnitTransferability::Error | UnitTransferability::NotTransferable => {
                            Some((
                                codes::TRANSFERABLE_TYPE_ARGUMENT_BOUND,
                                std::borrow::Cow::Borrowed(
                                    "constructor type argument does not satisfy its Transferable bound",
                                ),
                            ))
                        }
                    }
                }
                UnitTypeParameterBound::Capability(Capability::Hashable) => {
                    (!self.is_hashable_type(actual)).then_some((
                        codes::HASHABLE_TYPE_ARGUMENT_BOUND,
                        std::borrow::Cow::Borrowed(
                            "constructor type argument does not satisfy its Hashable bound",
                        ),
                    ))
                }
                UnitTypeParameterBound::Capability(Capability::Equatable) => {
                    (!self.is_equatable_type(actual)).then_some((
                        codes::HASHABLE_TYPE_ARGUMENT_BOUND,
                        std::borrow::Cow::Borrowed(
                            "constructor type argument does not satisfy its Equatable bound",
                        ),
                    ))
                }
                UnitTypeParameterBound::Capability(Capability::Comparable) => {
                    (!self.is_comparable_type(actual)).then_some((
                        codes::HASHABLE_TYPE_ARGUMENT_BOUND,
                        std::borrow::Cow::Borrowed(
                            "constructor type argument does not satisfy its Comparable bound",
                        ),
                    ))
                }
            };
            if let Some((code, message)) = failure {
                self.emit_maybe_label(
                    code,
                    &message,
                    primary,
                    Some(self.unit_symbol_span(parameter)?),
                    "type parameter bound declared here",
                )?;
                return Ok(BoundCheck::Rejected);
            }
        }
        Ok(result)
    }

    pub(in crate::type_checking::compilation_unit::bodies::checker) fn interface_bound_message(
        &self,
        prefix: &str,
        actual: UnitTypeId,
        expected: UnitTypeId,
        primary: Span,
    ) -> String {
        let actual_interfaces = self.direct_interface_context(actual);
        let [actual_name, expected_name] =
            crate::type_checking::compilation_unit::type_display::interface_bound_names(
                self.signatures.types(),
                self.names,
                actual,
                expected,
                &actual_interfaces,
                primary,
            );
        format!("{prefix} {actual_name} does not satisfy interface bound {expected_name}")
    }

    fn direct_interface_context(&self, mut ty: UnitTypeId) -> Vec<UnitTypeId> {
        use crate::type_checking::UnitTypeKind;
        for _ in 0..8 {
            match self.signatures.types().get(ty) {
                Some(
                    UnitTypeKind::EnumCase { root: inner, .. } | UnitTypeKind::StaticSelf(inner),
                ) => {
                    ty = *inner;
                }
                Some(UnitTypeKind::Nominal { declaration, .. }) => {
                    return self
                        .signatures
                        .declaration(*declaration)
                        .and_then(|sig| sig.nominal())
                        .map(|nom| nom.interfaces().to_vec())
                        .unwrap_or_default();
                }
                Some(UnitTypeKind::TypeParameter(symbol)) => {
                    return match self.signatures.type_parameter(*symbol).map(|d| d.bound()) {
                        Some(UnitTypeParameterBound::Interface(bound)) => vec![bound],
                        _ => Vec::new(),
                    };
                }
                _ => return Vec::new(),
            }
        }
        Vec::new()
    }

    pub(super) fn complete_construction_expected(&self, ty: UnitTypeId) -> bool {
        use crate::type_checking::UnitTypeKind;
        fn complete(
            checker: &BodyChecker<'_>,
            ty: UnitTypeId,
            active: &mut BTreeSet<UnitTypeId>,
        ) -> bool {
            if !active.insert(ty) {
                return true;
            }
            let result = match checker.signatures.types().get(ty) {
                Some(
                    UnitTypeKind::Error
                    | UnitTypeKind::Deferred(_)
                    | UnitTypeKind::StaticSelf(_)
                    | UnitTypeKind::Capability(_),
                )
                | None => false,
                Some(UnitTypeKind::Nullable(inner)) => complete(checker, *inner, active),
                Some(UnitTypeKind::Function {
                    parameters,
                    return_type,
                    ..
                }) => {
                    parameters
                        .iter()
                        .all(|parameter| complete(checker, parameter.ty(), active))
                        && complete(checker, *return_type, active)
                }
                Some(
                    UnitTypeKind::Nominal { arguments, .. }
                    | UnitTypeKind::Intrinsic { arguments, .. },
                ) => arguments
                    .iter()
                    .all(|argument| complete(checker, *argument, active)),
                Some(UnitTypeKind::EnumCase { root, .. }) => complete(checker, *root, active),
                // 到达这里的类型参数属于当前 callable 或名义声明：在其体内它是确定的类型。泛型
                // 调用预检实参时不传 expected，因此不会混入被调方尚未推导的参数。
                Some(
                    UnitTypeKind::Builtin(_)
                    | UnitTypeKind::IntegerLiteral(_)
                    | UnitTypeKind::TypeParameter(_),
                ) => true,
            };
            active.remove(&ty);
            result
        }
        complete(self, ty, &mut BTreeSet::new())
    }
}
