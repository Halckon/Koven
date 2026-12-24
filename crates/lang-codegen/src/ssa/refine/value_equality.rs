//! Structural equality plans for existing Copyable nominal storage.

use std::collections::BTreeSet;

use lang_frontend::{
    name_resolution::UnitSymbolId,
    type_checking::{
        BuiltinType, Copyability, NominalKind, UnitNominalSignature, UnitTypeId, UnitTypeKind,
    },
};

use super::RefineInputs;
use crate::ssa::{
    lowering_support::{is_float_builtin, is_integer_builtin},
    unit_plan::{resolve_enum_runtime_payload_types, resolve_nominal_runtime_field_types},
};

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
    pub(super) fn nominal(
        inputs: &RefineInputs<'_>,
        left: UnitTypeId,
        right: UnitTypeId,
    ) -> Option<Self> {
        let storage = |ty| match inputs.typed.types().get(ty) {
            Some(UnitTypeKind::EnumCase { root, .. }) => inputs.concrete(*root).unwrap_or(*root),
            _ => ty,
        };
        let mixed = Self::mixed_nullable(inputs, left, right);
        let left = storage(left);
        let right = storage(right);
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
                            | UnitTypeKind::Builtin(BuiltinType::IntRange | BuiltinType::LongRange)
                    )
                )
            }
            _ => false,
        };
        let compared = mixed.unwrap_or(left);
        if !supported(compared)
            || (mixed.is_none()
                && left != right
                && types.get(right) != Some(&UnitTypeKind::Builtin(BuiltinType::Nothing)))
        {
            return None;
        }
        Self::for_type(inputs, compared, &mut BTreeSet::new())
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
        if wraps(left, right) {
            Some(left)
        } else if wraps(right, left) {
            Some(right)
        } else {
            None
        }
    }

    /// Equality plan for a MoveOnly `value class` or `enum class` that owns `String` fields/payloads.
    pub(super) fn move_value_class(
        inputs: &RefineInputs<'_>,
        left: UnitTypeId,
        right: UnitTypeId,
    ) -> Option<Self> {
        let storage = |ty| match inputs.typed.types().get(ty) {
            Some(UnitTypeKind::EnumCase { root, .. }) => inputs.concrete(*root).unwrap_or(*root),
            _ => ty,
        };
        let left = storage(left);
        let right = storage(right);
        let typed = inputs.typed;
        let types = typed.types();
        if left != right && types.get(right) != Some(&UnitTypeKind::Builtin(BuiltinType::Nothing)) {
            return None;
        }
        let (nullable_inner, target) = match types.get(left)? {
            UnitTypeKind::Nullable(inner) => (Some(*inner), *inner),
            _ => (None, left),
        };
        let UnitTypeKind::Nominal {
            declaration,
            arguments,
        } = types.get(target)?
        else {
            return None;
        };
        let nominal = typed.signatures().declaration(*declaration)?.nominal()?;
        if typed.copyability(target) == Copyability::Copyable {
            return None;
        }
        let mut active = BTreeSet::new();
        let inner_plan = match nominal.kind() {
            NominalKind::ValueClass => {
                active.insert(target);
                let fields = resolve_nominal_runtime_field_types(typed, target, nominal, arguments)
                    .ok()?
                    .into_iter()
                    .map(|field| Some((field, Self::for_move_field(inputs, field, &mut active)?)))
                    .collect::<Option<Vec<_>>>()?;
                Self::Fields(fields)
            }
            NominalKind::EnumClass => Self::inline_move_enum(inputs, target, nominal, &mut active)?,
            _ => return None,
        };
        let plan = match nullable_inner {
            Some(inner) => Self::Nullable(inner, Box::new(inner_plan)),
            None => inner_plan,
        };
        plan.uses_loans().then_some(plan)
    }

    fn inline_move_enum(
        inputs: &RefineInputs<'_>,
        ty: UnitTypeId,
        nominal: &UnitNominalSignature,
        active: &mut BTreeSet<UnitTypeId>,
    ) -> Option<Self> {
        let typed = inputs.typed;
        if typed.copyability(ty) == Copyability::Copyable || !active.insert(ty) {
            return None;
        }
        let payloads = resolve_enum_runtime_payload_types(typed, ty, inputs.span).ok()?;
        let cases = nominal
            .enum_cases()
            .iter()
            .zip(payloads)
            .map(|(case, fields)| {
                let fields = fields
                    .into_iter()
                    .map(|field| Some((field, Self::for_move_field(inputs, field, active)?)))
                    .collect::<Option<_>>()?;
                Some(EnumCaseEquality {
                    case: case.type_symbol(),
                    fields,
                })
            })
            .collect::<Option<_>>()?;
        active.remove(&ty);
        Some(Self::Enum(ty, cases))
    }

    fn for_move_field(
        inputs: &RefineInputs<'_>,
        ty: UnitTypeId,
        active: &mut BTreeSet<UnitTypeId>,
    ) -> Option<Self> {
        let typed = inputs.typed;
        match typed.types().get(ty)? {
            UnitTypeKind::Builtin(BuiltinType::String) => Some(Self::String),
            UnitTypeKind::Nullable(inner)
                if typed.types().get(*inner)
                    == Some(&UnitTypeKind::Builtin(BuiltinType::String))
                    || typed.copyability(*inner) != Copyability::Copyable =>
            {
                Some(Self::Nullable(
                    *inner,
                    Box::new(Self::for_move_field(inputs, *inner, active)?),
                ))
            }
            UnitTypeKind::Nominal {
                declaration,
                arguments,
            } if typed.copyability(ty) != Copyability::Copyable => {
                let nominal = typed.signatures().declaration(*declaration)?.nominal()?;
                match nominal.kind() {
                    NominalKind::ValueClass => {
                        if !active.insert(ty) {
                            return None;
                        }
                        let fields =
                            resolve_nominal_runtime_field_types(typed, ty, nominal, arguments)
                                .ok()?
                                .into_iter()
                                .map(|field| {
                                    Some((field, Self::for_move_field(inputs, field, active)?))
                                })
                                .collect::<Option<Vec<_>>>()?;
                        active.remove(&ty);
                        Some(Self::Fields(fields))
                    }
                    NominalKind::EnumClass => Self::inline_move_enum(inputs, ty, nominal, active),
                    _ => None,
                }
            }
            _ => Self::for_type(inputs, ty, active),
        }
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

    fn for_type(
        inputs: &RefineInputs<'_>,
        ty: UnitTypeId,
        active: &mut BTreeSet<UnitTypeId>,
    ) -> Option<Self> {
        let typed = inputs.typed;
        if typed.copyability(ty) != Copyability::Copyable {
            return None;
        }
        match typed.types().get(ty)? {
            UnitTypeKind::Builtin(builtin) => Self::builtin(*builtin),
            UnitTypeKind::Nullable(inner) => {
                if typed.types().get(*inner) == Some(&UnitTypeKind::Builtin(BuiltinType::Nothing)) {
                    Some(Self::Always)
                } else {
                    Some(Self::Nullable(
                        *inner,
                        Box::new(Self::for_type(inputs, *inner, active)?),
                    ))
                }
            }
            UnitTypeKind::Nominal {
                declaration,
                arguments,
            } => {
                let nominal = typed.signatures().declaration(*declaration)?.nominal()?;
                if nominal.kind() == NominalKind::EnumClass {
                    return Self::inline_enum(inputs, ty, nominal, &mut BTreeSet::new(), true);
                }
                if nominal.kind() != NominalKind::ValueClass || !active.insert(ty) {
                    return None;
                }
                let fields = resolve_nominal_runtime_field_types(typed, ty, nominal, arguments)
                    .ok()?
                    .into_iter()
                    .map(|field| Some((field, Self::for_type(inputs, field, active)?)))
                    .collect::<Option<Vec<_>>>()?;
                active.remove(&ty);
                if fields.iter().all(|(_, plan)| matches!(plan, Self::Always)) {
                    Some(Self::Always)
                } else {
                    Some(Self::Fields(fields))
                }
            }
            _ => None,
        }
    }

    fn builtin(builtin: BuiltinType) -> Option<Self> {
        match builtin {
            BuiltinType::Unit => Some(Self::Always),
            BuiltinType::IntRange | BuiltinType::LongRange => Some(Self::Range),
            BuiltinType::Boolean | BuiltinType::Char | BuiltinType::Float | BuiltinType::Double => {
                Some(Self::Scalar)
            }
            builtin if is_integer_builtin(builtin) => Some(Self::Scalar),
            _ => None,
        }
    }

    fn inline_enum(
        inputs: &RefineInputs<'_>,
        ty: UnitTypeId,
        nominal: &UnitNominalSignature,
        seen: &mut BTreeSet<UnitTypeId>,
        allow_direct_float: bool,
    ) -> Option<Self> {
        let typed = inputs.typed;
        // A comparison inlines each concrete enum payload layout once.
        if typed.copyability(ty) != Copyability::Copyable || !seen.insert(ty) {
            return None;
        }
        let payloads = resolve_enum_runtime_payload_types(typed, ty, inputs.span).ok()?;
        // Root enums and value-class enum fields can use direct floats; nested
        // enum-in-enum payloads stay scalar-only.
        let has_float = payloads.iter().flatten().any(|field| {
            let target = match typed.types().get(*field) {
                Some(UnitTypeKind::Nullable(inner)) => *inner,
                _ => *field,
            };
            matches!(typed.types().get(target), Some(UnitTypeKind::Builtin(b)) if is_float_builtin(*b))
        });
        if has_float && (!allow_direct_float || !typed.signatures().satisfies_equatable_bound(ty)) {
            return None;
        }
        let cases = nominal
            .enum_cases()
            .iter()
            .zip(payloads)
            .map(|(case, fields)| {
                let fields = fields
                    .into_iter()
                    .map(|field| Some((field, Self::enum_payload(inputs, field, seen)?)))
                    .collect::<Option<_>>()?;
                Some(EnumCaseEquality {
                    case: case.type_symbol(),
                    fields,
                })
            })
            .collect::<Option<_>>()?;
        Some(Self::Enum(ty, cases))
    }

    fn enum_payload(
        inputs: &RefineInputs<'_>,
        ty: UnitTypeId,
        seen: &mut BTreeSet<UnitTypeId>,
    ) -> Option<Self> {
        let typed = inputs.typed;
        match typed.types().get(ty)? {
            UnitTypeKind::Builtin(builtin) => Self::builtin(*builtin)
                .filter(|plan| matches!(plan, Self::Scalar | Self::Range | Self::Always)),
            UnitTypeKind::Nullable(inner) => match typed.types().get(*inner)? {
                UnitTypeKind::Builtin(builtin) => {
                    let plan = Self::builtin(*builtin)
                        .filter(|plan| matches!(plan, Self::Scalar | Self::Range))?;
                    Some(Self::Nullable(*inner, Box::new(plan)))
                }
                UnitTypeKind::Nominal {
                    declaration,
                    arguments,
                } => {
                    let nominal = typed.signatures().declaration(*declaration)?.nominal()?;
                    if nominal.kind() != NominalKind::ValueClass {
                        return None;
                    }
                    let plan = Self::enum_value_class(
                        inputs,
                        *inner,
                        nominal,
                        arguments,
                        &mut BTreeSet::new(),
                    )?;
                    Some(Self::Nullable(*inner, Box::new(plan)))
                }
                _ => None,
            },
            UnitTypeKind::Nominal {
                declaration,
                arguments,
            } => {
                let nominal = typed.signatures().declaration(*declaration)?.nominal()?;
                if nominal.kind() == NominalKind::EnumClass {
                    return Self::inline_enum(inputs, ty, nominal, seen, false);
                }
                if nominal.kind() != NominalKind::ValueClass {
                    return None;
                }
                Self::enum_value_class(inputs, ty, nominal, arguments, &mut BTreeSet::new())
            }
            _ => None,
        }
    }

    fn enum_value_class(
        inputs: &RefineInputs<'_>,
        ty: UnitTypeId,
        nominal: &UnitNominalSignature,
        arguments: &[UnitTypeId],
        active: &mut BTreeSet<UnitTypeId>,
    ) -> Option<Self> {
        let typed = inputs.typed;
        if arguments.len() != nominal.type_parameters().len()
            || typed.copyability(ty) != Copyability::Copyable
            || !active.insert(ty)
        {
            return None;
        }
        let fields = resolve_nominal_runtime_field_types(typed, ty, nominal, arguments)
            .ok()?
            .into_iter()
            .map(|field| {
                // A nominal enum payload supports inline value-class layers. Unit
                // fields lack a first-class LLVM representation in that aggregate.
                let plan = match typed.types().get(field)? {
                    UnitTypeKind::Builtin(builtin) => {
                        if *builtin == BuiltinType::Unit {
                            return None;
                        }
                        Self::builtin(*builtin)?
                    }
                    UnitTypeKind::Nullable(inner) => match typed.types().get(*inner)? {
                        UnitTypeKind::Builtin(builtin) => {
                            let inner_plan = Self::builtin(*builtin)
                                .filter(|plan| matches!(plan, Self::Scalar | Self::Range))?;
                            Self::Nullable(*inner, Box::new(inner_plan))
                        }
                        UnitTypeKind::Nominal {
                            declaration,
                            arguments,
                        } => {
                            let nested = typed.signatures().declaration(*declaration)?.nominal()?;
                            if nested.kind() != NominalKind::ValueClass {
                                return None;
                            }
                            let inner_plan =
                                Self::enum_value_class(inputs, *inner, nested, arguments, active)?;
                            Self::Nullable(*inner, Box::new(inner_plan))
                        }
                        _ => return None,
                    },
                    UnitTypeKind::Nominal {
                        declaration,
                        arguments,
                    } => {
                        let nested = typed.signatures().declaration(*declaration)?.nominal()?;
                        if nested.kind() != NominalKind::ValueClass {
                            return None;
                        }
                        Self::enum_value_class(inputs, field, nested, arguments, active)?
                    }
                    _ => return None,
                };
                Some((field, plan))
            })
            .collect::<Option<_>>();
        active.remove(&ty);
        fields.map(Self::Fields)
    }
}
