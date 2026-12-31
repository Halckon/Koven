//! Structural equality plans for existing nominal storage.

use lang_frontend::{
    name_resolution::UnitSymbolId,
    type_checking::{
        BuiltinType, Copyability, IntrinsicTypeConstructor, NominalKind, UnitConstructionTarget,
        UnitExpressionId, UnitTypeId, UnitTypeKind,
    },
};

use super::RefineInputs;
use crate::ssa::{
    lowering_support::is_integer_builtin,
    unit_plan::{resolve_enum_runtime_payload_types, resolve_nominal_runtime_field_types},
};

/// 一次比较最多内联的计划节点数。重复嵌套的布局按路径展开，体量可随层数成倍增长；
/// 超过上限时不生成计划，由调用方报告不支持，而不是产出过大的控制流。
const MAX_PLAN_NODES: usize = 1024;

pub(super) enum ValueEquality {
    Always,
    Scalar,
    Range,
    String,
    /// `Box<T>` or a sequential container: one borrowed comparison of the whole owner.
    Owner,
    /// `T?` on one side and `T` on the other; `true` when the left side is nullable.
    Mixed(bool, UnitTypeId, Box<ValueEquality>),
    Nullable(UnitTypeId, Box<ValueEquality>),
    Fields(Vec<(UnitTypeId, ValueEquality)>),
    Enum(UnitTypeId, Vec<EnumCaseEquality>),
}

pub(super) struct EnumCaseEquality {
    pub(super) case: UnitSymbolId,
    pub(super) fields: Vec<(UnitTypeId, ValueEquality)>,
}

impl RefineInputs<'_> {
    /// `expression` 就是 `subject` 的一个无载荷 case：比较只需判别值，不必构造候选。
    pub(super) fn payloadless_case(
        &self,
        expression: UnitExpressionId,
        subject: UnitTypeId,
    ) -> bool {
        self.typed
            .construction(expression)
            .filter(|descriptor| descriptor.expression() == expression)
            .is_some_and(|descriptor| {
                matches!(descriptor.target(), UnitConstructionTarget::EnumCase(_))
                    && descriptor.arguments().is_empty()
                    && self.concrete(descriptor.result_type()) == Some(subject)
            })
    }
}

impl ValueEquality {
    /// `==` 两侧的判等计划：Copyable 类型按值比较，MoveOnly 类型按借用比较。
    pub(super) fn comparison(
        inputs: &RefineInputs<'_>,
        left: UnitTypeId,
        right: UnitTypeId,
    ) -> Option<Self> {
        Self::nominal(inputs, left, right)
            .or_else(|| Self::move_only(inputs, left, right))
            .or_else(|| Self::move_only_mixed(inputs, left, right))
    }

    /// Copyable 名义类型、区间及其可空形式的判等计划。
    pub(super) fn nominal(
        inputs: &RefineInputs<'_>,
        left: UnitTypeId,
        right: UnitTypeId,
    ) -> Option<Self> {
        let types = inputs.typed.types();
        let supported = |ty| match types.get(ty) {
            Some(
                UnitTypeKind::Nominal { .. }
                | UnitTypeKind::Builtin(
                    BuiltinType::Unit | BuiltinType::IntRange | BuiltinType::LongRange,
                ),
            ) => true,
            Some(UnitTypeKind::Nullable(inner)) => {
                matches!(
                    types.get(*inner),
                    Some(
                        UnitTypeKind::Nominal { .. }
                            | UnitTypeKind::Builtin(
                                BuiltinType::Unit | BuiltinType::IntRange | BuiltinType::LongRange
                            )
                    )
                )
            }
            _ => false,
        };
        let compared = Self::mixed_nullable(inputs, left, right)
            .or_else(|| Self::same_storage(inputs, left, right))?;
        if !supported(compared) || inputs.typed.copyability(compared) != Copyability::Copyable {
            return None;
        }
        Self::for_type(inputs, compared, &mut { MAX_PLAN_NODES })
    }

    /// 收窄到 enum case 的读取仍是整个枚举的存储。
    pub(super) fn storage(inputs: &RefineInputs<'_>, ty: UnitTypeId) -> UnitTypeId {
        match inputs.typed.types().get(ty) {
            Some(UnitTypeKind::EnumCase { root, .. }) => inputs.concrete(*root).unwrap_or(*root),
            _ => ty,
        }
    }

    /// 两侧存储类型相同（或右侧不会完成求值）时的公共类型。
    fn same_storage(
        inputs: &RefineInputs<'_>,
        left: UnitTypeId,
        right: UnitTypeId,
    ) -> Option<UnitTypeId> {
        let left = Self::storage(inputs, left);
        let right = Self::storage(inputs, right);
        (left == right
            || inputs.typed.types().get(right)
                == Some(&UnitTypeKind::Builtin(BuiltinType::Nothing)))
        .then_some(left)
    }

    /// `T?` 与 `T` 比较时的公共可空类型；两侧同型或无关时返回 `None`。
    pub(super) fn mixed_nullable(
        inputs: &RefineInputs<'_>,
        left: UnitTypeId,
        right: UnitTypeId,
    ) -> Option<UnitTypeId> {
        let types = inputs.typed.types();
        let wraps = |outer, inner| {
            types.get(outer) == Some(&UnitTypeKind::Nullable(inner)) && inner != outer
        };
        let left = Self::storage(inputs, left);
        let right = Self::storage(inputs, right);
        if wraps(left, right) {
            Some(left)
        } else if wraps(right, left) {
            Some(right)
        } else {
            None
        }
    }

