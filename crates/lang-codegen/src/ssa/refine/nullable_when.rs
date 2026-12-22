//! Shared read-only provenance checks for nullable When admission and construction.
//! This borrows the analysis owner's plan; it does not create frontend facts or owners.
#[path = "nullable_when/factory_overwrite.rs"]
mod factory_overwrite;
pub(super) use factory_overwrite::owned_class_factory_overwrite_target;

#[path = "nullable_when/read_then_clear.rs"]
mod read_then_clear;
pub(super) use read_then_clear::owned_class_observe_then_clear_target;
pub(super) use read_then_clear::static_output;

use lang_frontend::{
    ast::ExpressionId,
    name_resolution::{SymbolKind, UnitSymbolId},
    ownership_checking::{
        BorrowBindingStorage, ConstructionRootKind, OwnershipBindingKind,
        UnitCallArgumentOwnershipKind, UnitDropPoint, UnitLoanTarget,
        UnitNullableWhenOwnershipPlan, UnitNullableWhenUseKind,
    },
    parser::{AssignmentOperator, Expression, LiteralKind, Statement, WhenCondition, WhenEntry},
    type_checking::{
        BuiltinType, CallableResultSource, CompilationUnitTypes, Copyability, ExpressionCategory,
        IntrinsicTypeConstructor, NominalKind, NullableWhenSubjectCategory, ParameterMode,
        UnitCallTarget, UnitConstructionTarget, UnitExpressionId, UnitNullableWhenDescriptor,
        UnitNullableWhenDomain, UnitNullableWhenUseWitness, UnitStatementId, UnitTypeId,
        UnitTypeKind,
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

/// A synchronous String observation can use either the payload or its niche nullable ABI.
pub(super) fn widens_string_argument(
    inputs: &RefineInputs<'_>,
    witness: UnitNullableWhenUseWitness,
    mode: ParameterMode,
    parameter: UnitTypeId,
) -> bool {
    mode == ParameterMode::Borrow
        && inputs.concrete(witness.nullable_type()) == Some(parameter)
        && inputs.string_borrow_adaptation(witness.expression(), parameter)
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

/// The initial narrowed target is a write, not an actual payload read. In
/// this slice the selected non-null arm directly starts by replacing it.
pub(super) fn owned_class_replacement_target(
    inputs: &RefineInputs<'_>,
    plan: &UnitNullableWhenOwnershipPlan,
) -> Option<UnitExpressionId> {
    let descriptor = plan.descriptor();
    let root = descriptor.stable_symbol()?;
    if descriptor.source_category() != NullableWhenSubjectCategory::OwnedRoot
        || !plan.uses().is_empty()
        || !matches!(
            inputs.typed.types().get(inputs.concrete(descriptor.inner_type())?),
            Some(UnitTypeKind::Nominal { declaration, .. })
                if inputs.typed.signatures().declaration(*declaration)
                    .and_then(|entry| entry.nominal())
                    .is_some_and(|nominal| nominal.kind() == NominalKind::Class)
        )
    {
        return None;
    }
    let [_, arm] = descriptor.entries() else {
        return None;
    };
    let ast = inputs.parsed.ast();
    let Statement::ControlBody { elements } =
        ast.statements().get(arm.body().statement()).ok()?.payload()
    else {
        return None;
    };
    let Statement::Expression { expression } =
        ast.statements().get(*elements.first()?).ok()?.payload()
    else {
        return None;
    };
    let Expression::Assignment {
        operator: AssignmentOperator::Assign,
        target,
        value,
        ..
    } = ast.expressions().get(*expression).ok()?.payload()
    else {
        return None;
    };
    if !matches!(
        ast.expressions().get(*target).ok()?.payload(),
        Expression::Name
    ) {
        return None;
    }
    let value_id = UnitExpressionId::new(inputs.source_unit, *value);
    match ast.expressions().get(*value).ok()?.payload() {
        Expression::Name => {}
        Expression::Literal(LiteralKind::Null) => {
            let inner = inputs.concrete(descriptor.inner_type())?;
            if inputs.typed.is_resource_type(inner) != Some(false)
                || !matches!(
                    inputs.typed.types().get(inner),
                    Some(UnitTypeKind::Nominal { arguments, .. }) if arguments.is_empty()
                )
                || inputs.typed.expression_type(value_id) != Some(descriptor.nullable_type())
            {
                return None;
            }
        }
        Expression::Call { arguments, .. } if arguments.is_empty() => {
            checked_empty_replacement_construction(inputs, descriptor.inner_type(), value_id)?;
        }
        _ => return None,
    }
    let assignment = inputs
        .typed
        .assignment(UnitExpressionId::new(inputs.source_unit, *expression))?;
    if assignment.target() != UnitExpressionId::new(inputs.source_unit, *target)
        || assignment.value() != value_id
    {
        return None;
    }
    let target = assignment.target();
    let mut uses = inputs.nullable_when_uses(descriptor.expression());
    let use_ = uses.next()?;
    if uses.next().is_some()
        || use_.reference() != target
        || use_.expression() != target
        || use_.symbol() != root
        || use_.entry_index() != 1
        || use_.body() != arm.body()
        || use_.subject() != descriptor.subject()
        || Some(use_.source_generation()) != descriptor.source_generation()
        || assignment.operator() != AssignmentOperator::Assign
        || assignment.target_type() != descriptor.nullable_type()
        || !assignment.falls_through()
        || !inputs.has_named_drop_at(UnitDropPoint::AfterExpression(descriptor.subject()), root)
    {
        return None;
    }
    Some(target)
}

// Only an empty primary constructor is in this slice. A general call or
// constructor operand can access the old storage, diverge, or introduce
// additional obligations; none can rely on the write-only evidence here.
fn checked_empty_replacement_construction(
    inputs: &RefineInputs<'_>,
    inner: UnitTypeId,
    value: UnitExpressionId,
) -> Option<()> {
    let typed = inputs.typed;
    let inner = inputs.concrete(inner)?;
    let Some(UnitTypeKind::Nominal {
        declaration,
        arguments,
    }) = typed.types().get(inner)
    else {
        return None;
    };
    let nominal = typed.signatures().declaration(*declaration)?.nominal()?;
    let construction = typed.construction(value)?;
    let plan = inputs.unique_construction_plan(value)?;
    let root = plan.root_obligation()?;
    (nominal.kind() == NominalKind::Class
        && arguments.is_empty()
        && nominal.fields().is_empty()
        && typed.is_resource_type(inner) == Some(false)
        && construction.expression() == value
        && construction.target() == UnitConstructionTarget::Nominal(*declaration)
        && construction.instance().type_arguments().is_empty()
        && construction.arguments().is_empty()
        && inputs.concrete(construction.result_type()) == Some(inner)
        && typed.expression_falls_through(value) == Some(true)
        && plan.target() == construction.target()
        && plan.deliveries().is_empty()
        && plan.terminating_operand().is_none()
        && root.kind() == ConstructionRootKind::HeapOwner
        && root.construction() == value
        && inputs.concrete(root.result_type()) == Some(inner))
    .then_some(())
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
                ) || descriptor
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
                SymbolKind::Variable | SymbolKind::ValueParameter
            ) || symbol.is_synthetic()
            {
                return Err(unsupported());
            }
            let binding_matches = match (category, inputs.owned.binding_kind(root)) {
                (OwnedRoot, Some(OwnershipBindingKind::Owned))
                | (BorrowRoot, Some(OwnershipBindingKind::Shared))
                | (InoutRoot, Some(OwnershipBindingKind::Exclusive)) => true,
                (OwnedRoot, None) => {
                    symbol.kind() == SymbolKind::Variable
                        && inputs.owned.formed_owned_locals().contains(&root)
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

pub(super) struct StringWhenBorrow {
    pub(super) null: ExpressionId,
    pub(super) symbol: UnitSymbolId,
    pub(super) inner: UnitTypeId,
    pub(super) arguments: Vec<UnitExpressionId>,
    pub(super) narrowed_arms: Vec<usize>,
}

impl RefineInputs<'_> {
    /// Literal String matches have no two-arm descriptor. Only the subject's
    /// checked shared argument in the final else needs a view on the null miss.
    pub(super) fn string_when_else_borrow(
        &self,
        subject: ExpressionId,
        entries: &[WhenEntry],
    ) -> Option<StringWhenBorrow> {
        let node = self.parsed.ast().expressions().get(subject).ok()?;
        if !matches!(node.payload(), Expression::Name) {
            return None;
        }
        let span = node.span();
        let symbol = *self.references.get(&(span.start(), span.end()))?;
        let declared = self.typed.symbol_type(symbol)?;
        let nullable = self.concrete(declared)?;
        if !self.is_nullable_string(nullable)
            || self
                .typed
                .expression_type(UnitExpressionId::new(self.source_unit, subject))
                != Some(declared)
        {
            return None;
        }
        let UnitTypeKind::Nullable(inner) = *self.typed.types().get(nullable)? else {
            return None;
        };
        let (null_entry, null) = entries
            .iter()
            .enumerate()
            .find_map(|(entry_index, entry)| {
                entry.conditions.iter().find_map(|condition| {
                    let WhenCondition::Expression(candidate) = condition else {
                        return None;
                    };
                    matches!(
                        self.copyable_when_selector(*candidate),
                        Some(CopyableWhenSelector::Null)
                    )
                    .then_some((entry_index, *candidate))
                })
            })?;
        let index = self.drop_index?;
        let ast = self.parsed.ast();
        let mut arguments = Vec::new();
        let mut narrowed_arms = Vec::new();
        for (arm_index, arm) in entries.iter().enumerate() {
            if arm_index <= null_entry {
                continue;
            }
            let statements = match ast.statements().get(arm.body).ok()?.payload() {
                Statement::ControlBody { elements } => elements.as_slice(),
                _ => std::slice::from_ref(&arm.body),
            };
            let ungroup =
                |expr| crate::ssa::borrow_result_support::ungroup(self.parsed, expr, arm.span).ok();
            let arm_start = arguments.len();
            for &statement in statements {
                let Statement::Expression { expression } =
                    ast.statements().get(statement).ok()?.payload()
                else {
                    continue;
                };
                // Do not admit uses from a callback or an independently guarded nested arm.
                let mut call = ungroup(*expression)?;
                if let Expression::Return {
                    value: Some(value), ..
                } = ast.expressions().get(call).ok()?.payload()
                {
                    call = ungroup(*value)?;
                }
                let call = UnitExpressionId::new(self.source_unit, call);
                let Some(callee) = self.typed.call(call) else {
                    continue;
                };
                if callee.receiver().is_some()
                    || callee.result_source() != CallableResultSource::Owned
                    || !(matches!(callee.target(), UnitCallTarget::Declaration(_))
                        || callee.prints_line())
                {
                    continue;
                }
                let contracts = self.owned.call_argument_contracts();
                for &row in index.argument_contract_rows(call, contracts) {
                    let contract = &contracts[row];
                    let argument = contract.argument();
                    if contract.kind() == UnitCallArgumentOwnershipKind::SharedLoan
                        && contract.category() == ExpressionCategory::Place
                        && !contract.crosses_thread()
                        && self.concrete(contract.parameter_type()) == Some(inner)
                        && let Some(fact) =
                            index.fresh_non_null_use(argument, self.typed.non_null_uses())
                        && fact.string_when_subject()
                            == Some(UnitExpressionId::new(self.source_unit, subject))
                        && fact.symbol() == symbol
                        && fact.declared_type() == declared
                        && self.concrete(fact.narrowed_type()) == Some(inner)
                        && self.has_shared_call_place(call, argument, symbol, &[])
                    {
                        arguments.push(argument);
                    }
                }
            }
            if arguments.len() > arm_start {
                narrowed_arms.push(arm_index);
            }
        }
        (!arguments.is_empty()).then_some(StringWhenBorrow {
            null,
            symbol,
            inner,
            arguments,
            narrowed_arms,
        })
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
