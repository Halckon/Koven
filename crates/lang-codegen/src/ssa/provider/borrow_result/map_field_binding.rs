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
        || crate::ssa::borrow_result_support::ungroup(
            file,
            initializer.expression(),
            fact.marker_span(),
        ) != Ok(call.expression())
    {
        return false;
    }
    // `borrow val j = h.m; borrow val v = j.requireValue(k)`：接收者就是别名 `j`，
    // 来源仍是 `j` 所借的 Map；`j` 由它自己的准入判断。
    if let Some(parent) = fact.parent() {
        return crate::ssa::borrow_result_support::ungroup(
            file,
            source.argument().expression(),
            fact.marker_span(),
        )
        .is_ok_and(|receiver| branch_declaration::is_symbol(file, names, receiver, parent));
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
    exact_owned_field_with(
        file,
        names,
        typed,
        owned.formed_owned_locals(),
        (fact, source, place),
        |call, receiver, target| {
            let loans = indexes
                .map_field_loans
                .get_or_init(|| LoanIndex::build(owned));
            loans
                .0
                .get(&(call, receiver))
                .copied()
                .flatten()
                .and_then(|ordinal| owned.loans().get(ordinal))
                .is_some_and(|loan| loan.kind() == LoanKind::Shared && loan.target() == target)
        },
    )
}

fn exact_owned_field_with(
    file: &ParsedFile,
    names: &ValidatedCompilationUnitNames,
    typed: &CompilationUnitTypes,
    formed_owned_locals: &[UnitSymbolId],
    evidence: (
        &BorrowBindingFact<UnitExpressionId, UnitSymbolId, UnitLoanTarget>,
        BorrowSourceLoan<UnitExpressionId>,
        &UnitOwnershipPlace,
    ),
    exact_source: impl FnOnce(UnitExpressionId, UnitExpressionId, &UnitLoanTarget) -> bool,
) -> bool {
    let (fact, source, place) = evidence;
    let Some(fields) = place.as_field_path() else {
        return false;
    };
    stable_owned_field_path(
        file,
        names,
        typed,
        formed_owned_locals,
        source.argument(),
        place.root(),
        fields,
    ) && exact_source(source.call(), source.argument(), fact.origin())
}

/// Walk the existing source-qualified field path all the way back to its
/// actual formed local. Each step consumes exactly one field identity from
/// the ordinary ownership place and one matching typed field projection.
/// This is not a general projected expression/alias or a new receiver ABI.
fn stable_owned_field_path(
    file: &ParsedFile,
    names: &ValidatedCompilationUnitNames,
    typed: &CompilationUnitTypes,
    formed_owned_locals: &[UnitSymbolId],
    receiver: UnitExpressionId,
    root: UnitSymbolId,
    fields: &[UnitSymbolId],
) -> bool {
    let unit = receiver.source_unit();
    if fields.is_empty()
        || root.source_unit() != unit
        || formed_owned_locals.binary_search(&root).is_err()
    {
        return false;
    }
    let nodes = file.ast().expressions();
    let mut at = receiver;
    for &field in fields.iter().rev() {
        let Some(projection) = typed.aggregate_projection(at) else {
            return false;
        };
        let UnitAggregateProjectionReceiver::Expression(base) = projection.receiver() else {
            return false;
        };
        if projection.expression() != at
            || projection.kind() != UnitAggregateProjectionKind::Field
            || projection.field() != field
            || base.source_unit() != unit
            || !nodes
                .get(at.expression())
                .is_ok_and(|node| matches!(node.payload(), Expression::Member { safe: false, .. }))
            || typed.expression_type(at) != Some(projection.ty())
        {
            return false;
        }
        let Some(base_ty) = typed.expression_type(base) else {
            return false;
        };
        let Some(UnitTypeKind::Nominal {
            declaration,
            arguments,
        }) = typed.types().get(base_ty)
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
            || !nominal.type_parameters().is_empty()
        {
            return false;
        }
        let mut matched = nominal.fields().iter().filter(|row| row.symbol() == field);
        if matched.next().is_none_or(|row| row.ty() != projection.ty()) || matched.next().is_some()
        {
            return false;
        }
        at = base;
    }
    let Ok(node) = nodes.get(at.expression()) else {
        return false;
    };
    matches!(node.payload(), Expression::Name)
        && typed
            .symbol_type(root)
            .is_some_and(|ty| typed.expression_type(at) == Some(ty))
        && matches!(names.names().references_at(unit, node.span()), [reference]
            if reference.target() == &UnitReferenceTarget::Symbol(root))
}

