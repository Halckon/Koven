//! Shared signature and body admission for native equality and hashing.

use std::collections::{BTreeMap, BTreeSet};

use crate::{
    name_resolution::{DeclarationId, UnitSymbolId},
    type_checking::{BuiltinType, Capability, NominalKind, integer::is_integer_builtin},
};

use super::{
    CompilationUnitSignatures, UnitNominalSignature, UnitTypeId, UnitTypeKind,
    UnitTypeParameterBound, UnitTypeTable, storage_requirements::layout_components,
};

impl BuiltinType {
    pub(in crate::type_checking) fn has_hashable_implementation(self) -> bool {
        is_integer_builtin(self)
            || matches!(
                self,
                Self::Unit
                    | Self::Boolean
                    | Self::Char
                    | Self::String
                    | Self::IntRange
                    | Self::LongRange
            )
    }

    /// SPEC-0896：Guide 03 的内建 Equatable 类型（Hashable 之外另含浮点）。
    pub(in crate::type_checking) fn has_equatable_implementation(self) -> bool {
        self.has_hashable_implementation() || matches!(self, Self::Float | Self::Double)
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
        )
    }
}

/// Guide 03 的 Equatable：与 Hashable 同一套字段规则，叶子另含浮点。
pub(super) fn is_equatable_type<'a>(
    types: &UnitTypeTable,
    ty: UnitTypeId,
    nominal: impl Fn(DeclarationId) -> Option<&'a UnitNominalSignature>,
    bound_of: impl Fn(UnitSymbolId) -> Option<UnitTypeParameterBound>,
) -> bool {
    has_structural_capability(
        types,
        ty,
        nominal,
        BuiltinType::has_equatable_implementation,
        |parameter| {
            matches!(
                bound_of(parameter),
                Some(UnitTypeParameterBound::Capability(
                    Capability::Equatable | Capability::Hashable | Capability::Comparable
                ))
            )
        },
    )
}

/// Guide 03 的 Hashable：内建类型、满足时的 `T?`，以及全部字段或载荷满足的 value class 与 enum。
pub(super) fn is_hashable_type<'a>(
    types: &UnitTypeTable,
    ty: UnitTypeId,
    nominal: impl Fn(DeclarationId) -> Option<&'a UnitNominalSignature>,
    has_bound: impl Fn(UnitSymbolId) -> bool,
) -> bool {
    has_structural_capability(
        types,
        ty,
        nominal,
        BuiltinType::has_hashable_implementation,
        has_bound,
    )
}

/// 按存储字段逐层检查结构能力，`leaf` 判断内建类型，`has_bound` 判断开放的类型参数。
/// 泛型声明先归纳自身存储真正需要该能力的形参，再只检查对应实参；每个声明只展开一次，
/// 递归布局即使改变实参也会终止。`Box<T>` 与其余内建容器尚无原生实现，不在准入范围内。
fn has_structural_capability<'a>(
    types: &UnitTypeTable,
    ty: UnitTypeId,
    nominal: impl Fn(DeclarationId) -> Option<&'a UnitNominalSignature>,
    leaf: impl Fn(BuiltinType) -> bool,
    has_bound: impl Fn(UnitSymbolId) -> bool,
) -> bool {
    let mut required = BTreeMap::<DeclarationId, BTreeSet<UnitSymbolId>>::new();
    let mut frames = vec![CapabilityFrame {
        pending: vec![ty],
        ..CapabilityFrame::default()
    }];
    'frames: while let Some(mut frame) = frames.pop() {
        while let Some(ty) = frame.pending.pop() {
            if !frame.seen.insert(ty) {
                continue;
            }
            match types.get(ty) {
                Some(UnitTypeKind::Builtin(builtin)) if leaf(*builtin) => {}
                Some(UnitTypeKind::Nullable(inner)) => frame.pending.push(*inner),
                Some(UnitTypeKind::TypeParameter(parameter)) => {
                    frame.parameters.insert(*parameter);
                }
                Some(UnitTypeKind::Nominal {
                    declaration,
                    arguments,
                }) => {
                    let Some(nominal) = nominal(*declaration).filter(|nominal| {
                        matches!(
                            nominal.kind(),
                            NominalKind::ValueClass | NominalKind::EnumClass
                        ) && nominal.type_parameters().len() == arguments.len()
                    }) else {
                        return false;
                    };
                    let Some(required) = required.get(declaration) else {
                        // 先登记空集合：经存储字段重入的布局另由 L0116 诊断，不再叠加 L0161。
                        required.insert(*declaration, BTreeSet::new());
                        // 归纳完声明后重新检查当前类型。
                        frame.seen.remove(&ty);
                        frame.pending.push(ty);
                        frames.push(frame);
                        frames.push(CapabilityFrame {
                            declaration: Some(*declaration),
                            pending: layout_components(nominal).collect(),
                            ..CapabilityFrame::default()
                        });
                        continue 'frames;
                    };
                    for (parameter, &argument) in nominal.type_parameters().iter().zip(arguments) {
                        if required.contains(parameter) {
                            frame.pending.push(argument);
                        }
                    }
                }
                _ => return false,
            }
        }
        let Some(declaration) = frame.declaration else {
            return frame.parameters.into_iter().all(has_bound);
        };
        required.insert(declaration, frame.parameters);
    }
    false
}

/// 一次声明归纳（`declaration` 为空时是查询根）的待查类型与遇到的形参。
#[derive(Default)]
struct CapabilityFrame {
    declaration: Option<DeclarationId>,
    pending: Vec<UnitTypeId>,
    seen: BTreeSet<UnitTypeId>,
    parameters: BTreeSet<UnitSymbolId>,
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
