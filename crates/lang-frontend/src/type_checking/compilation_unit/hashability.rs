//! Shared signature and body admission for native equality and hashing.

use std::collections::{BTreeMap, BTreeSet};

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
    storage_requirements::layout_components,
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
        use crate::type_checking::IntrinsicTypeConstructor::{Array, Box, List, MutableList};

        if matches!(self.types().get(ty), Some(UnitTypeKind::Builtin(_))) {
            return false;
        }

        // 模板中的参数只把判等要求传给对应实参；根类型中的参数按自身上界检查。
        // 每个声明只展开一次，递归字段即使改变类型实参也不会生成新的实例。
        let mut pending = vec![(ty, false)];
        let mut seen = BTreeSet::new();
        let mut expanded = BTreeSet::new();
        let mut required = BTreeSet::new();
        let mut waiting = BTreeMap::<_, Vec<_>>::new();
        while let Some((ty, template)) = pending.pop() {
            if !seen.insert((ty, template)) {
                continue;
            }
            match self.types().get(ty) {
                Some(
                    UnitTypeKind::Nullable(inner) | UnitTypeKind::EnumCase { root: inner, .. },
                ) => {
                    pending.push((*inner, template));
                }
                Some(UnitTypeKind::Intrinsic {
                    constructor: Box | Array | List | MutableList,
                    arguments,
                }) => {
                    if let [element] = arguments.as_slice() {
                        pending.push((*element, template));
                    }
                }
                Some(UnitTypeKind::TypeParameter(parameter)) if template => {
                    required.insert(*parameter);
                    pending.extend(waiting.remove(parameter).unwrap_or_default());
                }
                _ if self.non_equatable_leaf(ty) => return true,
                Some(UnitTypeKind::Nominal {
                    declaration,
                    arguments,
                }) => {
                    let Some(nominal) = self.declaration(*declaration).and_then(|d| d.nominal())
                    else {
                        continue;
                    };
                    if !matches!(
                        nominal.kind(),
                        NominalKind::ValueClass | NominalKind::EnumClass
                    ) || self.invalid_inline_nominals().contains(declaration)
                        || nominal.type_parameters().len() != arguments.len()
                    {
                        continue;
                    }
                    for (&parameter, &argument) in nominal.type_parameters().iter().zip(arguments) {
                        if required.contains(&parameter) {
                            pending.push((argument, template));
                        } else {
                            waiting
                                .entry(parameter)
                                .or_default()
                                .push((argument, template));
                        }
                    }
                    if expanded.insert(*declaration) {
                        pending.extend(layout_components(nominal).map(|field| (field, true)));
                    }
                }
                _ => {}
            }
        }
        false
    }

    fn non_equatable_leaf(&self, ty: UnitTypeId) -> bool {
        use crate::type_checking::IntrinsicTypeConstructor::{
            Map, MutableMap, Rc, Receiver, Sender, Thread, View,
        };
        match self.types().get(ty) {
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

/// Guide 03 的 Equatable 上界按已有原生等值能力准入。结构类型按字段和载荷的实际布局检查。
/// 顶层可空类型只接受已有比较实现的具体标量与 String，不能从任意可哈希载荷推导出其可空布局也能比较。
pub(super) fn is_equatable_type<'a>(
    types: &UnitTypeTable,
    ty: UnitTypeId,
    nominal: impl Fn(DeclarationId) -> Option<&'a UnitNominalSignature>,
    bound_of: impl Fn(UnitSymbolId) -> Option<UnitTypeParameterBound>,
    copyability: impl Fn(UnitTypeId) -> Copyability,
) -> bool {
    match types.get(ty) {
        Some(UnitTypeKind::Builtin(builtin)) => builtin.has_equatable_implementation(),
        Some(UnitTypeKind::Nullable(inner)) => match types.get(*inner) {
            Some(UnitTypeKind::Builtin(builtin)) => {
                is_integer_builtin(*builtin)
                    || matches!(
                        builtin,
                        BuiltinType::Boolean
                            | BuiltinType::Char
                            | BuiltinType::Float
                            | BuiltinType::Double
                            | BuiltinType::String
                            | BuiltinType::IntRange
                            | BuiltinType::LongRange
                    )
            }
            Some(UnitTypeKind::Nominal { declaration, .. }) => {
                let move_only_value_class = copyability(*inner) != Copyability::Copyable
                    && nominal(*declaration).is_some_and(|n| n.kind() == NominalKind::ValueClass);
                (copyability(*inner) == Copyability::Copyable || move_only_value_class)
                    && supports_structural_capability(
                        types,
                        *inner,
                        nominal,
                        copyability,
                        Capability::Equatable,
                    )
            }
            _ => false,
        },
        Some(UnitTypeKind::TypeParameter(parameter)) => matches!(
            bound_of(*parameter),
            Some(UnitTypeParameterBound::Capability(
                Capability::Equatable | Capability::Hashable | Capability::Comparable
            ))
        ),
        _ => supports_structural_capability(types, ty, nominal, copyability, Capability::Equatable),
    }
}

pub(super) fn is_hashable_type<'a>(
    types: &UnitTypeTable,
    ty: UnitTypeId,
    nominal: impl Fn(DeclarationId) -> Option<&'a UnitNominalSignature>,
    has_bound: impl Fn(UnitSymbolId) -> bool,
    copyability: impl Fn(UnitTypeId) -> Copyability,
) -> bool {
    match types.get(ty) {
        Some(UnitTypeKind::Builtin(builtin)) => builtin.has_hashable_implementation(),
        Some(UnitTypeKind::Nullable(inner)) => {
            matches!(
                types.get(*inner),
                Some(UnitTypeKind::Builtin(BuiltinType::Int))
            )
        }
        Some(UnitTypeKind::TypeParameter(parameter)) => has_bound(*parameter),
        _ => supports_structural_capability(types, ty, nominal, copyability, Capability::Hashable),
    }
}

