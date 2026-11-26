//! A trusted provider can forward a new child descriptor, not its parent metadata.
use super::*;
use crate::native_tests::boxed_enum_tests::{assert_success, run_counted_allocations_in_order};

#[test]
fn standard_nested_carrier_return_forwards_the_inherited_backing() {
    let trusted = "fun trim(xs: List<String>): View<String> from xs = drop(take(xs, 2), 1)";
    let consumer = r#"package app
import koven.algorithms.trim
fun observe(v: View<String>) { for (item in v) { println(item) } }
fun consume(own xs: List<String>) { println("consume") }
fun main() {
    val backing = listOf("left".clone(), "kept".clone(), "right".clone())
    borrow val part = trim(backing)
    observe(part)
    observe(part)
    consume(backing)
}
"#;
    for reverse in [false, true] {
        let (program, entry) = unit_with_provider_order(consumer, trusted, reverse);
        verify_program(&program).unwrap();
        let module = program.module(entry.module()).unwrap();
        let trim = module
            .functions
            .iter()
            .find(|body| body.name.contains("trim"))
            .unwrap();
        let [EntityId::Loan(formal)] = trim.blocks[0].parameters.as_slice() else {
            panic!("the wrapper receives exactly the backing loan")
        };
        assert_eq!(trim.carrier_return, Some(0));
        let returns = trim
            .instructions
            .iter()
            .filter_map(|inst| match (&inst.operation, inst.results.as_slice()) {
                (
                    Operation::RangeCall { .. },
                    [EntityId::Value(view), EntityId::Loan(protection)],
                ) => Some((inst.id.index(), *view, *protection)),
                _ => None,
            })
            .collect::<Vec<_>>();
        let &[
            (parent_index, parent, parent_protection),
            (child_index, child, child_protection),
        ] = returns.as_slice()
        else {
            panic!("two actual carrier calls")
        };
        assert!(matches!(
            trim.instructions[parent_index].operation,
            Operation::RangeCall { source, .. } if source == *formal
        ));
        let child_source = match &trim.instructions[child_index].operation {
            Operation::RangeCall { source, .. } => *source,
            _ => panic!("the child receives a loan of its parent's metadata"),
        };
        let metadata_place = trim
            .instructions
            .iter()
            .find_map(|inst| match (&inst.operation, inst.results.as_slice()) {
                (Operation::BorrowBegin { place, .. }, [EntityId::Loan(loan)])
                    if *loan == child_source =>
                {
                    Some(*place)
                }
                _ => None,
            })
            .unwrap();
        assert!(trim.instructions.iter().any(|inst| {
            inst.operation == (Operation::RootPlace { owner: parent })
                && inst.results == [EntityId::Place(metadata_place)]
        }));
        let after_child: Vec<_> = trim
            .instructions
            .iter()
            .skip(child_index + 1)
            .filter_map(|inst| match &inst.operation {
                Operation::BorrowEnd { loan } if *loan == child_source => Some("metadata borrow"),
                Operation::RangeEnd { view, source }
                    if (*view, *source) == (parent, parent_protection) =>
                {
                    Some("parent descriptor")
                }
                Operation::BorrowEnd { loan } if *loan == *formal => Some("entry borrow"),
                Operation::RangeEnd { view, .. } if *view == child => Some("child descriptor"),
                _ => None,
            })
            .collect();
        assert_eq!(after_child, ["metadata borrow", "parent descriptor"]);
        assert_eq!(
            trim.blocks
                .last()
                .unwrap()
                .terminator
                .as_ref()
                .unwrap()
                .kind,
            TerminatorKind::RangeReturn {
                view: child,
                source: child_protection
            }
        );
        let caller = module.function(entry).unwrap();
        let (borrow, descriptor, protection) = caller
            .instructions
            .iter()
            .find_map(|inst| match (&inst.operation, inst.results.as_slice()) {
                (
                    Operation::RangeCall {
                        callee,
                        source: loan,
                        ..
                    },
                    [EntityId::Value(view), EntityId::Loan(protection)],
                ) if *callee == trim.id => Some((*loan, *view, *protection)),
                _ => None,
            })
            .expect("the real wrapper delivers its dependent result to the caller");
        let backing_place = caller
            .instructions
            .iter()
            .find_map(|inst| match (&inst.operation, inst.results.as_slice()) {
                (Operation::BorrowBegin { place, .. }, [EntityId::Loan(loan)])
                    if *loan == borrow =>
                {
                    Some(*place)
                }
                _ => None,
            })
            .unwrap();
        let backing = caller
            .instructions
            .iter()
            .find_map(|inst| match (&inst.operation, inst.results.as_slice()) {
                (Operation::RootPlace { owner }, [EntityId::Place(place)])
                    if *place == backing_place =>
                {
                    Some(*owner)
                }
                _ => None,
            })
            .unwrap();
        let order = caller
            .instructions
            .iter()
            .filter_map(|inst| match &inst.operation {
                Operation::DirectCall { callee, .. }
                    if module.function(*callee).unwrap().name.contains("observe") =>
                {
                    Some("read")
                }
                Operation::RangeEnd { view, source }
                    if (*view, *source) == (descriptor, protection) =>
                {
                    Some("range end")
                }
                Operation::BorrowEnd { loan } if *loan == borrow => Some("source end"),
                Operation::DirectCall {
                    callee, arguments, ..
                } if module.function(*callee).unwrap().name.contains("consume")
                    && arguments == &[EntityId::Value(backing)] =>
                {
                    Some("owner move")
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(
            order,
            ["read", "read", "range end", "source end", "owner move"]
        );
        let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        let run = run_counted_allocations_in_order(&llvm, &[2, 1, 0, 3]);
        assert_success(&run, b"kept\nkept\nconsume\n");
    }
}

#[test]
fn nested_carrier_return_keeps_wrong_roots_cycles_and_early_moves_closed() {
    use crate::native_tests::boxed_enum_tests::unit_source::{SourceRejectionKind, UnitSource};
    let std = include_str!("../../../../lang-std/koven/algorithms/ranges.ko")
        .strip_prefix("package koven.algorithms\n")
        .unwrap();
    for (app, code, span) in [
        (
            "fun trim(xs:List<String>, other:List<String>):View<String> from xs = drop(take(other, 2), 1)",
            "L0162",
            "drop(take(other, 2), 1)",
        ),
        (
            "fun trim(xs:List<String>):View<String> from xs = drop(trim(xs), 1)",
            "L0164",
            "trim(xs)",
        ),
        (
            "fun trim(xs:List<String>):View<String> from xs = drop(take(xs, 2), 1)
             fun consume(own xs:List<String>) {}
             fun read(part:View<String>) {}
             fun main() { val backing = listOf(\"a\", \"b\"); borrow val part = trim(backing); consume(backing); read(part) }",
            "L0135",
            "backing",
        ),
    ] {
        let source = format!("{std}\n{app}");
        let rejected = UnitSource::analyze_with_type_environment(
            "rejected-nested-range-return.ko",
            &source,
            |sources, source, types| {
                types.authorize_range_source(sources, source).unwrap();
                types.authorize_range_extension_source(sources, source).unwrap();
            },
        ).err().expect("invalid custody must reach a real frontend rejection");
        assert!(matches!(rejected.kind, SourceRejectionKind::Diagnostics));
        assert!(rejected.report.diagnostics.iter().any(|(stage, diagnostic)| {
            let primary = diagnostic.primary_span();
            *stage == "ownership"
                && diagnostic.code().to_string() == code
                && &source[primary.start()..primary.end()] == span
        }), "{app}: {rejected:?}");
    }
}

#[path = "named_scalar_tail.rs"]
mod named_scalar_tail;

const INLINE_ENTRY_PROVIDER: &str = r#"
fun entryListIdentity(xs: List<Int>): borrow List<Int> from xs = xs
fun firstViaBorrow(xs: List<Int>): View<Int> from xs = take(entryListIdentity(xs), 1)
"#;
const INLINE_ENTRY_CONSUMER: &str = r#"package app
import koven.algorithms.firstViaBorrow
fun observe(v: View<Int>): Unit {
    for (item in v) { if (item == 7) { println("seven") } else { println("wrong") } }
}
fun consume(own xs: List<Int>): Unit { if (xs.size == 2) { println("moved") } }
fun main(): Unit {
    val xs = listOf(7, 9)
    borrow val result = firstViaBorrow(xs)
    observe(result)
    observe(result)
    consume(xs)
}
"#;

#[test]
fn trusted_carrier_return_transfers_the_actual_borrow_call_from_entry() {
    // Same checked, authorized standard source as take: this does not authorize app.
    for reverse in [false, true] {
        let (program, entry) =
            unit_with_provider_order(INLINE_ENTRY_CONSUMER, INLINE_ENTRY_PROVIDER, reverse);
        let module = program.module(entry.module()).unwrap();
        let first = module
            .functions
            .iter()
            .find(|body| body.name.contains("firstViaBorrow"))
            .unwrap();
        assert_eq!(first.carrier_return, Some(0));
        let [EntityId::Loan(formal)] = first.blocks[0].parameters.as_slice() else {
            panic!("actual incoming Borrow List");
        };
        let mut chain = first.instructions.iter().filter(|inst| {
            matches!(
                inst.operation,
                Operation::BorrowCall { .. } | Operation::RangeCall { .. }
            )
        });
        let parent = chain.next().expect("real call to entryListIdentity");
        let child = chain.next().expect("real carrier call to take");
        assert!(chain.next().is_none());
        let Operation::BorrowCall { source, callee, .. } = parent.operation else {
            panic!("the identity must produce a loan, not a descriptor");
        };
        assert_eq!(source, *formal);
        assert!(
            module
                .function(callee)
                .unwrap()
                .name
                .contains("entryListIdentity")
        );
        let [EntityId::Loan(intermediate)] = parent.results.as_slice() else {
            panic!("actual returned List loan");
        };
        let Operation::RangeCall { source, callee, .. } = child.operation else {
            panic!("take must produce a Range");
        };
        assert_eq!(source, *intermediate);
        assert!(module.function(callee).unwrap().name.contains("take"));
        let [EntityId::Value(view), EntityId::Loan(protection)] = child.results.as_slice() else {
            panic!("actual descriptor and protecting loan");
        };
        assert!(first.blocks.iter().any(|block| {
            matches!(
                block.terminator.as_ref().map(|t| &t.kind),
                Some(TerminatorKind::RangeReturn { view: returned, source })
                    if returned == view && source == protection
            )
        }));
        assert!(!first.instructions.iter().any(|inst| match inst.operation {
            Operation::BorrowEnd { loan } => loan == *formal || loan == *intermediate,
            Operation::RangeEnd { view: other, .. } => other == *view,
            _ => false,
        }));
        let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        if !reverse {
            let output = run_counted_allocations_in_order(&llvm, &[0]);
            assert_success(&output, b"seven\nseven\nmoved\n");
        }
    }
}

#[test]
fn trusted_carrier_return_records_both_actual_entry_acquisitions() {
    use crate::ssa::unit_lower_test_support::{analyze, parsed};
    use lang_frontend::ownership_checking::{LoanKind, UnitLoanTarget};
    for reverse in [false, true] {
        let mut sources = SourceMap::new();
        let standard = format!(
            "{}\n{INLINE_ENTRY_PROVIDER}",
            include_str!("../../../../lang-std/koven/algorithms/ranges.ko")
        );
        let (p, provider) = parsed(&mut sources, "ranges.ko", &standard);
        let (q, consumer) = parsed(&mut sources, "main.ko", INLINE_ENTRY_CONSUMER);
        let mut inputs = [
            SourceUnitInput::new("std", "koven/algorithms/ranges.ko", p, &provider),
            SourceUnitInput::new("app", "app/main.ko", q, &consumer),
        ];
        if reverse {
            inputs.reverse();
        }
        let (names, mut types) = standard_environments();
        types.authorize_range_source(&sources, p).unwrap();
        types.authorize_range_extension_source(&sources, p).unwrap();
        let (_, _, owned) = analyze(&sources, &inputs, &names, &types);
        let owned = owned.ownership();
        let mut receipts = owned
            .borrow_results()
            .range_return_origins()
            .iter()
            .filter_map(|returned| Some((returned, returned.inline_source()?)));
        let (returned, [outer, inner]) = receipts.next().expect("actual entry chain returned");
        assert!(receipts.next().is_none());
        assert_eq!(outer.call(), returned.expression());
        assert_eq!(outer.argument(), inner.call());
        assert!(matches!(returned.origin(), UnitLoanTarget::Place(place) if place.is_root()));
        for fact in [outer, inner] {
            let mut actual = owned.loans().iter().filter(|loan| {
                loan.call() == fact.call()
                    && loan.argument() == fact.argument()
                    && loan.kind() == LoanKind::Shared
                    && loan.target() == returned.origin()
            });
            assert!(actual.next().is_some() && actual.next().is_none());
        }
    }

    // Same typed calls and declaration authority, but not the exact expression
    // body nominated by the producer collector. The checker must not grant its
    // Return scope to this near match merely because the inherited root agrees.
    use crate::native_tests::boxed_enum_tests::unit_source::{SourceRejectionKind, UnitSource};
    let standard = include_str!("../../../../lang-std/koven/algorithms/ranges.ko");
    let block = INLINE_ENTRY_PROVIDER.replace(
        "= take(entryListIdentity(xs), 1)",
        "{ return take(entryListIdentity(xs), 1) }",
    );
    assert_ne!(block, INLINE_ENTRY_PROVIDER);
    let source = format!("{standard}\n{block}");
    let rejected = UnitSource::analyze_with_type_environment(
        "trusted-inline-return-block.ko",
        &source,
        |sources, source, types| {
            types.authorize_range_source(sources, source).unwrap();
            types
                .authorize_range_extension_source(sources, source)
                .unwrap();
        },
    )
    .err()
    .expect("a similar block cannot acquire the expression body's receipt");
    assert!(matches!(rejected.kind, SourceRejectionKind::Diagnostics));
    assert!(
        rejected
            .report
            .diagnostics
            .iter()
            .any(|(stage, diagnostic)| {
                let span = diagnostic.primary_span();
                *stage == "ownership"
                    && diagnostic.code().to_string() == "L0164"
                    && &source[span.start()..span.end()] == "entryListIdentity(xs)"
            }),
        "{rejected:?}"
    );
}
