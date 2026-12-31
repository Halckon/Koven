//! Explicit test-only observer of an actual registered child of a direct Map
//! callback formal and its normal removal. Observer does not alter ordinary End or route.
use super::*;
use crate::{
    name_resolution::{SourceUnitInput, ValidatedCompilationUnitNames},
    ownership_checking::{CompilationUnitOwnership, OwnershipCheckingError},
    source::SourceMap,
    type_checking::{TypeEnvironment, UnitExpressionId, ValidatedCompilationUnitTypes},
};
use std::{cell::RefCell, sync::Arc};

pub use super::mbc02::Mbc02Site;
use super::mbc02::exact;

/// A privately observed exact pending child-loan registration and its normal removal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mbc02Observation {
    /// The source-qualified callback print site matched by both observations.
    pub site: Mbc02Site,
    /// The actual Shared loan token registered and subsequently removed.
    pub token: UnitLoanFact,
    /// The normal print-call return point where the token was removed.
    pub point: crate::ownership_checking::UnitDropPoint,
}

#[derive(Default)]
struct Pending {
    first: Option<UnitLoanFact>,
    finished: Option<Mbc02Observation>,
    poisoned: bool,
}
struct Request {
    typed: Arc<()>,
    sites: BTreeMap<UnitExpressionId, (Mbc02Site, Pending)>,
}
thread_local! { static REQUEST: RefCell<Option<Request>> = const { RefCell::new(None) }; }

pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn record(
    planner: &DropPlanner<'_, '_>,
    lambda: Option<ExpressionId>,
    no_iterations: bool,
    action: &Action,
    begin: bool,
) {
    let Action::EndCallLoan(loan) = action else {
        return;
    };
    REQUEST.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(request) = slot
            .as_mut()
            .filter(|request| Arc::ptr_eq(&request.typed, planner.checker.typed.analysis_owner()))
        else {
            return;
        };
        let Some((site, pending)) = request.sites.get_mut(&loan.call()) else {
            return;
        };
        if pending.poisoned || site.source != planner.checker.parsed.source_id() {
            return;
        }
        if exact(planner, lambda, no_iterations, *site, loan).is_none()
            || pending.finished.is_some()
        {
            pending.poisoned = true;
            return;
        }
        if begin && pending.first.is_none() {
            pending.first = Some(loan.clone());
        } else if !begin && pending.first.as_ref() == Some(loan) {
            pending.finished = Some(Mbc02Observation {
                site: *site,
                token: loan.clone(),
                point: crate::ownership_checking::UnitDropPoint::CallReturn(site.call),
            });
        } else {
            pending.poisoned = true;
        }
    });
}

/// No ordinary ownership fact is altered. Only exact normal begin/removal
/// pairs in this sealed type analysis can leave a test observation.
#[doc(hidden)]
pub fn observe_mbc02_private(
    sources: &SourceMap,
    inputs: &[SourceUnitInput<'_>],
    names: &ValidatedCompilationUnitNames,
    env: &TypeEnvironment,
    typed: &ValidatedCompilationUnitTypes,
    sites: &[Mbc02Site],
) -> Result<(CompilationUnitOwnership, Vec<Mbc02Observation>), OwnershipCheckingError> {
    let mut selected = BTreeMap::<_, (Mbc02Site, Pending)>::new();
    for &site in sites {
        let unit = site.call.source_unit();
        if [site.query, site.action, site.operand]
            .iter()
            .any(|id| id.source_unit() != unit)
            || site.formal.source_unit() != unit
            || site.field.source_unit() != unit
            || !names
                .names()
                .index()
                .source_units()
                .get(unit.index())
                .is_some_and(|row| row.id() == unit && row.source_id() == site.source)
            || inputs
                .iter()
                .filter(|input| input.source_id() == site.source)
                .count()
                != 1
        {
            continue;
        }
        selected
            .entry(site.call)
            .and_modify(|(_, pending)| pending.poisoned = true)
            .or_insert((site, Pending::default()));
    }
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            REQUEST.with(|slot| {
                slot.borrow_mut().take();
            });
        }
    }
    REQUEST.with(|slot| {
        let mut slot = slot.borrow_mut();
        assert!(slot.is_none(), "private MBC02 scope is not reentrant");
        *slot = Some(Request {
            typed: typed.types().analysis_owner().clone(),
            sites: selected,
        });
    });
    let _reset = Reset;
    let product = crate::ownership_checking::check_compilation_unit_ownership(
        sources, inputs, names, env, typed,
    )?;
    let request = REQUEST.with(|slot| slot.borrow_mut().take().unwrap());
    let observed = if product.diagnostics().is_empty() && product.deferred().is_empty() {
        request
            .sites
            .into_values()
            .filter_map(|(_, pending)| (!pending.poisoned).then_some(pending.finished).flatten())
            .collect()
    } else {
        Vec::new()
    };
    Ok((product, observed))
}