/// 共享字段和载荷遍历。Copyable 结构的等值比较可使用超出可哈希布局的字段和枚举载荷。
fn supports_structural_capability<'a>(
    types: &UnitTypeTable,
    ty: UnitTypeId,
    nominal: impl Fn(DeclarationId) -> Option<&'a UnitNominalSignature>,
    copyability: impl Fn(UnitTypeId) -> Copyability,
    capability: Capability,
) -> bool {
    #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
    enum PayloadContext {
        ValueClass,
        EmbeddedEnum,
        Enum,
        MoveOnlyEnum,
        EnumValueClass,
    }

    let Some(UnitTypeKind::Nominal { declaration, .. }) = types.get(ty) else {
        return false;
    };
    let Some(root) = nominal(*declaration) else {
        return false;
    };
    let root_context = match root.kind() {
        NominalKind::ValueClass => PayloadContext::ValueClass,
        NominalKind::EnumClass => PayloadContext::Enum,
        _ => return false,
    };

    let enum_scalar = |builtin| {
        is_integer_builtin(builtin) || matches!(builtin, BuiltinType::Boolean | BuiltinType::Char)
    };
    let scalar_payload =
        |ty| matches!(types.get(ty), Some(UnitTypeKind::Builtin(builtin)) if enum_scalar(*builtin));
    let value_payload = |ty| {
        matches!(
            types.get(ty),
            Some(UnitTypeKind::Nominal { declaration, .. })
                if nominal(*declaration).is_some_and(|n| n.kind() == NominalKind::ValueClass)
        )
    };
    // Refine expands a concrete child enum once per root comparison, even across
    // mutually exclusive cases. Only admit one non-generic layer of scalar payloads.
    let admit_scalar_enum = |ty, expanded: &mut BTreeSet<UnitTypeId>| {
        matches!(
            types.get(ty),
            Some(UnitTypeKind::Nominal { declaration, arguments })
                if arguments.is_empty() && expanded.insert(ty)
                    && nominal(*declaration).is_some_and(|inner| {
                        inner.kind() == NominalKind::EnumClass
                            && inner.type_parameters().is_empty()
                            && layout_components(inner).all(scalar_payload)
                    })
        )
    };
    let floating = |builtin| matches!(builtin, BuiltinType::Float | BuiltinType::Double);
    // 只在超出可哈希布局时检查一次根类型，避免放行外层含 MoveOnly 兄弟字段的布局。
    let copyable_equality = std::cell::LazyCell::new(|| {
        capability == Capability::Equatable && copyability(ty) == Copyability::Copyable
    });
    // Direct floats and inline floating value classes share the same root check.
    // Child enums still use the narrower scalar layout, with one expansion each.
    let nullable_scalar_payload = |ty| {
        matches!(types.get(ty), Some(UnitTypeKind::Nullable(inner))
            if matches!(types.get(*inner), Some(UnitTypeKind::Builtin(b)) if enum_scalar(*b) || floating(*b)))
    };
    let floating_enum_payload = std::cell::LazyCell::new(|| {
        let mut expanded = BTreeSet::new();
        *copyable_equality
            && layout_components(root).all(|payload| {
                scalar_payload(payload)
                    || nullable_scalar_payload(payload)
                    || matches!(types.get(payload), Some(UnitTypeKind::Builtin(b)) if floating(*b))
                    || value_payload(payload)
                    || admit_scalar_enum(payload, &mut expanded)
            })
    });
    #[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
    enum WorkItem {
        Type(UnitTypeId),
        Nominal(DeclarationId, Vec<UnitTypeId>, bool),
    }

    let mut fields = vec![(WorkItem::Type(ty), root_context)];
    let mut seen = BTreeSet::new();
    let mut closed = ConcreteTypes::for_closed_arguments();
    while let Some((item, context)) = fields.pop() {
        if !seen.insert((item.clone(), context)) {
            continue;
        }
        let resolved_kind = match &item {
            WorkItem::Type(field) => match types.get(*field) {
                Some(kind) => kind,
                None => return false,
            },
            WorkItem::Nominal(declaration, arguments, is_root) => {
                // Synthetic nominal item produced by substituting a parent generic
                // value class's parameters into a nested nominal field template.
                // Check it directly through the generic nominal branch below.
                let Some(descriptor) = nominal(*declaration) else {
                    return false;
                };
                let is_enum_value_class = context == PayloadContext::Enum
                    && !*is_root
                    && *copyable_equality
                    && descriptor.kind() == NominalKind::ValueClass;
                let can_expand = context == PayloadContext::ValueClass
                    || (context == PayloadContext::Enum && *is_root)
                    || is_enum_value_class;
                if !can_expand {
                    return false;
                }
                let expected_kind = if is_enum_value_class {
                    NominalKind::ValueClass
                } else if context == PayloadContext::Enum
                    || descriptor.kind() == NominalKind::EnumClass && *copyable_equality
                {
                    NominalKind::EnumClass
                } else {
                    NominalKind::ValueClass
                };
                let parameters = descriptor.type_parameters();
                if descriptor.kind() != expected_kind
                    || parameters.len() != arguments.len()
                    || !arguments
                        .iter()
                        .all(|arg| closed.is_concrete(types, *arg).unwrap_or(false))
                {
                    return false;
                }
                let resolve_type = |template| match types.get(template) {
                    Some(UnitTypeKind::TypeParameter(parameter)) => parameters
                        .iter()
                        .position(|id| id == parameter)
                        .map(|index| arguments[index]),
                    Some(_) => Some(template),
                    None => None,
                };
                if expected_kind == NominalKind::EnumClass {
                    let mut expanded = BTreeSet::new();
                    let mut pending_values = Vec::new();
                    if !layout_components(descriptor).all(|template| {
                        resolve_type(template).is_some_and(|actual| {
                            scalar_payload(actual)
                                || (*is_root
                                    && capability == Capability::Hashable
                                    && (matches!(
                                        types.get(actual),
                                        Some(UnitTypeKind::Builtin(
                                            BuiltinType::String
                                                | BuiltinType::IntRange
                                                | BuiltinType::LongRange
                                        ))
                                    ) || matches!(
                                        types.get(actual),
                                        Some(UnitTypeKind::Nominal {
                                            declaration: value_decl,
                                            arguments: value_args,
                                        }) if value_args.is_empty()
                                            && nominal(*value_decl).is_some_and(|value| {
                                                value.kind() == NominalKind::ValueClass
                                                    && value.type_parameters().is_empty()
                                                    && value.fields().iter().all(|field| {
                                                        matches!(
                                                            types.get(field.ty()),
                                                            Some(UnitTypeKind::Builtin(builtin))
                                                                if enum_scalar(*builtin)
                                                                    || matches!(
                                                                        builtin,
                                                                        BuiltinType::IntRange
                                                                            | BuiltinType::LongRange
                                                                    )
                                                        )
                                                    })
                                            })
                                    )))
                                || (*copyable_equality
                                    && (nullable_scalar_payload(actual)
                                        || matches!(
                                            types.get(actual),
                                            Some(UnitTypeKind::Builtin(b))
                                                if floating(*b)
                                                    || matches!(
                                                        b,
                                                        BuiltinType::Unit
                                                            | BuiltinType::IntRange
                                                            | BuiltinType::LongRange
                                                    )
                                        )
                                        || matches!(
                                            types.get(actual),
                                            Some(UnitTypeKind::Nullable(inner))
                                                if matches!(
                                                    types.get(*inner),
                                                    Some(UnitTypeKind::Builtin(
                                                        BuiltinType::IntRange
                                                            | BuiltinType::LongRange
                                                    ))
                                                )
                                        )
                                        || match types.get(actual) {
                                            Some(UnitTypeKind::Nominal {
                                                declaration: nested_decl,
                                                arguments: nested_args,
                                            }) if value_payload(actual) => {
                                                pending_values.push(if nested_args.is_empty() {
                                                    WorkItem::Type(actual)
                                                } else {
                                                    WorkItem::Nominal(
                                                        *nested_decl,
                                                        nested_args.clone(),
                                                        false,
                                                    )
                                                });
                                                true
                                            }
                                            Some(UnitTypeKind::Nullable(inner))
                                                if value_payload(*inner) =>
                                            {
                                                pending_values.push(WorkItem::Type(*inner));
                                                true
                                            }
                                            _ => false,
                                        }))
                                || (capability == Capability::Equatable
                                    && admit_scalar_enum(actual, &mut expanded))
                        })
                    }) {
                        return false;
                    }
                    fields.extend(pending_values.into_iter().map(|item| (item, context)));
                    continue;
                }
                for field in descriptor.fields() {
                    let Some(resolved) = (match types.get(field.ty()) {
                        Some(UnitTypeKind::Nominal {
                            declaration: nested_decl,
                            arguments: nested_args,
                        }) if !nested_args.is_empty() => nested_args
                            .iter()
                            .map(|arg| {
                                resolve_type(*arg)
                                    .filter(|ty| closed.is_concrete(types, *ty).unwrap_or(false))
                            })
                            .collect::<Option<Vec<_>>>()
                            .map(|args| WorkItem::Nominal(*nested_decl, args, false)),
                        Some(UnitTypeKind::Nullable(inner)) => match types.get(*inner) {
                            Some(UnitTypeKind::Nominal {
                                declaration: nested_decl,
                                arguments: nested_args,
                            }) if !nested_args.is_empty() && *copyable_equality => nested_args
                                .iter()
                                .map(|arg| {
                                    resolve_type(*arg).filter(|ty| {
                                        closed.is_concrete(types, *ty).unwrap_or(false)
                                    })
                                })
                                .collect::<Option<Vec<_>>>()
                                .map(|args| WorkItem::Nominal(*nested_decl, args, false)),
                            _ => resolve_type(field.ty())
                                .filter(|ty| closed.is_concrete(types, *ty).unwrap_or(false))
                                .map(WorkItem::Type),
                        },
                        _ => resolve_type(field.ty())
                            .filter(|ty| closed.is_concrete(types, *ty).unwrap_or(false))
                            .map(WorkItem::Type),
                    }) else {
                        return false;
                    };
                    fields.push((resolved, context));
                }
                continue;
            }
        };
        let field = match item {
            WorkItem::Type(field) => field,
            WorkItem::Nominal(..) => unreachable!(),
        };
        match resolved_kind {
            UnitTypeKind::Builtin(builtin) => {
                let supported = match context {
                    PayloadContext::ValueClass if floating(*builtin) => {
                        *copyable_equality || capability == Capability::Equatable
                    }
                    PayloadContext::Enum if floating(*builtin) => *floating_enum_payload,
                    PayloadContext::EmbeddedEnum => {
                        enum_scalar(*builtin)
                            || (*copyable_equality
                                && (floating(*builtin)
                                    || matches!(
                                        builtin,
                                        BuiltinType::Unit
                                            | BuiltinType::IntRange
                                            | BuiltinType::LongRange
                                    )))
                    }
                    PayloadContext::ValueClass | PayloadContext::EnumValueClass => {
                        builtin.has_hashable_implementation()
                    }
                    PayloadContext::Enum | PayloadContext::MoveOnlyEnum => {
                        enum_scalar(*builtin)
                            || *builtin == BuiltinType::String
                            || (context == PayloadContext::Enum
                                && *copyable_equality
                                && matches!(
                                    builtin,
                                    BuiltinType::Unit
                                        | BuiltinType::IntRange
                                        | BuiltinType::LongRange
                                ))
                    }
                };
                if !supported {
                    return false;
                }
            }
            UnitTypeKind::Nullable(inner)
                if matches!(
                    context,
                    PayloadContext::ValueClass
                        | PayloadContext::Enum
                        | PayloadContext::EmbeddedEnum
                        | PayloadContext::MoveOnlyEnum
                ) =>
            {
                let move_only_eq = capability == Capability::Equatable
                    && (matches!(
                        types.get(*inner),
                        Some(UnitTypeKind::Builtin(BuiltinType::String))
                    ) || (context == PayloadContext::ValueClass && value_payload(*inner)));
                if !*copyable_equality && !move_only_eq {
                    return false;
                }
                match types.get(*inner) {
                    Some(UnitTypeKind::Builtin(builtin))
                        if (*copyable_equality
                            && (enum_scalar(*builtin)
                                || floating(*builtin)
                                || matches!(
                                    builtin,
                                    BuiltinType::IntRange | BuiltinType::LongRange
                                )))
                            || (capability == Capability::Equatable
                                && *builtin == BuiltinType::String) => {}
                    // Presence is compared separately. The stored value still needs the
                    // same concrete field and enum payload checks as a present sibling.
                    Some(UnitTypeKind::Nominal { .. })
                        if context == PayloadContext::ValueClass
                            || (context == PayloadContext::Enum && value_payload(*inner)) =>
                    {
                        fields.push((WorkItem::Type(*inner), context))
                    }
                    _ => return false,
                }
            }
            UnitTypeKind::Nominal {
                declaration,
                arguments,
            } if arguments.is_empty() => {
                let Some(descriptor) = nominal(*declaration) else {
                    return false;
                };
                if !descriptor.type_parameters().is_empty() {
                    return false;
                }
                // Inline layout validation independently rejects cycles among these fields.
                match descriptor.kind() {
                    NominalKind::ValueClass
                        if matches!(
                            context,
                            PayloadContext::Enum | PayloadContext::EmbeddedEnum
                        ) =>
                    {
                        // An embedded enum can compare one non-generic value-class layer.
                        let embedded = context == PayloadContext::EmbeddedEnum;
                        if embedded && !*copyable_equality {
                            return false;
                        }
                        for field in descriptor.fields() {
                            match types.get(field.ty()) {
                                Some(UnitTypeKind::Builtin(builtin)) => {
                                    let ok = enum_scalar(*builtin)
                                        || (floating(*builtin)
                                            && (embedded || *floating_enum_payload))
                                        || matches!(
                                            builtin,
                                            BuiltinType::IntRange | BuiltinType::LongRange
                                        );
                                    if !ok {
                                        return false;
                                    }
                                }
                                Some(UnitTypeKind::Nullable(inner)) if *copyable_equality => {
                                    match types.get(*inner) {
                                        Some(UnitTypeKind::Builtin(builtin)) => {
                                            let ok = enum_scalar(*builtin)
                                                || (floating(*builtin)
                                                    && (embedded || *floating_enum_payload))
                                                || matches!(
                                                    builtin,
                                                    BuiltinType::IntRange | BuiltinType::LongRange
                                                );
                                            if !ok {
                                                return false;
                                            }
                                        }
                                        Some(UnitTypeKind::Nominal { .. })
                                            if !embedded && value_payload(*inner) =>
                                        {
                                            fields.push((WorkItem::Type(*inner), context));
                                        }
                                        _ => return false,
                                    }
                                }
                                Some(UnitTypeKind::Nominal { .. })
                                    if !embedded
                                        && *copyable_equality
                                        && value_payload(field.ty()) =>
                                {
                                    fields.push((WorkItem::Type(field.ty()), context));
                                }
                                _ => return false,
                            }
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
                                .map(|field| (WorkItem::Type(field.ty()), context)),
                        );
                    }
                    NominalKind::EnumClass if context == PayloadContext::ValueClass => {
                        if copyability(field) != Copyability::Copyable {
                            return false;
                        }
                        fields.extend(
                            descriptor
                                .enum_cases()
                                .iter()
                                .flat_map(|case| case.payloads())
                                .map(|payload| {
                                    (WorkItem::Type(payload.ty()), PayloadContext::EmbeddedEnum)
                                }),
                        );
                    }
                    NominalKind::EnumClass
                        if matches!(
                            context,
                            PayloadContext::Enum | PayloadContext::MoveOnlyEnum
                        ) =>
                    {
                        let payloads = descriptor
                            .enum_cases()
                            .iter()
                            .flat_map(|case| case.payloads())
                            .map(|payload| payload.ty());
                        let context = if payloads.clone().any(value_payload) {
                            match copyability(field) {
                                Copyability::Copyable => PayloadContext::Enum,
                                Copyability::MoveOnly => PayloadContext::MoveOnlyEnum,
                                Copyability::Unknown | Copyability::Error => return false,
                            }
                        } else {
                            PayloadContext::Enum
                        };
                        fields.extend(payloads.map(|payload| (WorkItem::Type(payload), context)));
                    }
                    _ => return false,
                }
            }
            UnitTypeKind::Nominal {
                declaration,
                arguments,
            } if context == PayloadContext::ValueClass
                || (context == PayloadContext::Enum
                    && (field == ty
                        || (*copyable_equality
                            && nominal(*declaration)
                                .is_some_and(|d| d.kind() == NominalKind::ValueClass)))) =>
            {
                if context == PayloadContext::Enum
                    && !(capability == Capability::Hashable && field == ty)
                    && copyability(field) != Copyability::Copyable
                {
                    return false;
                }
                fields.push((
                    WorkItem::Nominal(*declaration, arguments.clone(), field == ty),
                    context,
                ));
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
