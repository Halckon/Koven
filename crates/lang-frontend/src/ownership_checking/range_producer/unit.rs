//! 将 unit 已选择 target 和 source-qualified 名称投影到同一返回依赖证明。
use super::*;
mod inline_identity;
use crate::{
    name_resolution::{CompilationUnitNames, SourceUnitInput, UnitReferenceTarget},
    type_checking::{CompilationUnitTypes, UnitExpressionId},
};
use inline_identity::inline_identity_take;
use std::{collections::BTreeMap, sync::Arc};

#[derive(Clone, Default)]
pub(in crate::ownership_checking) struct UnitRangeProducers {
    names: Vec<Span>,
    // Key by the actual producer body's source-qualified expression, not an
    // equal-looking expression in another return or callable.
    returns: Arc<BTreeMap<UnitExpressionId, Option<InlineIdentityReturn>>>,
}

impl UnitRangeProducers {
    pub(in crate::ownership_checking) fn contains(&self, name: &Span) -> bool {
        self.names.contains(name)
    }

    pub(in crate::ownership_checking) fn inline_identity(
        &self,
        returned: UnitExpressionId,
        marker: Span,
        parameter: Span,
    ) -> Option<(ExpressionId, ExpressionId)> {
        let fact = self.returns.get(&returned)?.as_ref()?;
        (fact.marker == marker && fact.parameter == parameter)
            .then_some((fact.producer, fact.operand))
    }
}

pub(in crate::ownership_checking) fn collect_unit(
    sources: &SourceMap,
    inputs: &[SourceUnitInput<'_>],
    names: &CompilationUnitNames,
    typed: &CompilationUnitTypes,
) -> Result<UnitRangeProducers, OwnershipCheckingError> {
    let mut collected = Vec::new();
    let mut by_return = Vec::new();
    for source in names.index().source_units() {
        let Some(input) = inputs
            .iter()
            .find(|input| input.source_id() == source.source_id())
        else {
            return Err(OwnershipCheckingError::InvalidUnitSource {
                source_unit: source.id().index(),
            });
        };
        let parsed = input.parsed();
        let found = candidates(
            sources,
            parsed,
            |expression| {
                let node = parsed.ast().expressions().get(expression).ok()?;
                if !matches!(node.payload(), Expression::Name | Expression::This) {
                    return None;
                }
                let reference = names
                    .references()
                    .iter()
                    .find(|r| r.span() == node.span())?;
                let UnitReferenceTarget::Symbol(symbol) = reference.target() else {
                    return None;
                };
                let local = names
                    .source_units()
                    .iter()
                    .find(|unit| unit.source_unit() == symbol.source_unit())?;
                local
                    .resolution()
                    .symbols()
                    .get(symbol.symbol().index())
                    .map(|symbol| symbol.span())
            },
            |name| {
                let callable = typed
                    .signatures()
                    .declarations()
                    .iter()
                    .filter_map(|d| d.callable())
                    .find(|c| c.name_span() == name)?;
                callable.range_extension()?;
                let symbol = callable.extension_receiver_symbol()?;
                names.source_units()[symbol.source_unit().index()]
                    .resolution()
                    .symbols()
                    .get(symbol.symbol().index())
                    .map(|s| s.span())
            },
            |expression| {
                let call = typed.calls().iter().find(|call| {
                    call.expression() == UnitExpressionId::new(source.id(), expression)
                })?;
                if let Some(range) = typed.diagnostic_range_construction(call.expression()) {
                    return Some((range.source().expression(), None));
                }
                let CallableResultSource::Carrier(contract) = call.result_source() else {
                    return None;
                };
                let argument = match contract.origin() {
                    BorrowReturnOrigin::Parameter(parameter) => source_argument(
                        parsed,
                        expression,
                        parameter,
                        call.arguments()
                            .iter()
                            .map(|a| (a.parameter_index(), a.argument_index())),
                    )?,
                    BorrowReturnOrigin::Receiver => match call.receiver()?.origin() {
                        crate::type_checking::UnitCallReceiverOrigin::Expression(id)
                            if id.source_unit() == source.id() =>
                        {
                            id.expression()
                        }
                        _ => return None,
                    },
                };
                let signature =
                    super::super::compilation_unit::contracts::source_callable_signature(
                        typed,
                        call.target(),
                    )?;
                Some((argument, Some(signature.name_span())))
            },
            true,
            |returned| inline_identity_take(parsed, names, typed, source.id(), returned),
        )?;
        by_return.extend(found.iter().filter_map(|candidate| {
            let fact = candidate.inline?;
            Some((
                candidate.name,
                UnitExpressionId::new(source.id(), fact.expression),
                fact,
            ))
        }));
        collected.extend(found);
    }
    let names = finish(&collected);
    let mut returns = BTreeMap::new();
    for (name, key, fact) in by_return {
        if names.contains(&name) {
            returns
                .entry(key)
                .and_modify(|row| *row = None)
                .or_insert(Some(fact));
        }
    }
    Ok(UnitRangeProducers {
        names,
        returns: Arc::new(returns),
    })
}
