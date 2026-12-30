//! Scoped test-only actual builder state at the V1-1501 boundary.
use super::Builder;
use crate::ssa::refine::body::ROp;
use lang_frontend::{
    name_resolution::UnitSymbolId,
    ownership_checking::{UnitDropPoint, UnitLoanTarget},
    source::Span,
    type_checking::UnitExpressionId,
};
use std::cell::RefCell;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::ssa) struct Binding {
    pub symbol: UnitSymbolId,
    pub loan: usize,
    pub sources: Option<Vec<usize>>,
    pub root: Option<UnitSymbolId>,
    pub ends: Vec<UnitDropPoint>,
}

#[derive(Debug)]
pub(in crate::ssa) struct Arm {
    pub index: usize,
    pub before: bool,
    pub continues: Option<bool>,
    pub block: Option<usize>,
    pub bindings: Vec<Binding>,
}

#[derive(Debug)]
pub(in crate::ssa) struct End {
    pub point: UnitDropPoint,
    pub block: usize,
    pub binding: Binding,
    pub emitted: Vec<usize>,
}

#[derive(Debug)]
pub(in crate::ssa) struct Guard {
    pub expression: UnitExpressionId,
    pub span: Span,
    pub block: Option<usize>,
    pub predicates: [bool; 3],
    pub pending: (usize, usize),
    pub bindings: Vec<Binding>,
}

#[derive(Debug, Default)]
pub(in crate::ssa) struct Rows {
    pub arms: Vec<Arm>,
    pub ends: Vec<End>,
    pub guards: Vec<Guard>,
}

struct Watch {
    scope: Span,
    control: UnitExpressionId,
    transfer: UnitExpressionId,
    propagation: UnitExpressionId,
    binding: UnitSymbolId,
    rows: Rows,
}

thread_local! {
    static WATCH: RefCell<Option<Watch>> = const { RefCell::new(None) };
}

pub(in crate::ssa) fn observe<T>(
    scope: Span,
    control: UnitExpressionId,
    transfer: UnitExpressionId,
    propagation: UnitExpressionId,
    binding: UnitSymbolId,
    lower: impl FnOnce() -> T,
) -> (T, Rows) {
    WATCH.with(|slot| {
        assert!(
            slot.replace(Some(Watch {
                scope,
                control,
                transfer,
                propagation,
                binding,
                rows: Rows::default(),
            }))
            .is_none()
        );
    });
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            WATCH.with(|slot| {
                let _ = slot.take();
            });
        }
    }
    let _reset = Reset;
    let result = lower();
    let rows = WATCH.with(|slot| slot.borrow_mut().take().unwrap().rows);
    (result, rows)
}

fn bindings(builder: &Builder<'_, '_>) -> Vec<Binding> {
    let facts = builder.inputs.owned.borrow_results();
    builder
        .borrowed
        .iter()
        .map(|(&symbol, &loan)| {
            let root = facts
                .bindings()
                .iter()
                .find(|fact| fact.binding() == symbol)
                .and_then(|fact| match fact.origin() {
                    UnitLoanTarget::Place(place) => Some(place.root()),
                    _ => None,
                });
            Binding {
                symbol,
                loan: loan.0,
                sources: builder
                    .result_source_loans
                    .get(&symbol)
                    .map(|slots| slots.iter().map(|slot| slot.0).collect()),
                root,
                ends: facts
                    .ends()
                    .iter()
                    .filter(|fact| fact.binding() == symbol)
                    .map(|fact| fact.point())
                    .collect(),
            }
        })
        .collect()
}

pub(super) fn arm(
    builder: &Builder<'_, '_>,
    control: UnitExpressionId,
    index: usize,
    continues: Option<bool>,
) {
    WATCH.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(watch) = slot
            .as_mut()
            .filter(|watch| watch.scope == builder.inputs.span && watch.control == control)
        else {
            return;
        };
        watch.rows.arms.push(Arm {
            index,
            before: continues.is_none(),
            continues,
            block: builder.block.map(|block| block.0),
            bindings: bindings(builder),
        });
    });
}

// Called after the actual physical RStmt BorrowEnd operations were appended.
pub(super) fn end(builder: &Builder<'_, '_>, point: UnitDropPoint, symbol: UnitSymbolId) {
    WATCH.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(watch) = slot.as_mut().filter(|watch| {
            watch.scope == builder.inputs.span
                && watch.binding == symbol
                && (point == UnitDropPoint::ControlTransfer(watch.transfer)
                    || point == UnitDropPoint::ControlTransfer(watch.propagation))
        }) else {
            return;
        };
        let block = builder.block.expect("actual lexical end block");
        let emitted = builder.body.blocks[block.0]
            .statements
            .iter()
            .rev()
            .map_while(|stmt| match stmt.op {
                ROp::BorrowEnd { loan } => Some(loan.0),
                _ => None,
            })
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        let binding = bindings(builder)
            .into_iter()
            .find(|row| row.symbol == symbol)
            .expect("actual binding during control-transfer cleanup");
        watch.rows.ends.push(End {
            point,
            block: block.0,
            binding,
            emitted,
        });
    });
}

pub(super) fn guard(
    builder: &Builder<'_, '_>,
    expression: UnitExpressionId,
    span: Span,
    predicates: impl FnOnce() -> [bool; 3],
) {
    WATCH.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(watch) = slot
            .as_mut()
            .filter(|watch| watch.scope == builder.inputs.span && watch.propagation == expression)
        else {
            return;
        };
        watch.rows.guards.push(Guard {
            expression,
            span,
            block: builder.block.map(|block| block.0),
            predicates: predicates(),
            pending: (
                builder.temporaries.len(),
                builder.index_receiver_loans.len(),
            ),
            bindings: bindings(builder),
        });
    });
}
