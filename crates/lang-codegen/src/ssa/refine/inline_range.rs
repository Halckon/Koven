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
                use lang_frontend::type_checking::IterationProvider;
                let plan = iteration?;
                let descriptor = plan.descriptor();
                let statement = descriptor.statement();
                statement.source_unit() == self.source_unit
                    && descriptor.source() == carrier
                    && descriptor.provider() == IterationProvider::RangeView
                    && self.typed.sequential_iteration(statement) == Some(descriptor)
                    && plan.source() == Some(fact.origin())
                    && self.inline_range_iteration_exits(plan)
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
    fn inline_range_iteration_exits(
        &self,
        plan: &lang_frontend::ownership_checking::UnitIterationOwnershipPlan,
    ) -> bool {
        use lang_frontend::{
            ownership_checking::{
                UnitIterationCleanupAction as Action, UnitIterationExitKind as Exit,
            },
            parser::{Expression, Statement},
        };
        let statement = plan.descriptor().statement();
        let ast = self.parsed.ast();
        let Some(expected) = (|| {
            let Statement::For { body, .. } =
                ast.statements().get(statement.statement()).ok()?.payload()
            else {
                return None;
            };
            let Statement::Block { elements } = ast.statements().get(*body).ok()?.payload() else {
                return None;
            };
            let stop = match elements.as_slice() {
                [_] => None,
                [_, stop] => {
                    let Statement::Expression { expression } =
                        ast.statements().get(*stop).ok()?.payload()
                    else {
                        return None;
                    };
                    let Expression::If {
                        then_branch,
                        else_branch: None,
                        ..
                    } = ast.expressions().get(*expression).ok()?.payload()
                    else {
                        return None;
                    };
                    let Statement::ControlBody { elements } =
                        ast.statements().get(*then_branch).ok()?.payload()
                    else {
                        return None;
                    };
                    let [jump] = elements.as_slice() else {
                        return None;
                    };
                    let Statement::Expression { expression } =
                        ast.statements().get(*jump).ok()?.payload()
                    else {
                        return None;
                    };
                    if !matches!(
                        ast.expressions().get(*expression).ok()?.payload(),
                        Expression::Break { .. }
                    ) {
                        return None;
                    }
                    Some(UnitExpressionId::new(statement.source_unit(), *expression))
                }
                _ => return None,
            };
            Some((
                lang_frontend::type_checking::UnitStatementId::new(statement.source_unit(), *body),
                stop,
            ))
        })() else {
            return false;
        };
        let (body, stop) = expected;
        let exits = plan.exits();
        let ordered_source_end = |actions: &[Action], after: Option<Action>| {
            let Some(source) = actions
                .iter()
                .position(|action| *action == Action::EndSource(statement))
            else {
                return false;
            };
            actions[..source].contains(&Action::FinishProvider(statement))
                && after.is_none_or(|action| actions[..source].contains(&action))
        };
        exits.len() == 2 + usize::from(stop.is_some())
            && exits
                .iter()
                .filter(|exit| {
                    exit.kind() == Exit::Fallthrough
                        && exit.point() == UnitDropPoint::AfterStatement(body)
                        && exit.actions().contains(&Action::EndElement(statement))
                        && !exit.actions().contains(&Action::EndSource(statement))
                })
                .count()
                == 1
            && exits
                .iter()
                .filter(|exit| {
                    exit.kind() == Exit::Exhaustion
                        && exit.point() == UnitDropPoint::LoopExit(statement)
                        && !exit.actions().contains(&Action::EndElement(statement))
                        && ordered_source_end(exit.actions(), None)
                })
                .count()
                == 1
            && stop.is_none_or(|jump| {
                exits
                    .iter()
                    .filter(|exit| {
                        exit.kind() == Exit::Break(jump)
                            && exit.point() == UnitDropPoint::ControlTransfer(jump)
                            && ordered_source_end(
                                exit.actions(),
                                Some(Action::EndElement(statement)),
                            )
                    })
                    .count()
                    == 1
            })
    }
}