    /// Equality plan for a MoveOnly `value class`, `enum class`, `Box` or sequential container.
    fn move_only(inputs: &RefineInputs<'_>, left: UnitTypeId, right: UnitTypeId) -> Option<Self> {
        let compared = Self::same_storage(inputs, left, right)?;
        let target = match inputs.typed.types().get(compared)? {
            UnitTypeKind::Nullable(inner) => *inner,
            _ => compared,
        };
        if !Self::move_only_storage(inputs, target) {
            return None;
        }
        Self::for_type(inputs, compared, &mut { MAX_PLAN_NODES }).filter(Self::uses_loans)
    }

    /// `T?` compared with `T` for the same MoveOnly storage; neither side is wrapped or moved.
    fn move_only_mixed(
        inputs: &RefineInputs<'_>,
        left: UnitTypeId,
        right: UnitTypeId,
    ) -> Option<Self> {
        let nullable = Self::mixed_nullable(inputs, left, right)?;
        let UnitTypeKind::Nullable(inner) = *inputs.typed.types().get(nullable)? else {
            return None;
        };
        if !Self::move_only_storage(inputs, inner) {
            return None;
        }
        let plan = Self::for_type(inputs, inner, &mut { MAX_PLAN_NODES })?;
        let on_left = Self::storage(inputs, left) == nullable;
        plan.uses_loans()
            .then(|| Self::Mixed(on_left, inner, Box::new(plan)))
    }

    /// 需要借用比较的存储；String 及其可空形式由文本比较直接处理。
    fn move_only_storage(inputs: &RefineInputs<'_>, ty: UnitTypeId) -> bool {
        matches!(
            inputs.typed.types().get(ty),
            Some(UnitTypeKind::Nominal { .. } | UnitTypeKind::Intrinsic { .. })
        ) && inputs.typed.copyability(ty) != Copyability::Copyable
    }

    pub(super) fn uses_loans(&self) -> bool {
        match self {
            Self::String | Self::Owner | Self::Mixed(..) => true,
            Self::Fields(fields) => fields.iter().any(|(_, plan)| plan.uses_loans()),
            Self::Nullable(_, plan) => plan.uses_loans(),
            Self::Enum(_, cases) => cases
                .iter()
                .any(|case| case.fields.iter().any(|(_, plan)| plan.uses_loans())),
            _ => false,
        }
    }

    pub(super) fn requires_discriminant(&self) -> bool {
        match self {
            Self::Enum(..) => true,
            Self::Fields(fields) => fields.iter().any(|(_, plan)| plan.requires_discriminant()),
            Self::Nullable(_, plan) | Self::Mixed(_, _, plan) => plan.requires_discriminant(),
            _ => false,
        }
    }

    /// 按存储结构递归展开；`budget` 是整棵计划剩余的节点数，因此递归总会终止。
    fn for_type(inputs: &RefineInputs<'_>, ty: UnitTypeId, budget: &mut usize) -> Option<Self> {
        *budget = budget.checked_sub(1)?;
        let typed = inputs.typed;
        match typed.types().get(ty)? {
            UnitTypeKind::Builtin(builtin) => Self::builtin(*builtin),
            UnitTypeKind::Nullable(inner) => {
                if typed.types().get(*inner) == Some(&UnitTypeKind::Builtin(BuiltinType::Nothing)) {
                    Some(Self::Always)
                } else {
                    Some(Self::Nullable(
                        *inner,
                        Box::new(Self::for_type(inputs, *inner, budget)?),
                    ))
                }
            }
            UnitTypeKind::Nominal {
                declaration,
                arguments,
            } => {
                let nominal = typed.signatures().declaration(*declaration)?.nominal()?;
                let mut plans = |fields: Vec<UnitTypeId>| {
                    fields
                        .into_iter()
                        .map(|field| Some((field, Self::for_type(inputs, field, budget)?)))
                        .collect::<Option<Vec<_>>>()
                };
                match nominal.kind() {
                    NominalKind::ValueClass => {
                        let fields =
                            resolve_nominal_runtime_field_types(typed, ty, nominal, arguments)
                                .ok()?;
                        let fields = plans(fields)?;
                        if fields.iter().all(|(_, plan)| matches!(plan, Self::Always)) {
                            Some(Self::Always)
                        } else {
                            Some(Self::Fields(fields))
                        }
                    }
                    NominalKind::EnumClass => {
                        let payloads =
                            resolve_enum_runtime_payload_types(typed, ty, inputs.span).ok()?;
                        let cases = nominal
                            .enum_cases()
                            .iter()
                            .zip(payloads)
                            .map(|(case, fields)| {
                                Some(EnumCaseEquality {
                                    case: case.type_symbol(),
                                    fields: plans(fields)?,
                                })
                            })
                            .collect::<Option<_>>()?;
                        Some(Self::Enum(ty, cases))
                    }
                    _ => None,
                }
            }
            // 元素由后端按存储类型逐层比较，不在这里展开；递归布局因此只占一个节点。
            UnitTypeKind::Intrinsic {
                constructor:
                    IntrinsicTypeConstructor::Box
                    | IntrinsicTypeConstructor::Array
                    | IntrinsicTypeConstructor::List
                    | IntrinsicTypeConstructor::MutableList,
                ..
            } => typed
                .signatures()
                .satisfies_equatable_bound(ty)
                .then_some(Self::Owner),
            _ => None,
        }
    }

    fn builtin(builtin: BuiltinType) -> Option<Self> {
        match builtin {
            BuiltinType::Unit => Some(Self::Always),
            BuiltinType::String => Some(Self::String),
            BuiltinType::IntRange | BuiltinType::LongRange => Some(Self::Range),
            BuiltinType::Boolean | BuiltinType::Char | BuiltinType::Float | BuiltinType::Double => {
                Some(Self::Scalar)
            }
            builtin if is_integer_builtin(builtin) => Some(Self::Scalar),
            _ => None,
        }
    }
}
