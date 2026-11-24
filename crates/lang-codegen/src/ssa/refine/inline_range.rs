//! Source-qualified proof for an inline borrow delivered through a Range.
use super::RefineInputs;
use lang_frontend::{
    ownership_checking::{UnitDropPoint, UnitLoanTarget},
    type_checking::UnitExpressionId,
};

impl RefineInputs<'_> {
    pub(super) fn inline_range_source(
        &self,
        carrier: UnitExpressionId,
        argument: UnitExpressionId,
        iteration: Option<&lang_frontend::ownership_checking::UnitIterationOwnershipPlan>,
    ) -> Option<lang_frontend::ownership_checking::BorrowSourceLoan<UnitExpressionId>> {
        use lang_frontend::ownership_checking::RangeUseSite;
        if !matches!(
            self.typed.call(carrier)?.result_source(),
            lang_frontend::type_checking::CallableResultSource::Carrier(_)
        ) {
            return None;
        }
        let bindings = self.owned.borrow_results().bindings();
        let binding = if let Some(index) = self.drop_index {
            index.binding_initializer(bindings, carrier, None)
        } else {
            bindings
                .iter()
                .find(|binding| binding.initializer() == carrier)
        };
        if let Some(binding) = binding
            && let Some(upstream) = binding.upstream_range_source()
        {
            let source = binding.source_loan()?;
            return (binding.storage()
                == lang_frontend::ownership_checking::BorrowBindingStorage::NewRangeDescriptor
                && carrier.source_unit() == self.source_unit
                && binding.binding().source_unit() == carrier.source_unit()
                && source.call() == carrier
                && source.argument() == argument
                && upstream.call() == argument
                && upstream.argument().source_unit() == self.source_unit
                && matches!(binding.origin(), UnitLoanTarget::Place(place) if place.is_root()))
            .then_some(upstream);
        }
        let facts = self.owned.borrow_results().range_uses();
        let fact = if let Some(index) = self.drop_index {
            index.inline_range(facts, carrier)?
        } else {
            let mut uses = facts.iter().filter(|fact| {
                fact.expression() == carrier && fact.upstream_source_loan().is_some()
            });
            let first = uses.next()?;
            if uses.next().is_some() {
                return None;
            }
            first
        };
        let origin = fact.source_loan();
        let upstream = fact.upstream_source_loan()?;
        if carrier.source_unit() != self.source_unit {
            return None;
        }
        let accepts_site = match fact.site() {
            RangeUseSite::Call(consumer)
                if iteration.is_none()
                    && consumer.source_unit() == self.source_unit
                    && consumer != carrier =>
            {
                let node = self
                    .parsed
                    .ast()
                    .expressions()
                    .get(consumer.expression())
                    .ok()?;
                matches!(node.payload(), lang_frontend::parser::Expression::Call { arguments, .. }
                    if matches!(arguments.as_slice(), [arg] if arg.value == carrier.expression()))
            }
            RangeUseSite::Iteration => {
                use lang_frontend::ownership_checking::{
                    UnitIterationCleanupAction as Action, UnitIterationExitKind as Exit,
                };
                use lang_frontend::type_checking::IterationProvider;
                let plan = iteration?;
                let descriptor = plan.descriptor();
                let statement = descriptor.statement();
                statement.source_unit() == self.source_unit
                    && descriptor.source() == carrier
                    && descriptor.provider() == IterationProvider::RangeView
                    && self.typed.sequential_iteration(statement) == Some(descriptor)
                    && plan.source() == Some(fact.origin())
                    && plan
                        .exits()
                        .iter()
                        .all(|exit| matches!(exit.kind(), Exit::Fallthrough | Exit::Exhaustion))
                    && plan
                        .exits()
                        .iter()
                        .filter(|exit| {
                            exit.kind() == Exit::Fallthrough
                                && exit.actions().contains(&Action::EndElement(statement))
                        })
                        .count()
                        == 1
                    && plan
                        .exits()
                        .iter()
                        .filter(|exit| {
                            exit.kind() == Exit::Exhaustion
                                && exit.point() == UnitDropPoint::LoopExit(statement)
                                && exit.actions().contains(&Action::EndSource(statement))
                        })
                        .count()
                        == 1
            }
            _ => false,
        };
        (accepts_site
            && origin.call() == carrier
            && origin.argument() == argument
            && upstream.call() == argument
            && upstream.argument().source_unit() == carrier.source_unit()
            && matches!(fact.origin(), UnitLoanTarget::Place(place) if place.is_root()))
        .then_some(upstream)
    }
}
