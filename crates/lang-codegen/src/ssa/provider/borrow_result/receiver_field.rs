//! A member loan is rooted in the receiver, not a parameter or the field symbol.
use super::*;
use lang_frontend::{
    name_resolution::DeclarationId,
    ownership_checking::BorrowReturnOriginFact,
    parser::{Expression, ParsedFile},
    type_checking::{NominalKind, UnitAggregateProjectionKind},
};
use std::collections::HashMap;

type Fact = BorrowReturnOriginFact<UnitExpressionId, UnitLoanTarget>;

// Index only receiver declarations and refuse ambiguous markers.
pub(super) fn origins(owned: &dyn UnitPreflightFacts) -> HashMap<Span, Option<&Fact>> {
    let mut rows = HashMap::new();
    for fact in owned.borrow_return_origins() {
        if matches!(fact.origin(), UnitLoanTarget::This(_)) {
            rows.entry(fact.declaration_span())
                .and_modify(|row| *row = None)
                .or_insert(Some(fact));
        }
    }
    rows
}

pub(in crate::ssa) fn field(
    file: &ParsedFile,
    typed: &CompilationUnitTypes,
    callable: &UnitCallableSignature,
    fact: &Fact,
) -> Option<(DeclarationId, UnitSymbolId)> {
    use crate::ssa::borrow_result_support::ungroup;
    let contract = callable.borrow_return()?;
    let UnitCallableTarget::Symbol(symbol) = callable.target() else {
        return None;
    };
    let UnitLoanTarget::This(owner) = fact.origin() else {
        return None;
    };
    let receiver = callable.receiver()?;
    let value = fact.expression();
    let marker = fact.declaration_span();
    if contract.origin() != BorrowReturnOrigin::Receiver
        || marker != contract.marker_span()
        || file.source_id() != marker.source_id()
        || symbol.source_unit() != value.source_unit()
        || receiver.mode() != ParameterMode::Borrow
        || !callable.parameters().is_empty()
        || !callable.type_parameters().is_empty()
        || !matches!(typed.types().get(receiver.ty())?, UnitTypeKind::Nominal { declaration, .. } if declaration == owner)
    {
        return None;
    }
    let nominal = typed.signatures().declaration(*owner)?.nominal()?;
    let leaf = ungroup(file, value.expression(), marker).ok()?;
    let projection =
        typed.aggregate_projection(UnitExpressionId::new(value.source_unit(), leaf))?;
    let UnitAggregateProjectionReceiver::Expression(base) = projection.receiver() else {
        return None;
    };
    if base.source_unit() != value.source_unit()
        || nominal.kind() != NominalKind::Class
        || projection.kind() != UnitAggregateProjectionKind::Field
        || projection.ty() != callable.return_type()
        || !nominal
            .fields()
            .iter()
            .any(|field| field.symbol() == projection.field() && field.ty() == projection.ty())
    {
        return None;
    }
    let root = ungroup(file, base.expression(), marker).ok()?;
    matches!(
        file.ast().expressions().get(root).ok()?.payload(),
        Expression::This
    )
    .then_some((*owner, projection.field()))
}
