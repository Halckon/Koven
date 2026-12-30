//! Shared read-only provenance checks for nullable When admission and construction.
//! This borrows the analysis owner's plan; it does not create frontend facts or owners.
#[path = "nullable_when/static_output.rs"]
mod static_output;
pub(super) use static_output::static_output;

use lang_frontend::{
    ast::ExpressionId,
    name_resolution::{SymbolKind, UnitSymbolId},
    ownership_checking::{
        BorrowBindingStorage, OwnershipBindingKind, UnitDropPoint, UnitLoanTarget,
        UnitNullableWhenOwnershipPlan, UnitNullableWhenUseKind,
    },
    parser::{AssignmentOperator, Expression, LiteralKind, WhenCondition, WhenEntry},
    type_checking::{
        BuiltinType, CallableResultSource, CompilationUnitTypes, Copyability, ExpressionCategory,
        IntrinsicTypeConstructor, NominalKind, NullableWhenSubjectCategory, ParameterMode,
        UnitExpressionId, UnitNullableWhenDescriptor, UnitNullableWhenDomain,
        UnitNullableWhenUseWitness, UnitStatementId, UnitTypeId, UnitTypeKind,
    },
};

use super::RefineInputs;
use crate::ssa::{
    lowering_support::{LoweringError, LoweringErrorKind, error},
    model::LoanKind,
};

/// A field read and a call argument must refer to the same non-null arm and
/// generation that supplied their view, even when a local is later reassigned.
pub(super) fn matches_non_null_arm(
    descriptor: &UnitNullableWhenDescriptor,
    witness: UnitNullableWhenUseWitness,
) -> bool {
    descriptor.expression() == witness.control()
        && descriptor.stable_symbol() == Some(witness.symbol())
        && descriptor.subject() == witness.subject()
        && descriptor.source_generation() == Some(witness.source_generation())
        && descriptor.nullable_type() == witness.nullable_type()
        && descriptor.inner_type() == witness.inner_type()
        && witness.entry_index() == 1
        && descriptor
            .entries()
            .get(1)
            .is_some_and(|arm| arm.body() == witness.body())
}

/// A synchronous borrow can use either the payload or its nullable parameter ABI.
pub(super) fn widens_borrow_argument(
    inputs: &RefineInputs<'_>,
    call: UnitExpressionId,
    witness: UnitNullableWhenUseWitness,
    mode: ParameterMode,
    parameter: UnitTypeId,
) -> bool {
    mode == ParameterMode::Borrow
        && inputs.concrete(witness.nullable_type()) == Some(parameter)
        && inputs.nullable_borrow_adaptation(call, witness.expression(), parameter)
}

/// An owned String slot with no payload use needs only its nullable tag test.
pub(in crate::ssa) fn owned_string_presence_only(
    typed: &CompilationUnitTypes,
    plan: &UnitNullableWhenOwnershipPlan,
) -> bool {
    owned_string_presence_candidate(typed, plan)
        && !typed
            .nullable_when_uses()
            .iter()
            .any(|use_| use_.control() == plan.descriptor().expression())
}

/// Ordinary Refine shares its immutable typed-use index across subset and emission.
pub(super) fn refined_owned_string_presence_only(
    inputs: &RefineInputs<'_>,
    plan: &UnitNullableWhenOwnershipPlan,
) -> bool {
    owned_string_presence_candidate(inputs.typed, plan)
        && inputs
            .nullable_when_uses(plan.descriptor().expression())
            .next()
            .is_none()
}

fn owned_string_presence_candidate(
    typed: &CompilationUnitTypes,
    plan: &UnitNullableWhenOwnershipPlan,
) -> bool {
    let descriptor = plan.descriptor();
    descriptor.source_category() == NullableWhenSubjectCategory::OwnedRoot
        && typed.types().get(descriptor.inner_type())
            == Some(&UnitTypeKind::Builtin(BuiltinType::String))
        && plan.uses().is_empty()
}

