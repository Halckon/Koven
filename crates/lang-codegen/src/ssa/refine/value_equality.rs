//! Structural equality plans for existing nominal storage.

use lang_frontend::{
    name_resolution::UnitSymbolId,
    type_checking::{BuiltinType, Copyability, NominalKind, UnitTypeId, UnitTypeKind},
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
    Nullable(UnitTypeId, Box<ValueEquality>),
    Fields(Vec<(UnitTypeId, ValueEquality)>),
    Enum(UnitTypeId, Vec<EnumCaseEquality>),
}

pub(super) struct EnumCaseEquality {
    pub(super) case: UnitSymbolId,
    pub(super) fields: Vec<(UnitTypeId, ValueEquality)>,
}

impl ValueEquality {
    /// `==` 两侧的判等计划：Copyable 类型按值比较，含 String 的类型按借用比较。
    pub(super) fn comparison(
        inputs: &RefineInputs<'_>,
        left: UnitTypeId,
        right: UnitTypeId,
    ) -> Option<Self> {
        Self::nominal(inputs, left, right).or_else(|| Self::move_value_class(inputs, left, right))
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

    /// Equality plan for a MoveOnly `value class` or `enum class` that owns `String` fields/payloads.
    fn move_value_class(
        inputs: &RefineInputs<'_>,
        left: UnitTypeId,
        right: UnitTypeId,
    ) -> Option<Self> {
        let types = inputs.typed.types();
        let compared = Self::same_storage(inputs, left, right)?;
        let target = match types.get(compared)? {
            UnitTypeKind::Nullable(inner) => *inner,
            _ => compared,
        };
        if !matches!(types.get(target), Some(UnitTypeKind::Nominal { .. }))
            || inputs.typed.copyability(target) == Copyability::Copyable
        {
            return None;
        }
        Self::for_type(inputs, compared, &mut { MAX_PLAN_NODES }).filter(Self::uses_loans)
    }

    pub(super) fn uses_loans(&self) -> bool {
        match self {
            Self::String => true,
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
            Self::Nullable(_, plan) => plan.requires_discriminant(),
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
