//! The direct lexical Map.requireValue binding and its actual source storage.
use super::*;
use lang_frontend::{
    name_resolution::UnitReferenceTarget,
    ownership_checking::{LoanKind, UnitOwnershipPlace},
    type_checking::{NominalKind, UnitAggregateProjectionKind, UnitAggregateProjectionReceiver},
};

pub(super) fn admitted(
    file: &ParsedFile,
    names: &ValidatedCompilationUnitNames,
    typed: &CompilationUnitTypes,
    owned: &dyn UnitPreflightFacts,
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
    exact_owned_field(file, names, typed, owned, fact, source, place)
}

fn exact_owned_field(
    file: &ParsedFile,
    names: &ValidatedCompilationUnitNames,
    typed: &CompilationUnitTypes,
    owned: &dyn UnitPreflightFacts,
    fact: &BorrowBindingFact<UnitExpressionId, UnitSymbolId, UnitLoanTarget>,
    source: BorrowSourceLoan<UnitExpressionId>,
    place: &UnitOwnershipPlace,
) -> bool {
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
        || !names.names().references().iter().any(|reference| {
            reference.source_unit() == unit
                && reference.span() == base_node.span()
                && reference.target() == &UnitReferenceTarget::Symbol(root)
        })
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
    let mut loans = owned
        .loans()
        .iter()
        .filter(|loan| loan.call() == source.call() && loan.argument() == receiver);
    loans.next().is_some_and(|loan| {
        loan.kind() == LoanKind::Shared && loan.target() == fact.origin() && loans.next().is_none()
    })
}