#[cfg(test)]
mod nested_field_path;

/// Authenticate the actual payload field without changing the conservative
/// canonical source lease. Both immediate and persistent child consumers
/// must additionally establish their own independent retirement contract.
pub(in crate::ssa) fn projected_string_parent(
    file: &ParsedFile,
    names: &ValidatedCompilationUnitNames,
    typed: &CompilationUnitTypes,
    formed_owned_locals: &[UnitSymbolId],
    parent: &BorrowBindingFact<UnitExpressionId, UnitSymbolId, UnitLoanTarget>,
    member: UnitExpressionId,
    exact_source: impl FnOnce(UnitExpressionId, UnitExpressionId, &UnitLoanTarget) -> bool,
) -> bool {
    projected_string_parent_with_path(
        file,
        names,
        typed,
        formed_owned_locals,
        (parent, member),
        ProjectedMapPath::Direct,
        exact_source,
    )
}

// The immediate consumer retains its existing one-field contract. Only
// the independently proved lexical child may use exactly two or three fields.
#[derive(Clone, Copy)]
enum ProjectedMapPath {
    Direct,
    LexicalChild,
}

fn projected_string_parent_with_path(
    file: &ParsedFile,
    names: &ValidatedCompilationUnitNames,
    typed: &CompilationUnitTypes,
    formed_owned_locals: &[UnitSymbolId],
    payload: (
        &BorrowBindingFact<UnitExpressionId, UnitSymbolId, UnitLoanTarget>,
        UnitExpressionId,
    ),
    path: ProjectedMapPath,
    exact_source: impl FnOnce(UnitExpressionId, UnitExpressionId, &UnitLoanTarget) -> bool,
) -> bool {
    let (parent, member) = payload;
    let unit = parent.binding().source_unit();
    let Some(source) = parent.source_loan() else {
        return false;
    };
    let UnitLoanTarget::Place(place) = parent.origin() else {
        return false;
    };
    let Some(map) = typed.map_require_value(source.call()) else {
        return false;
    };
    let Some(parent_ty) = typed.symbol_type(parent.binding()) else {
        return false;
    };
    let Some(string) = typed.types().builtin(BuiltinType::String) else {
        return false;
    };
    if !file
        .ast()
        .expressions()
        .get(member.expression())
        .is_ok_and(|node| matches!(node.payload(), Expression::Member { safe: false, .. }))
    {
        return false;
    }
    let Some(projection) = typed.aggregate_projection(member) else {
        return false;
    };
    let UnitAggregateProjectionReceiver::Expression(receiver) = projection.receiver() else {
        return false;
    };
    let Ok(node) = file.ast().expressions().get(receiver.expression()) else {
        return false;
    };
    let Some(UnitTypeKind::Nominal {
        declaration,
        arguments,
    }) = typed.types().get(parent_ty)
    else {
        return false;
    };
    let Some(nominal) = typed
        .signatures()
        .declaration(*declaration)
        .and_then(|row| row.nominal())
    else {
        return false;
    };
    if member.source_unit() != unit
        || receiver.source_unit() != unit
        || parent.storage() != BorrowBindingStorage::BorrowedStorage
        || parent.parent().is_some()
        || parent.initializer() != source.call()
        || source.call().source_unit() != unit
        || source.argument().source_unit() != unit
        || map.key().source_unit() != unit
        || place.root().source_unit() != unit
        || place.is_root()
        || parent.marker_span().source_id() != file.source_id()
        || projection.expression() != member
        || projection.kind() != UnitAggregateProjectionKind::Field
        || projection.ty() != string
        || typed.expression_type(member) != Some(string)
        || typed.expression_category(member)
            != Some(lang_frontend::type_checking::ExpressionCategory::Place)
        || typed.expression_type(receiver) != Some(parent_ty)
        || !matches!(node.payload(), Expression::Name)
        || !matches!(names.names().references_at(unit, node.span()), [reference] if reference.target() == &UnitReferenceTarget::Symbol(parent.binding()))
        || nominal.kind() != NominalKind::ValueClass
        || !arguments.is_empty()
        || !nominal.type_parameters().is_empty()
        || typed.copyability(parent_ty) != lang_frontend::type_checking::Copyability::MoveOnly
        || !nominal
            .fields()
            .iter()
            .any(|row| row.symbol() == projection.field() && row.ty() == string)
        || map.expression() != source.call()
        || map.receiver() != source.argument()
        || map.value_type() != parent_ty
    {
        return false;
    }
    let Some(map_ty) = typed.expression_type(source.argument()) else {
        return false;
    };
    if !matches!(typed.types().get(map_ty), Some(UnitTypeKind::Intrinsic {
        constructor: IntrinsicTypeConstructor::Map | IntrinsicTypeConstructor::MutableMap, arguments
    }) if arguments.as_slice() == [map.key_type(), parent_ty])
    {
        return false;
    }
    match place.as_field_path() {
        Some([map_field]) => {
            let Some(map_projection) = typed.aggregate_projection(source.argument()) else {
                return false;
            };
            let UnitAggregateProjectionReceiver::Expression(base) = map_projection.receiver()
            else {
                return false;
            };
            let Ok(base_node) = file.ast().expressions().get(base.expression()) else {
                return false;
            };
            if base.source_unit() != unit
                || !matches!(names.names().references_at(unit, base_node.span()), [reference] if reference.target() == &UnitReferenceTarget::Symbol(place.root()))
            {
                return false;
            }
            let Some(owner_ty) = typed.symbol_type(place.root()) else {
                return false;
            };
            let Some(UnitTypeKind::Nominal {
                declaration,
                arguments,
            }) = typed.types().get(owner_ty)
            else {
                return false;
            };
            if !arguments.is_empty()
                || !typed
                    .signatures()
                    .declaration(*declaration)
                    .and_then(|row| row.nominal())
                    .is_some_and(|nominal| {
                        nominal.kind() == NominalKind::Class
                            && nominal.type_parameters().is_empty()
                            && nominal
                                .fields()
                                .iter()
                                .any(|row| row.symbol() == *map_field && row.ty() == map_ty)
                    })
            {
                return false;
            }
        }
        Some([_, _] | [_, _, _]) if matches!(path, ProjectedMapPath::LexicalChild) => {}
        _ => return false,
    }
    // This existing proof authenticates every actual class-field projection
    // in source order, then its formed local root and unique Shared origin.
    // For the bounded lexical child no weaker prefix is sufficient.
    exact_owned_field_with(
        file,
        names,
        typed,
        formed_owned_locals,
        (parent, source, place),
        exact_source,
    )
}

