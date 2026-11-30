//! One actual Checker/Planner pass, with retained original diagnostic.
use super::{
    Checker, Diagnostic, OwnershipCheckingError,
    drop_planner::{self, Analysis, direct_replacement},
};

pub(super) fn begin(
    checker: &mut Checker<'_>,
) -> (Option<direct_replacement::Watch>, Option<Diagnostic>) {
    if !checker.test_state.named_direct_requested
        || !matches!(checker.diagnostics.as_slice(), [only] if only.code().to_string() == "L0164")
    {
        return (None, None);
    }
    let mut candidates = checker.parsed.roots().iter().filter_map(|root| {
        direct_replacement::recognize(
            checker,
            crate::type_checking::UnitItemId::new(checker.source_unit, *root),
        )
    });
    match (candidates.next(), candidates.next()) {
        (Some(watch), None) => (Some(watch), checker.diagnostics.pop()),
        _ => (None, None),
    }
}

pub(super) fn finish(
    checker: &mut Checker<'_>,
    obstruction: Option<Diagnostic>,
    result: Result<Analysis, OwnershipCheckingError>,
) -> Result<Analysis, OwnershipCheckingError> {
    let Some(original) = obstruction else {
        return result;
    };
    match result {
        Ok(mut actual)
            if checker.diagnostics.is_empty()
                && checker.checker_deferred.is_empty()
                && actual.deferred.is_empty() =>
        {
            let direct = actual.direct_shared.take().map(|owned| *owned);
            if let Some((receipt, partition)) = direct
                && let Some(residual) = partition.partition(actual)
            {
                checker.iterations.remove(&receipt.provider_id());
                checker.test_state.direct_plan = Some((receipt, original));
                return Ok(residual);
            }
        }
        Err(error) => {
            checker.diagnostics.push(original);
            return Err(error);
        }
        Ok(_) => {}
    }
    checker.diagnostics.push(original);
    Ok(drop_planner::Analysis::default())
}

#[derive(Default)]
pub(super) struct Collection(Vec<(Box<direct_replacement::Receipt>, Diagnostic)>);

impl Collection {
    pub(super) fn retain(&mut self, checker: &mut Checker<'_>) {
        self.0.extend(checker.test_state.direct_plan.take());
    }

    pub(super) fn finish(
        self,
        typed: &super::CompilationUnitTypes,
        diagnostic: &mut Vec<Diagnostic>,
        deferred: &[super::UnitOwnershipDeferredFact],
    ) -> Option<Box<direct_replacement::Receipt>> {
        if typed.has_valid_type_facts()
            && diagnostic.is_empty()
            && deferred.is_empty()
            && self.0.len() == 1
        {
            return self.0.into_iter().next().map(|(receipt, _)| receipt);
        }
        diagnostic.extend(self.0.into_iter().map(|(_, original)| original));
        None
    }
}
