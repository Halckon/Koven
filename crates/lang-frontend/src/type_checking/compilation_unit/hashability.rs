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

impl BuiltinType {
    pub(in crate::type_checking) fn has_hashable_implementation(self) -> bool {
        is_integer_builtin(self)
            || matches!(
                self,
                Self::Boolean | Self::Char | Self::String | Self::IntRange | Self::LongRange
            )
    }

    /// SPEC-0896：Guide 03 的内建 Equatable 类型（Hashable 之外另含浮点与 `Unit`）。
    pub(in crate::type_checking) fn has_equatable_implementation(self) -> bool {
        self.has_hashable_implementation()
            || matches!(self, Self::Float | Self::Double | Self::Unit)
    }

    /// SPEC-0900/0962：Guide 03 中可排序的内建 Comparable 类型（整数、`Char`、浮点、`String`）。
    pub(in crate::type_checking) fn has_comparable_implementation(self) -> bool {
        is_integer_builtin(self)
            || matches!(self, Self::Char | Self::Float | Self::Double | Self::String)
    }
}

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

    /// SPEC-0897：相等运算是否因操作数确定不满足 Equatable 而被拒绝；任一侧为
    /// `Nothing`/`Nothing?` 时按 Guide 03 始终允许。
    #[must_use]
    pub fn rejects_equality(&self, left: UnitTypeId, right: UnitTypeId) -> bool {
        let nothing = |ty| match self.types().get(ty) {
            Some(UnitTypeKind::Builtin(BuiltinType::Nothing)) => true,
            Some(UnitTypeKind::Nullable(inner)) => matches!(
                self.types().get(*inner),
                Some(UnitTypeKind::Builtin(BuiltinType::Nothing))
            ),
            _ => false,
        };
        !nothing(left) && !nothing(right) && self.is_never_equatable(left)
    }

    /// SPEC-0897：Guide 03 表中确定不满足 Equatable 的类型，其 `==`/`!=` 报 L0085。
    /// 只拒绝确定的否定情形；其余 Equatable 类型即使原生尚未接通也不在此拒绝。
    #[must_use]
    pub fn is_never_equatable(&self, ty: UnitTypeId) -> bool {
        use crate::type_checking::IntrinsicTypeConstructor::{
            Map, MutableMap, Rc, Receiver, Sender, Thread, View,
        };
        match self.types().get(ty) {
            Some(UnitTypeKind::Nullable(inner)) => self.is_never_equatable(*inner),
            Some(UnitTypeKind::Function { .. }) => true,
            Some(UnitTypeKind::Nominal { declaration, .. }) => matches!(
                self.declaration(*declaration)
                    .and_then(|declaration| declaration.nominal())
                    .map(|nominal| nominal.kind()),
                Some(NominalKind::Class | NominalKind::Object)
            ),
            Some(UnitTypeKind::Intrinsic { constructor, .. }) => {
                matches!(
                    constructor,
                    Rc | Map | MutableMap | Thread | Sender | Receiver | View
                )
            }
            Some(UnitTypeKind::TypeParameter(parameter)) => !matches!(
                self.type_parameter(*parameter)
                    .map(|parameter| parameter.bound()),
                Some(
                    UnitTypeParameterBound::Capability(
                        Capability::Equatable | Capability::Hashable | Capability::Comparable
                    ) | UnitTypeParameterBound::Error
                ) | None
            ),
            _ => false,
        }
    }

    /// SPEC-0900：是否具有当前原生支持的 Comparable 能力或其显式类型参数约束。
    #[must_use]
    pub fn satisfies_comparable_bound(&self, ty: UnitTypeId) -> bool {
        is_comparable_type(self.types(), ty, |symbol| {
            self.type_parameter(symbol)
                .map(|parameter| parameter.bound())
        })
    }

    /// SPEC-0896：是否具有当前原生支持的 Equatable 能力或其显式类型参数约束。
    #[must_use]
    pub fn satisfies_equatable_bound(&self, ty: UnitTypeId) -> bool {
        is_equatable_type(
            self.types(),
            ty,
            |declaration| self.declaration(declaration)?.nominal(),
            |symbol| {
                self.type_parameter(symbol)
                    .map(|parameter| parameter.bound())
            },
            |ty| unit_copyability(self, ty),
        )
    }
}

