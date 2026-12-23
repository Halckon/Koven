//! The direct lexical Map.requireValue binding and its actual source storage.
use super::*;
use lang_frontend::{
    name_resolution::UnitReferenceTarget,
    ownership_checking::{LoanKind, UnitOwnershipPlace},
    type_checking::{
        BuiltinType, NominalKind, UnitAggregateProjectionKind, UnitAggregateProjectionReceiver,
    },
};
use std::collections::{HashMap, hash_map::Entry};

type LoanKey = (UnitExpressionId, UnitExpressionId);

/// The original direct field witness requires exactly one actual Shared loan.
/// Index once, so reusing a parent for child admission does not rescan the unit.
#[derive(Default)]
pub(super) struct LoanIndex(HashMap<LoanKey, Option<usize>>);

impl LoanIndex {
    fn build(owned: &dyn UnitPreflightFacts) -> Self {
        let mut index = Self::default();
        for (ordinal, loan) in owned.loans().iter().enumerate() {
            match index.0.entry((loan.call(), loan.argument())) {
                Entry::Vacant(entry) => {
                    entry.insert(Some(ordinal));
                }
                Entry::Occupied(mut entry) => {
                    entry.insert(None);
                }
            }
        }
        index
    }
}

type Facts<'a, 'facts> = (&'a dyn UnitPreflightFacts, &'a ScopeIndexes<'facts>);

pub(super) fn admitted(
    file: &ParsedFile,
    names: &ValidatedCompilationUnitNames,
    typed: &CompilationUnitTypes,
    facts: Facts<'_, '_>,
    fact: &BorrowBindingFact<UnitExpressionId, UnitSymbolId, UnitLoanTarget>,
    source: BorrowSourceLoan<UnitExpressionId>,
    place: &UnitOwnershipPlace,
) -> bool {
    let call = source.call();
    let unit = fact.binding().source_unit();
    let initializer = fact.initializer();
    let Some(descriptor) = typed.map_require_value(call) else {
        return false;
    };
    if descriptor.expression() != call
        || descriptor.receiver() != source.argument()
        || call.source_unit() != unit
        || descriptor.receiver().source_unit() != unit
        || descriptor.key().source_unit() != unit
        || initializer.source_unit() != unit
        || place.root().source_unit() != unit
        || fact.parent().is_some()
        || crate::ssa::borrow_result_support::ungroup(
            file,
            initializer.expression(),
            fact.marker_span(),
        ) != Ok(call.expression())
    {
        return false;
    }
    if place.is_root() {
        return true;
    }
    exact_owned_field(file, names, typed, facts, fact, source, place)
}

fn exact_owned_field(
    file: &ParsedFile,
    names: &ValidatedCompilationUnitNames,
    typed: &CompilationUnitTypes,
    facts: Facts<'_, '_>,
    fact: &BorrowBindingFact<UnitExpressionId, UnitSymbolId, UnitLoanTarget>,
    source: BorrowSourceLoan<UnitExpressionId>,
    place: &UnitOwnershipPlace,
) -> bool {
    let (owned, indexes) = facts;
    let [field] = place.fields() else {
        return false;
    };
    let receiver = source.argument();
    let Some(projection) = typed.aggregate_projection(receiver) else {
        return false;
    };
    let UnitAggregateProjectionReceiver::Expression(base) = projection.receiver() else {
        return false;
    };
    let unit = receiver.source_unit();
    let nodes = file.ast().expressions();
    let Ok(base_node) = nodes.get(base.expression()) else {
        return false;
    };
    let root = place.root();
    if projection.expression() != receiver
        || projection.kind() != UnitAggregateProjectionKind::Field
        || projection.field() != *field
        || place.element().is_some()
        || base.source_unit() != unit
        || !matches!(base_node.payload(), Expression::Name)
        || owned.formed_owned_locals().binary_search(&root).is_err()
        || !names
            .names()
            .references_at(unit, base_node.span())
            .iter()
            .any(|reference| reference.target() == &UnitReferenceTarget::Symbol(root))
    {
        return false;
    }
    let Some(owner_ty) = typed.symbol_type(root) else {
        return false;
    };
    let Some(UnitTypeKind::Nominal {
        declaration,
        arguments,
    }) = typed.types().get(owner_ty)
    else {
        return false;
    };
    let Some(nominal) = typed
        .signatures()
        .declaration(*declaration)
        .and_then(|item| item.nominal())
    else {
        return false;
    };
    if nominal.kind() != NominalKind::Class
        || !arguments.is_empty()
        || typed.expression_type(base) != Some(owner_ty)
        || typed.expression_type(receiver) != Some(projection.ty())
        || !nominal.fields().iter().any(|row| row.symbol() == *field)
    {
        return false;
    }
    let loans = indexes
        .map_field_loans
        .get_or_init(|| LoanIndex::build(owned));
    loans
        .0
        .get(&(source.call(), receiver))
        .copied()
        .flatten()
        .and_then(|ordinal| owned.loans().get(ordinal))
        .is_some_and(|loan| loan.kind() == LoanKind::Shared && loan.target() == fact.origin())
}

/// Admit only a stable local String reborrow of an already admitted direct
/// Map field slot, with the ordinary unique nested lexical cleanup. Whole
/// Map aliases, multiple exits and unrelated field-result paths still use
/// their original gates.
pub(super) fn admitted_child(
    file: &ParsedFile,
    names: &ValidatedCompilationUnitNames,
    typed: &CompilationUnitTypes,
    facts: Facts<'_, '_>,
    child: &BorrowBindingFact<UnitExpressionId, UnitSymbolId, UnitLoanTarget>,
    parent_symbol: UnitSymbolId,
    place: &UnitOwnershipPlace,
) -> bool {
    let (owned, indexes) = facts;
    let unit = child.binding().source_unit();
    if place.is_root()
        || parent_symbol.source_unit() != unit
        || child.initializer().source_unit() != unit
        || child.source_loan().is_some()
        || child.storage() != BorrowBindingStorage::BorrowedStorage
        || child.marker_span().source_id() != file.source_id()
    {
        return false;
    }
    let bindings = owned.borrow_results().bindings();
    let Ok(parent_index) = bindings.binary_search_by_key(&parent_symbol, |fact| fact.binding())
    else {
        return false;
    };
    let parent = &bindings[parent_index];
    let Some(source) = parent.source_loan() else {
        return false;
    };
    let Some(descriptor) = typed.map_require_value(source.call()) else {
        return false;
    };
    let Some(ty) = typed.symbol_type(parent_symbol) else {
        return false;
    };
    if parent.storage() != BorrowBindingStorage::BorrowedStorage
        || parent.origin() != child.origin()
        || parent.marker_span().source_id() != file.source_id()
        || parent.marker_span().end() > child.marker_span().start()
        || typed.types().get(ty) != Some(&UnitTypeKind::Builtin(BuiltinType::String))
        || typed.symbol_type(child.binding()) != Some(ty)
        || descriptor.value_type() != ty
    {
        return false;
    }
    let Ok(initializer) = crate::ssa::borrow_result_support::ungroup(
        file,
        child.initializer().expression(),
        child.marker_span(),
    ) else {
        return false;
    };
    let Ok(node) = file.ast().expressions().get(initializer) else {
        return false;
    };
    if !matches!(node.payload(), Expression::Name)
        || typed.expression_type(UnitExpressionId::new(unit, initializer)) != Some(ty)
    {
        return false;
    }
    let references = names.names().references_at(unit, node.span());
    if !matches!(references, [reference] if reference.target() == &UnitReferenceTarget::Symbol(parent_symbol))
    {
        return false;
    }
    let ends = indexes
        .ends
        .get_or_init(|| lexical_end::LexicalEnds::build(owned.borrow_results().ends()));
    let Some(end) = ends.child_before_parent(child.binding(), parent_symbol) else {
        return false;
    };
    if end.source_unit() != unit
        || !file
            .ast()
            .statements()
            .get(end.statement())
            .is_ok_and(|stmt| {
                stmt.span().source_id() == file.source_id()
                    && stmt.span().end() >= child.marker_span().end()
            })
    {
        return false;
    }
    admitted(file, names, typed, facts, parent, source, place)
}
