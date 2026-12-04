//! Shared signature and body admission for natively supported Hashable types.

use std::collections::BTreeSet;

use crate::{
    name_resolution::{DeclarationId, UnitSymbolId},
    type_checking::{
        BuiltinType, Capability, Copyability, NominalKind, integer::is_integer_builtin,
    },
};

use super::{
    CompilationUnitSignatures, UnitNominalSignature, UnitTypeId, UnitTypeKind,
    UnitTypeParameterBound, UnitTypeTable,
    bodies::{ConcreteTypes, unit_copyability},
};

impl CompilationUnitSignatures {
    /// 是否具有当前支持的 Hashable 能力或该能力的显式类型参数约束。
    #[must_use]
    pub fn satisfies_hashable_bound(&self, ty: UnitTypeId) -> bool {
        is_hashable_type(
            self.types(),
            ty,
            |declaration| self.declaration(declaration)?.nominal(),
            |symbol| {
                self.type_parameter(symbol).is_some_and(|parameter| {
                    parameter.bound() == UnitTypeParameterBound::Capability(Capability::Hashable)
                })
            },
            |ty| unit_copyability(self, ty),
        )
    }
}

pub(super) fn is_hashable_type<'a>(
    types: &UnitTypeTable,
    ty: UnitTypeId,
    nominal: impl Fn(DeclarationId) -> Option<&'a UnitNominalSignature>,
    has_bound: impl Fn(UnitSymbolId) -> bool,
    copyability: impl Fn(UnitTypeId) -> Copyability,
) -> bool {
    #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
    enum PayloadContext {
        ValueClass,
        Enum,
        MoveOnlyEnum,
        EnumValueClass,
    }

    let key_context = match types.get(ty) {
        Some(UnitTypeKind::Builtin(builtin)) => return builtin.has_hashable_implementation(),
        Some(UnitTypeKind::TypeParameter(parameter)) => return has_bound(*parameter),
        Some(UnitTypeKind::Nominal { declaration, .. }) => {
            match nominal(*declaration).map(|descriptor| descriptor.kind()) {
                Some(NominalKind::ValueClass) => PayloadContext::ValueClass,
                Some(NominalKind::EnumClass) => PayloadContext::Enum,
                _ => return false,
            }
        }
        _ => return false,
    };

    let enum_scalar = |builtin| {
        is_integer_builtin(builtin) || matches!(builtin, BuiltinType::Boolean | BuiltinType::Char)
    };
    let mut fields = vec![(ty, key_context)];
    let mut seen = BTreeSet::new();
    let mut closed = ConcreteTypes::for_closed_arguments();
    while let Some((field, context)) = fields.pop() {
        if !seen.insert((field, context)) {
            continue;
        }
        match types.get(field) {
            Some(UnitTypeKind::Builtin(builtin)) => {
                let supported = match context {
                    PayloadContext::ValueClass | PayloadContext::EnumValueClass => {
                        builtin.has_hashable_implementation()
                    }
                    PayloadContext::Enum | PayloadContext::MoveOnlyEnum => {
                        enum_scalar(*builtin) || *builtin == BuiltinType::String
                    }
                };
                if !supported {
                    return false;
                }
            }
            Some(UnitTypeKind::Nominal {
                declaration,
                arguments,
            }) if arguments.is_empty() => {
                let Some(descriptor) = nominal(*declaration) else {
                    return false;
                };
                if !descriptor.type_parameters().is_empty() {
                    return false;
                }
                // Inline layout validation independently rejects cycles among these fields.
                match descriptor.kind() {
                    NominalKind::ValueClass if context == PayloadContext::Enum => {
                        // A Copyable enum supports a value class with supported leaf storage.
                        if !descriptor.fields().iter().all(|field| {
                            matches!(
                                types.get(field.ty()),
                                Some(UnitTypeKind::Builtin(builtin))
                                    if enum_scalar(*builtin)
                                        || matches!(builtin, BuiltinType::IntRange | BuiltinType::LongRange)
                            )
                        }) {
                            return false;
                        }
                    }
                    NominalKind::ValueClass => {
                        let context = if context == PayloadContext::ValueClass {
                            PayloadContext::ValueClass
                        } else {
                            // Keep enum payload value classes on their existing leaf family.
                            PayloadContext::EnumValueClass
                        };
                        fields.extend(
                            descriptor
                                .fields()
                                .iter()
                                .map(|field| (field.ty(), context)),
                        );
                    }
                    NominalKind::EnumClass if context == PayloadContext::ValueClass => {
                        // A value-class key can embed the existing Copyable enum layouts
                        // with directly supported scalar payloads.
                        if copyability(field) != Copyability::Copyable
                            || !descriptor.enum_cases().iter().all(|case| {
                                case.payloads().iter().all(|payload| {
                                    matches!(types.get(payload.ty()), Some(UnitTypeKind::Builtin(builtin))
                                        if enum_scalar(*builtin))
                                })
                            })
                        {
                            return false;
                        }
                    }
                    NominalKind::EnumClass if context != PayloadContext::EnumValueClass => {
                        let payloads = descriptor
                            .enum_cases()
                            .iter()
                            .flat_map(|case| case.payloads())
                            .map(|payload| payload.ty());
                        let contains_value_class = payloads.clone().any(|payload| {
                            matches!(
                                types.get(payload),
                                Some(UnitTypeKind::Nominal { declaration, .. })
                                    if nominal(*declaration).is_some_and(|descriptor| {
                                        descriptor.kind() == NominalKind::ValueClass
                                    })
                            )
                        });
                        let context = if contains_value_class {
                            match copyability(field) {
                                Copyability::Copyable => PayloadContext::Enum,
                                Copyability::MoveOnly => PayloadContext::MoveOnlyEnum,
                                Copyability::Unknown | Copyability::Error => return false,
                            }
                        } else {
                            PayloadContext::Enum
                        };
                        fields.extend(payloads.map(|payload| (payload, context)));
                    }
                    _ => return false,
                }
            }
            Some(UnitTypeKind::Nominal {
                declaration,
                arguments,
            }) if context == PayloadContext::ValueClass => {
                let Some(descriptor) = nominal(*declaration) else {
                    return false;
                };
                let parameters = descriptor.type_parameters();
                // All arguments must be closed. Only fields contribute to Hashable.
                if descriptor.kind() != NominalKind::ValueClass
                    || parameters.len() != arguments.len()
                    || !arguments
                        .iter()
                        .all(|arg| closed.is_concrete(types, *arg).unwrap_or(false))
                    || copyability(field) != Copyability::Copyable
                {
                    return false;
                }
                // Existing layouts support a direct owner parameter or an already
                // closed field. Apply the same Hashable check to the resolved field.
                for field in descriptor.fields() {
                    let field_ty = field.ty();
                    let resolved = match types.get(field_ty) {
                        Some(UnitTypeKind::TypeParameter(parameter)) => {
                            let Some(index) = parameters.iter().position(|id| id == parameter)
                            else {
                                return false;
                            };
                            arguments[index]
                        }
                        _ if closed.is_concrete(types, field_ty).unwrap_or(false) => field_ty,
                        _ => return false,
                    };
                    fields.push((resolved, context));
                }
            }
            _ => return false,
        }
    }
    true
}