/// Admit only a stable local String reborrow of an already admitted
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
    let initializer_id = UnitExpressionId::new(unit, initializer);
    // Preserve the original same-storage String Name reborrow (including groups).
    if matches!(node.payload(), Expression::Name) {
        return typed.types().get(ty) == Some(&UnitTypeKind::Builtin(BuiltinType::String))
            && typed.symbol_type(child.binding()) == Some(ty)
            && typed.expression_type(initializer_id) == Some(ty)
            && matches!(names.names().references_at(unit, node.span()), [reference]
                if reference.target() == &UnitReferenceTarget::Symbol(parent_symbol))
            && admitted(file, names, typed, facts, parent, source, place);
    }
    // The addressable payload is a distinct String field, but its ordinary
    // lexical source lease is still the exact parent Map slot loan. Do not
    // treat the conservative lease as a path to this field.
    // Member admission must not inherit the legacy Name path's arbitrary
    // binary-search choice when there is a duplicate binding row.
    let exact_binding = |symbol, expected: &BorrowBindingFact<_, _, _>| {
        let first = bindings.partition_point(|fact| fact.binding() < symbol);
        let last = bindings.partition_point(|fact| fact.binding() <= symbol);
        matches!(&bindings[first..last], [actual] if actual == expected)
    };
    if !exact_binding(parent_symbol, parent) || !exact_binding(child.binding(), child) {
        return false;
    }
    let Some(child_ty) = typed.symbol_type(child.binding()) else {
        return false;
    };
    if child.initializer() != initializer_id
        || child.parent() != Some(parent_symbol)
        || !matches!(node.payload(), Expression::Member { safe: false, .. })
        || typed.types().get(child_ty) != Some(&UnitTypeKind::Builtin(BuiltinType::String))
        || typed.expression_type(initializer_id) != Some(child_ty)
    {
        return false;
    }
    let loans = indexes
        .map_field_loans
        .get_or_init(|| LoanIndex::build(owned));
    projected_string_parent_with_path(
        file,
        names,
        typed,
        owned.formed_owned_locals(),
        (parent, initializer_id),
        ProjectedMapPath::LexicalChild,
        |call, argument, target| {
            loans
                .0
                .get(&(call, argument))
                .copied()
                .flatten()
                .and_then(|ordinal| owned.loans().get(ordinal))
                .is_some_and(|loan| loan.kind() == LoanKind::Shared && loan.target() == target)
        },
    )
}
