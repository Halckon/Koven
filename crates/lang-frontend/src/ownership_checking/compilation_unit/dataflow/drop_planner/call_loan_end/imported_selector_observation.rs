//! Test-only capture at the actual direct-call cleanup collector's publication cut.
use crate::{
    ownership_checking::{UnitDropPoint, UnitLoanFact},
    source::SourceId,
    type_checking::UnitExpressionId,
};
use std::cell::RefCell;

#[derive(Debug)]
pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) struct Row {
    pub loan: UnitLoanFact,
    pub point: UnitDropPoint,
    pub ordinal: usize,
    pub preceding_drops: usize,
    pub preceding_ends: usize,
    pub destination_selected: bool,
}

struct Watch {
    source: SourceId,
    call: UnitExpressionId,
    rows: Vec<Row>,
}

thread_local! {
    static WATCH: RefCell<Option<Watch>> = const { RefCell::new(None) };
}

pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn observe<T>(
    source: SourceId,
    call: UnitExpressionId,
    run: impl FnOnce() -> T,
) -> (T, Vec<Row>) {
    assert!(WATCH.with(|slot| {
        slot.replace(Some(Watch {
            source,
            call,
            rows: Vec::new(),
        }))
        .is_none()
    }));
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            WATCH.with(|slot| {
                let _ = slot.take();
            });
        }
    }
    let _reset = Reset;
    let result = run();
    let rows = WATCH.with(|slot| slot.take().unwrap().rows);
    (result, rows)
}

// The caller has already selected its destination from the actual cleanup
// action. Do not invoke any gate again or manufacture a receipt here.
pub(super) fn record(
    source: SourceId,
    loan: &UnitLoanFact,
    point: UnitDropPoint,
    ordinal: usize,
    preceding_drops: usize,
    preceding_ends: usize,
    destination_selected: bool,
) {
    WATCH.with(|slot| {
        if let Some(watch) = slot.borrow_mut().as_mut()
            && watch.source == source
            && watch.call == loan.call()
        {
            watch.rows.push(Row {
                loan: loan.clone(),
                point,
                ordinal,
                preceding_drops,
                preceding_ends,
                destination_selected,
            });
        }
    });
}
