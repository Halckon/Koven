//! Admit the local Range descriptor and its direct metadata child.
use super::*;

// The lexical exception applies only to descriptor owners and direct metadata
// children that the refine range builder can recognize.
pub(super) fn is_local_range_binding(
    file: &lang_frontend::parser::ParsedFile,
    names: &ValidatedCompilationUnitNames,
    typed: &CompilationUnitTypes,
    owned: &dyn UnitPreflightFacts,
    fact: &BorrowBindingFact<UnitExpressionId, UnitSymbolId, UnitLoanTarget>,
) -> bool {
    let source_unit = fact.binding().source_unit();
    if fact.initializer().source_unit() != source_unit
        || !matches!(fact.origin(), UnitLoanTarget::Place(place) if place.is_root())
    {
        return false;
    }
    let Ok(expression) = crate::ssa::borrow_result_support::ungroup(
        file,
        fact.initializer().expression(),
        fact.marker_span(),
    ) else {
        return false;
    };
    let id = UnitExpressionId::new(source_unit, expression);
    let ty = typed.expression_type(id);
    if ty != typed.symbol_type(fact.binding())
        || !matches!(
            ty.and_then(|ty| typed.types().get(ty)),
            Some(UnitTypeKind::Intrinsic {
                constructor: IntrinsicTypeConstructor::View,
                ..
            })
        )
    {
        return false;
    }
    match fact.storage() {
        BorrowBindingStorage::NewRangeDescriptor => {
            fact.source_loan().is_some_and(|loan| loan.call() == id)
                && typed.call(id).is_some_and(|call| {
                    matches!(call.result_source(), CallableResultSource::Carrier(_))
                })
        }
        BorrowBindingStorage::BorrowedCarrierMetadata if fact.source_loan().is_none() => {
            let Some(parent) = fact
                .parent()
                .filter(|parent| parent.source_unit() == source_unit)
            else {
                return false;
            };
            let bindings = owned.borrow_results().bindings();
            let Ok(index) = bindings.binary_search_by_key(&parent, |binding| binding.binding())
            else {
                return false;
            };
            let parent_fact = &bindings[index];
            parent_fact.storage() == BorrowBindingStorage::NewRangeDescriptor
                && parent_fact.origin() == fact.origin()
                && typed.symbol_type(parent) == ty
                && file.ast().expressions().get(expression).is_ok_and(|node| {
                    matches!(node.payload(), Expression::Name)
                        && names.names().references().iter().any(|reference| {
                            reference.source_unit() == source_unit
                                && reference.span() == node.span()
                                && reference.target() == &UnitReferenceTarget::Symbol(parent)
                        })
                })
        }
        _ => false,
    }
}