pub(super) struct Source<'a> {
    pub(super) plan: &'a UnitNullableWhenOwnershipPlan,
    pub(super) copyable_scalar: bool,
    pub(super) loan_kind: Option<LoanKind>,
    pub(super) lexical_origin: Option<&'a UnitLoanTarget>,
    /// Subject and transparent Groups in source order; drop points run leaf first.
    pub(super) operands: Vec<UnitExpressionId>,
}

/// Preserve the exact descriptor/ownership/AST identity before either consumer uses it.
/// The caller checks the concrete representation and active binding/view state.
pub(super) fn source<'i, 'a>(
    inputs: &'i RefineInputs<'a>,
    control: UnitExpressionId,
) -> Result<Source<'i>, LoweringError> {
    use UnitNullableWhenDomain::{Empty, NonNull, Null, Nullable};
    let missing = || error(LoweringErrorKind::MissingFact, inputs.span);
    let unsupported = || error(LoweringErrorKind::UnsupportedNode, inputs.span);
    // The String entry return path ends local proof views before transferring the loan.
    if inputs.carrier_return.is_some()
        || (inputs.borrow_return.is_some() && inputs.string_entry_source().is_none())
    {
        return Err(unsupported());
    }
    let descriptor = inputs
        .nullable_when_descriptor(control)
        .ok_or_else(missing)?;
    let plan = inputs.owned.nullable_when(control).ok_or_else(missing)?;
    if control.source_unit() != inputs.source_unit || plan.descriptor() != descriptor {
        return Err(missing());
    }
    let node = inputs
        .parsed
        .ast()
        .expressions()
        .get(control.expression())
        .map_err(|_| missing())?;
    let Expression::When {
        subject: Some(subject),
        entries,
        ..
    } = node.payload()
    else {
        return Err(missing());
    };
    if descriptor.expression() != control
        || descriptor.subject() != UnitExpressionId::new(inputs.source_unit, *subject)
        || inputs.typed.expression_type(descriptor.subject()) != Some(descriptor.nullable_type())
        || entries.len() != 2
        || descriptor.entries().len() != 2
        || plan.entries().len() != 2
        || descriptor.falls_through() != plan.entries().iter().any(|entry| entry.falls_through())
    {
        return Err(missing());
    }
    for (index, ((actual, entry), owned)) in entries
        .iter()
        .zip(descriptor.entries())
        .zip(plan.entries())
        .enumerate()
    {
        if entry.index() != index
            || owned.index() != index
            || entry.body() != UnitStatementId::new(inputs.source_unit, actual.body)
            || owned.body() != entry.body()
            || entry.span() != actual.span
            || entry.is_else() != actual.else_span.is_some()
            || entry.is_else() != (index == 1)
            || entry.falls_through() != owned.falls_through()
            || entry.input_domain() != if index == 0 { Nullable } else { NonNull }
            || entry.body_domain() != if index == 0 { Null } else { NonNull }
            || entry.remaining_domain() != if index == 0 { NonNull } else { Empty }
        {
            return Err(missing());
        }
    }
    let [WhenCondition::Expression(condition)] = entries[0].conditions.as_slice() else {
        return Err(missing());
    };
    let [alternative] = descriptor.entries()[0].alternatives() else {
        return Err(missing());
    };
    let condition_node = inputs
        .parsed
        .ast()
        .expressions()
        .get(*condition)
        .map_err(|_| missing())?;
    if !matches!(
        condition_node.payload(),
        Expression::Literal(LiteralKind::Null)
    ) || alternative.expression() != UnitExpressionId::new(inputs.source_unit, *condition)
        || alternative.span() != condition_node.span()
        || alternative.input_domain() != Nullable
        || alternative.matched_domain() != Null
        || alternative.remaining_domain() != NonNull
        || !entries[1].conditions.is_empty()
        || !descriptor.entries()[1].alternatives().is_empty()
    {
        return Err(missing());
    }
    let copyable_scalar =
        inputs
            .concrete(descriptor.inner_type())
            .is_some_and(|inner| match inputs.typed.types().get(inner) {
                Some(UnitTypeKind::Builtin(builtin)) => {
                    *builtin == BuiltinType::Boolean
                        || *builtin == BuiltinType::Char
                        || super::subset::integer(*builtin)
                        || crate::ssa::lowering_support::is_float_builtin(*builtin)
                }
                Some(UnitTypeKind::Nominal { declaration, .. }) => {
                    inputs.typed.copyability(inner) == Copyability::Copyable
                        && inputs
                            .typed
                            .signatures()
                            .declaration(*declaration)
                            .and_then(|sig| sig.nominal())
                            .is_some_and(|nominal| {
                                matches!(
                                    nominal.kind(),
                                    NominalKind::ValueClass | NominalKind::EnumClass
                                )
                            })
                }
                _ => false,
            });
    let mut operands = Vec::new();
    let mut current = descriptor.subject();
    loop {
        if current.source_unit() != inputs.source_unit
            || inputs.typed.expression_type(current) != Some(descriptor.nullable_type())
        {
            return Err(missing());
        }
        operands.push(current);
        let node = inputs
            .parsed
            .ast()
            .expressions()
            .get(current.expression())
            .map_err(|_| missing())?;
        if let Expression::Group { expression } = node.payload() {
            current = UnitExpressionId::new(inputs.source_unit, *expression);
        } else {
            break;
        }
    }
    use NullableWhenSubjectCategory::{BorrowRoot, InoutRoot, OwnedRoot, Temporary};
    let category = descriptor.source_category();
    let loan_kind = match (copyable_scalar, category) {
        (false, BorrowRoot) => Some(LoanKind::Shared),
        (false, InoutRoot) => Some(LoanKind::Exclusive),
        _ => None,
    };
    if loan_kind.is_some()
        && !inputs.ordinary_when(control)
        && (!inputs
            .concrete(descriptor.inner_type())
            .is_some_and(|inner| {
                matches!(
                    inputs.typed.types().get(inner),
                    Some(
                        UnitTypeKind::Builtin(BuiltinType::String)
                            | UnitTypeKind::Intrinsic {
                                constructor: IntrinsicTypeConstructor::Rc,
                                ..
                            }
                    )
                ) || category == BorrowRoot
                    && descriptor
                        .stable_symbol()
                        .and_then(|root| inputs.borrowed_nullable_class_inner(root))
                        == Some(inner)
            })
            || plan
                .uses()
                .iter()
                .any(|fact| fact.kind() != UnitNullableWhenUseKind::Observe))
    {
        return Err(unsupported());
    }
    let mut lexical_origin = None;
    match category {
        OwnedRoot | BorrowRoot | InoutRoot => {
            if !copyable_scalar && loan_kind.is_none() && category != OwnedRoot {
                return Err(unsupported());
            }
            let root = descriptor.stable_symbol().ok_or_else(unsupported)?;
            let leaf = inputs
                .parsed
                .ast()
                .expressions()
                .get(current.expression())
                .map_err(|_| missing())?;
            let span = leaf.span();
            let symbol = inputs
                .names
                .names()
                .source_units()
                .get(root.source_unit().index())
                .and_then(|unit| unit.resolution().symbols().get(root.symbol().index()))
                .ok_or_else(missing)?;
            if !matches!(
                symbol.kind(),
                SymbolKind::Variable
                    | SymbolKind::ValueParameter
                    | SymbolKind::LambdaParameter
                    | SymbolKind::ForBinding
                    | SymbolKind::DestructuringBinding
            ) || (symbol.is_synthetic() && symbol.kind() != SymbolKind::LambdaParameter)
            {
                return Err(unsupported());
            }
            let binding_matches = match (category, inputs.owned.binding_kind(root)) {
                (OwnedRoot, Some(OwnershipBindingKind::Owned))
                | (BorrowRoot, Some(OwnershipBindingKind::Shared))
                | (InoutRoot, Some(OwnershipBindingKind::Exclusive)) => true,
                (OwnedRoot, None) => {
                    matches!(
                        symbol.kind(),
                        SymbolKind::Variable | SymbolKind::DestructuringBinding
                    ) && inputs.holds_owned_local(root)
                }
                (BorrowRoot, None) if symbol.kind() == SymbolKind::Variable => {
                    let bindings = inputs.owned.borrow_results().bindings();
                    lexical_origin = bindings
                        .binary_search_by_key(&root, |binding| binding.binding())
                        .ok()
                        .map(|index| &bindings[index])
                        .filter(|binding| {
                            binding.storage() == BorrowBindingStorage::BorrowedStorage
                        })
                        .map(|binding| binding.origin());
                    lexical_origin.is_some()
                }
                _ => false,
            };
            if !binding_matches {
                return Err(missing());
            }
            if !matches!(leaf.payload(), Expression::Name)
                || descriptor.subject_reference() != Some(current)
                || descriptor
                    .source_generation()
                    .is_none_or(|generation| generation == u64::MAX)
                || plan
                    .source_place()
                    .is_none_or(|place| !place.is_root() || place.root() != root)
                || inputs.references.get(&(span.start(), span.end())).copied() != Some(root)
                || inputs.typed.symbol_type(root) != Some(descriptor.nullable_type())
                || operands.iter().any(|&operand| {
                    inputs.typed.expression_category(operand) != Some(ExpressionCategory::Place)
                })
            {
                return Err(missing());
            }
        }
        Temporary => {
            if descriptor.stable_symbol().is_some()
                || descriptor.subject_reference().is_some()
                || descriptor.source_generation().is_some()
                || plan.source_place().is_some()
                || !plan.uses().is_empty()
                || inputs.nullable_when_uses(control).next().is_some()
                || operands.iter().any(|&operand| {
                    inputs.typed.expression_category(operand) != Some(ExpressionCategory::Temporary)
                })
                || !super::drop_index::temporary_when_drop_contract(
                    inputs.drop_index,
                    inputs.owned.drops(),
                    &operands,
                    control,
                    descriptor.subject(),
                    usize::from(!copyable_scalar && descriptor.falls_through()),
                )
            {
                return Err(missing());
            }
        }
        _ => return Err(unsupported()),
    }
    Ok(Source {
        plan,
        operands,
        copyable_scalar,
        loan_kind,
        lexical_origin,
    })
}

