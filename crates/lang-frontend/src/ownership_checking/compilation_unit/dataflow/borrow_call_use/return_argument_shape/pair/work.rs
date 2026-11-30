//! Test-only work counts for checked paired helper calls across real source units.
use crate::ownership_checking::compilation_unit::formed_tests::Fixture;
use std::{cell::Cell, collections::BTreeMap};

#[derive(Clone, Copy)]
pub(in crate::ownership_checking::compilation_unit::dataflow) enum Lane {
    SourceItem,
    Qualification,
    NormalRow,
    CleanupRow,
    JointTerminalRow,
    FragmentTerminalRow,
}

thread_local! {
    static COUNTS: Cell<Option<[usize; 6]>> = const { Cell::new(None) };
}

pub(in crate::ownership_checking::compilation_unit::dataflow) fn visit(lane: Lane) {
    if let Some(mut counts) = COUNTS.get() {
        counts[lane as usize] += 1;
        COUNTS.set(Some(counts));
    }
}

fn measured(run: impl FnOnce()) -> [usize; 6] {
    struct Restore;
    impl Drop for Restore {
        fn drop(&mut self) {
            COUNTS.set(None);
        }
    }
    assert!(COUNTS.replace(Some([0; 6])).is_none());
    let _restore = Restore;
    run();
    COUNTS.take().unwrap()
}

fn source(package: &str, count: usize) -> String {
    let mut out = format!(
        r#"package {package}
fun id(xs: List<Int>): borrow List<Int> from xs = xs
fun consumePair(xs: List<Int>, ys: List<Int>, own n: Int): Unit {{}}
fun consume(own xs: List<Int>): Unit {{}}
"#
    );
    for i in 0..count {
        let owner = if i % 2 == 0 {
            "stop: Boolean): Unit {\n    val xs = listOf(7, 9)"
        } else {
            "stop: Boolean, own xs: List<Int>): Unit {"
        };
        out.push_str(&format!(
            r#"
fun call{i}({owner}
    val ys = listOf(10, 11, 12)
    consumePair(id(xs), id(ys), if (stop) {{ return }} else 1)
    consume(xs)
    consume(ys)
}}
"#
        ));
    }
    out
}

#[test]
fn ordinary_paired_return_indexes_once_and_visits_only_local_terminal_buckets() {
    let sample = |count| {
        let first = source("first", count);
        let second = source("second", count);
        let fixture = Fixture::new(&[("first/source.ko", &first), ("second/source.ko", &second)]);
        measured(|| {
            let product = fixture.shared();
            assert!(
                product.diagnostics().is_empty(),
                "{:?}",
                product.diagnostics()
            );
            assert!(product.deferred().is_empty(), "{:?}", product.deferred());
            let mut grouped = BTreeMap::<_, Vec<_>>::new();
            for receipt in &product.return_borrow_retirements {
                grouped
                    .entry(receipt.ended_loans()[0].call())
                    .or_default()
                    .push(receipt);
            }
            assert_eq!(grouped.len(), count * 2);
            assert_eq!(product.borrow_call_transports().len(), count * 4);
            let mut by_source = BTreeMap::<_, usize>::new();
            for (call, rows) in grouped {
                let [left, right] = rows.as_slice() else {
                    panic!("joint pair, not a singleton");
                };
                let [_, left_source] = left.ended_loans();
                let [_, right_source] = right.ended_loans();
                assert_eq!(left.peer(), Some(right_source.call()));
                assert_eq!(right.peer(), Some(left_source.call()));
                assert_eq!(left.control(), right.control());
                assert_eq!(left.exit(), right.exit());
                for id in [
                    left_source.call(),
                    right_source.call(),
                    left.control(),
                    left.exit(),
                ] {
                    assert_eq!(id.source_unit(), call.source_unit());
                }
                *by_source.entry(call.source_unit()).or_default() += 1;
            }
            if count != 0 {
                assert_eq!(by_source.len(), 2);
                assert!(by_source.values().all(|n| *n == count));
            }
        })
    };
    let zero = sample(0);
    let small = sample(8);
    let large = sample(16);
    eprintln!(
        "paired work [source items, qualification, normal rows, yielded cleanup rows, joint terminal, fragment terminal]: {zero:?}, {small:?} -> {large:?}"
    );
    assert_eq!(zero, [0; 6]);
    assert_eq!(small[0], 2 * (3 + 8));
    assert_eq!(large[0], 2 * (3 + 16));
    assert_eq!(small[1], 16);
    assert_eq!(small[2], 32);
    assert_eq!(small[4], 16 * 6);
    assert_eq!(small[5], 16 * 12);
    // Each source's independent owned sink contributes one cleanup row
    // whenever a pair actually activates the planner's collection pass.
    assert_eq!(small[3], 2 + 16 * 6);
    assert_eq!(large[3], 2 + 32 * 6);
    for lane in [1, 2, 4, 5] {
        assert_eq!(large[lane], small[lane] * 2, "lane {lane}");
    }
}