/// Guide 03 的 Equatable 上界按已有原生等值能力准入。可空类型只接受已有比较实现的
/// 具体标量与 String，不能从任意可哈希载荷推导出其可空布局也能比较。
pub(super) fn is_equatable_type<'a>(
    types: &UnitTypeTable,
    ty: UnitTypeId,
    nominal: impl Fn(DeclarationId) -> Option<&'a UnitNominalSignature>,
    bound_of: impl Fn(UnitSymbolId) -> Option<UnitTypeParameterBound>,
    copyability: impl Fn(UnitTypeId) -> Copyability,
) -> bool {
    match types.get(ty) {
        Some(UnitTypeKind::Builtin(builtin)) => builtin.has_equatable_implementation(),
        Some(UnitTypeKind::Nullable(inner)) => matches!(
            types.get(*inner),
            Some(UnitTypeKind::Builtin(builtin))
                if is_integer_builtin(*builtin)
                    || matches!(builtin, BuiltinType::Boolean | BuiltinType::Char
                        | BuiltinType::Float | BuiltinType::Double | BuiltinType::String)
        ),
        Some(UnitTypeKind::TypeParameter(parameter)) => matches!(
            bound_of(*parameter),
            Some(UnitTypeParameterBound::Capability(
                Capability::Equatable | Capability::Hashable | Capability::Comparable
            ))
        ),
        _ => is_hashable_type(
            types,
            ty,
            nominal,
            |symbol| {
                bound_of(symbol) == Some(UnitTypeParameterBound::Capability(Capability::Hashable))
            },
            copyability,
        ),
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
            }) if context == PayloadContext::ValueClass
                || (context == PayloadContext::Enum && field == ty) =>
            {
                let Some(descriptor) = nominal(*declaration) else {
                    return false;
                };
                let expected_kind = if context == PayloadContext::Enum {
                    NominalKind::EnumClass
                } else {
                    NominalKind::ValueClass
                };
                let parameters = descriptor.type_parameters();
                // All arguments must be closed. Only fields contribute to Hashable.
                if descriptor.kind() != expected_kind
                    || parameters.len() != arguments.len()
                    || !arguments
                        .iter()
                        .all(|arg| closed.is_concrete(types, *arg).unwrap_or(false))
                    || copyability(field) != Copyability::Copyable
                {
                    return false;
                }
                // Match a direct owner parameter by declaration identity.
                let resolve = |template| match types.get(template) {
                    Some(UnitTypeKind::TypeParameter(parameter)) => parameters
                        .iter()
                        .position(|id| id == parameter)
                        .map(|index| arguments[index]),
                    Some(_) => Some(template),
                    None => None,
                };
                if expected_kind == NominalKind::EnumClass {
                    // Concrete generic enum keys use the existing scalar payload family.
                    if !descriptor.enum_cases().iter().all(|case| {
                        case.payloads().iter().all(|payload| {
                            matches!(
                                resolve(payload.ty()).and_then(|ty| types.get(ty)),
                                Some(UnitTypeKind::Builtin(builtin)) if enum_scalar(*builtin)
                            )
                        })
                    }) {
                        return false;
                    }
                    continue;
                }

                // Non-parameter value fields still need an already closed template.
                for field in descriptor.fields() {
                    let Some(resolved) = resolve(field.ty())
                        .filter(|ty| closed.is_concrete(types, *ty).unwrap_or(false))
                    else {
                        return false;
                    };
                    fields.push((resolved, context));
                }
            }
            _ => return false,
        }
    }
    true
}

/// SPEC-0900/0962：Guide 03 Comparable——内建整数、`Char`、浮点、`String`，以及带
/// `Comparable` 上界的类型参数。
pub(super) fn is_comparable_type(
    types: &UnitTypeTable,
    ty: UnitTypeId,
    bound_of: impl Fn(UnitSymbolId) -> Option<UnitTypeParameterBound>,
) -> bool {
    match types.get(ty) {
        Some(UnitTypeKind::Builtin(builtin)) => builtin.has_comparable_implementation(),
        Some(UnitTypeKind::TypeParameter(parameter)) => {
            bound_of(*parameter) == Some(UnitTypeParameterBound::Capability(Capability::Comparable))
        }
        _ => false,
    }
}