#[derive(Clone, Copy)]
pub(super) enum CopyableWhenSelector {
    Null,
    Boolean(bool),
    /// SPEC-0954：与 inner 同类型的等值 selector，在非空边上与载荷比较。
    Value(ExpressionId),
}

/// 多分支的 `String?` 主体里以非空身份读取主体的分支。
pub(super) struct StringWhenBorrow {
    pub(super) null: Option<ExpressionId>,
    pub(super) symbol: UnitSymbolId,
    pub(super) inner: UnitTypeId,
    pub(super) narrowed_arms: Vec<usize>,
}

impl RefineInputs<'_> {
    /// 多分支 `when (s)` 没有两分支描述；分支里任何以非空身份读取 `s` 的位置（实参、扩展接收者、
    /// 初始化器、嵌套表达式）都由前端登记，与 `if (s != null)` 用同一种视图。视图在 `null` 落空的
    /// 边上形成；其他分支的非空事实由读取处重新取得视图。
    pub(super) fn string_when_else_borrow(
        &self,
        subject: ExpressionId,
        entries: &[WhenEntry],
    ) -> Option<StringWhenBorrow> {
        let node = self.parsed.ast().expressions().get(subject).ok()?;
        // 字段没有稳定身份，分支里不产生非空视图。
        if !matches!(node.payload(), Expression::Name) || self.is_field_projection(subject) {
            return None;
        }
        let span = node.span();
        let symbol = *self.references.get(&(span.start(), span.end()))?;
        let declared = self.typed.symbol_type(symbol)?;
        let nullable = self.concrete(declared)?;
        let subject = UnitExpressionId::new(self.source_unit, subject);
        if !self.is_nullable_string(nullable)
            || self.typed.expression_type(subject) != Some(declared)
        {
            return None;
        }
        let UnitTypeKind::Nullable(inner) = *self.typed.types().get(nullable)? else {
            return None;
        };
        let null = entries.iter().find_map(|entry| {
            entry.conditions.iter().find_map(|condition| {
                let WhenCondition::Expression(candidate) = condition else {
                    return None;
                };
                matches!(
                    self.copyable_when_selector(*candidate),
                    Some(CopyableWhenSelector::Null)
                )
                .then_some(*candidate)
            })
        });
        let ast = self.parsed.ast();
        let reads: Vec<_> = self
            .typed
            .non_null_uses()
            .iter()
            .filter(|fact| {
                fact.string_when_subject() == Some(subject)
                    && fact.symbol() == symbol
                    && fact.declared_type() == declared
                    && self.concrete(fact.narrowed_type()) == Some(inner)
                    // 整体替换不读取旧值；主体可能在进入分支时就已析构。
                    && !self.replaced_whole(fact.expression())
            })
            .filter_map(|fact| ast.expressions().get(fact.expression().expression()).ok())
            .map(|read| read.span())
            .collect();
        let narrowed_arms: Vec<_> = entries
            .iter()
            .enumerate()
            .filter(|(_, arm)| {
                ast.statements().get(arm.body).is_ok_and(|body| {
                    reads
                        .iter()
                        .any(|read| crate::ssa::unit_lower::span_contains(body.span(), *read))
                })
            })
            .map(|(index, _)| index)
            .collect();
        (!narrowed_arms.is_empty()).then_some(StringWhenBorrow {
            null,
            symbol,
            inner,
            narrowed_arms,
        })
    }

    fn replaced_whole(&self, place: UnitExpressionId) -> bool {
        self.typed.assignments().iter().any(|assignment| {
            assignment.operator() == AssignmentOperator::Assign && assignment.target() == place
        })
    }

    /// `T?` 的 `T`，仅限 Copyable 存储。
    pub(super) fn copyable_nullable_inner(&self, ty: UnitTypeId) -> Option<UnitTypeId> {
        match self.typed.types().get(ty)? {
            UnitTypeKind::Nullable(inner)
                if self.typed.copyability(ty) == Copyability::Copyable =>
            {
                self.concrete(*inner)
            }
            _ => None,
        }
    }

    /// SPEC-0954：可空 Copyable 标量主体（`Boolean?`、`Char?` 与整数可空）的 inner 类型。
    pub(super) fn nullable_scalar_inner(&self, subject: ExpressionId) -> Option<UnitTypeId> {
        let nullable = self
            .typed
            .expression_type(UnitExpressionId::new(self.source_unit, subject))?;
        let types = self.typed.types();
        let UnitTypeKind::Nullable(inner) = types.get(self.concrete(nullable)?)? else {
            return None;
        };
        let ok = match types.get(*inner) {
            Some(UnitTypeKind::Builtin(builtin)) => {
                matches!(builtin, BuiltinType::Boolean | BuiltinType::Char)
                    || super::subset::integer(*builtin)
                    || crate::ssa::lowering_support::is_float_builtin(*builtin)
            }
            Some(UnitTypeKind::Nominal { declaration, .. }) => {
                self.typed.copyability(*inner) == Copyability::Copyable
                    && self
                        .typed
                        .signatures()
                        .declaration(*declaration)
                        .and_then(|sig| sig.nominal())
                        .is_some_and(|nominal| {
                            matches!(
                                nominal.kind(),
                                NominalKind::ValueClass | NominalKind::EnumClass
                            )
                        })
                    && super::value_equality::ValueEquality::nominal(self, *inner, *inner).is_some()
            }
            _ => false,
        };
        ok.then_some(*inner)
    }

    /// SPEC-1194：可空 Copyable `enum class` 主体（如 `Color?` / `Opt?`）的 inner 类型。
    pub(super) fn nullable_copyable_enum_inner(&self, subject: ExpressionId) -> Option<UnitTypeId> {
        let nullable = self
            .typed
            .expression_type(UnitExpressionId::new(self.source_unit, subject))?;
        let types = self.typed.types();
        let UnitTypeKind::Nullable(inner) = types.get(self.concrete(nullable)?)? else {
            return None;
        };
        matches!(types.get(*inner), Some(UnitTypeKind::Nominal { declaration, .. })
            if self.typed.copyability(*inner) == Copyability::Copyable
                && self
                    .typed
                    .signatures()
                    .declaration(*declaration)
                    .and_then(|sig| sig.nominal())
                    .is_some_and(|nominal| nominal.kind() == NominalKind::EnumClass))
        .then_some(*inner)
    }

    /// SPEC-1341：可空 MoveOnly `enum class` 主体（如 `E?`）的 inner 类型。
    pub(super) fn nullable_move_enum_inner(&self, subject: ExpressionId) -> Option<UnitTypeId> {
        let nullable = self
            .typed
            .expression_type(UnitExpressionId::new(self.source_unit, subject))?;
        let types = self.typed.types();
        let UnitTypeKind::Nullable(inner) = types.get(self.concrete(nullable)?)? else {
            return None;
        };
        matches!(types.get(*inner), Some(UnitTypeKind::Nominal { declaration, .. })
            if self.typed.copyability(*inner) == Copyability::MoveOnly
                && self
                    .typed
                    .signatures()
                    .declaration(*declaration)
                    .and_then(|sig| sig.nominal())
                    .is_some_and(|nominal| nominal.kind() == NominalKind::EnumClass))
        .then_some(*inner)
    }

    /// SPEC-1197：Copyable `value class` 主体（存在结构相等计划时）。
    pub(super) fn copyable_value_class_type(&self, ty: UnitTypeId) -> bool {
        let Some(concrete) = self.concrete(ty) else {
            return false;
        };
        matches!(self.typed.types().get(concrete), Some(UnitTypeKind::Nominal { declaration, .. })
            if self.typed.copyability(concrete) == Copyability::Copyable
                && self
                    .typed
                    .signatures()
                    .declaration(*declaration)
                    .and_then(|sig| sig.nominal())
                    .is_some_and(|nominal| nominal.kind() == NominalKind::ValueClass))
            && super::value_equality::ValueEquality::nominal(self, concrete, concrete).is_some()
    }

    /// SPEC-1197：可空 Copyable `value class` 主体（如 `Tag?`）的 inner 类型。
    pub(super) fn nullable_copyable_value_class_inner(
        &self,
        subject: ExpressionId,
    ) -> Option<UnitTypeId> {
        let nullable = self
            .typed
            .expression_type(UnitExpressionId::new(self.source_unit, subject))?;
        let UnitTypeKind::Nullable(inner) = self.typed.types().get(self.concrete(nullable)?)?
        else {
            return None;
        };
        self.copyable_value_class_type(*inner).then_some(*inner)
    }

    /// Decode the canonical literal for a checked finite-domain selector.
    pub(super) fn copyable_when_selector(
        &self,
        mut selector: ExpressionId,
    ) -> Option<CopyableWhenSelector> {
        loop {
            match self
                .parsed
                .ast()
                .expressions()
                .get(selector)
                .ok()?
                .payload()
            {
                Expression::Group { expression } => selector = *expression,
                Expression::Literal(LiteralKind::Null) => return Some(CopyableWhenSelector::Null),
                Expression::Literal(LiteralKind::Boolean(value)) => {
                    return Some(CopyableWhenSelector::Boolean(*value));
                }
                _ => return None,
            }
        }
    }
}
