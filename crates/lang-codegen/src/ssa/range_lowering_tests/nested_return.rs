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
