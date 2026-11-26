//! Ordinary production proof of both actual retirements sharing one live backing.
use super::*;
use crate::native_tests::boxed_enum_tests::{
    assert_success, run_counted_allocations_in_order, unit_source::UnitSource,
};

#[test]
fn ordinary_shared_backing_range_pair_has_distinct_retirements() {
    let source = r#"package app
        import koven.algorithms.take
        import koven.algorithms.drop
        fun id(xs: List<Int>): borrow List<Int> from xs = xs
        fun read(v: View<Int>): Unit { for (item in v) {
            if (item == 7) { println("seven") } else if (item == 9) { println("nine") } else { println("wrong") }
        } }
        fun compare(a: View<Int>, b: View<Int>): Unit { read(a); read(b) }
        fun main(): Unit {
            val xs = listOf(7, 9)
            val n: Int = 1
            compare(take(id(xs), n), drop(id(xs), n))
        }"#;
    for (input, mirror) in [
        (source.to_owned(), false),
        (
            source.replace(
                "take(id(xs), n), drop(id(xs), n)",
                "drop(id(xs), n), take(id(xs), n)",
            ),
            true,
        ),
    ] {
        let (program, entry) = lower_pair(&input, mirror);
        let module = program.module(entry.module()).unwrap();
        let body = module.function(entry).unwrap();
        let [EntityId::Value(owner)] = body
            .instructions
            .iter()
            .find_map(|inst| {
                matches!(inst.operation, Operation::ContainerConstruct { .. })
                    .then_some(inst.results.as_slice())
            })
            .unwrap()
        else {
            panic!("actual List")
        };
        let borrows: Vec<_> = body
            .instructions
            .iter()
            .filter_map(|inst| match (&inst.operation, inst.results.as_slice()) {
                (Operation::BorrowCall { source, .. }, [EntityId::Loan(result)]) => {
                    Some((inst.id.index(), *source, *result))
                }
                _ => None,
            })
            .collect();
        let ranges: Vec<_> = body
            .instructions
            .iter()
            .filter_map(|inst| match (&inst.operation, inst.results.as_slice()) {
                (
                    Operation::RangeCall { source, callee, .. },
                    [EntityId::Value(view), EntityId::Loan(protection)],
                ) => Some((
                    inst.id.index(),
                    *source,
                    *view,
                    *protection,
                    module.function(*callee).unwrap().name.as_str(),
                )),
                _ => None,
            })
            .collect();
        let [_, _] = borrows.as_slice() else {
            panic!("two actual borrow calls")
        };
        let [_, _] = ranges.as_slice() else {
            panic!("two actual standard Range calls")
        };
        assert_ne!(borrows[0].1, borrows[1].1);
        assert_ne!(borrows[0].2, borrows[1].2);
        assert_ne!(ranges[0].2, ranges[1].2);
        assert_ne!(ranges[0].3, ranges[1].3);
        assert!(
            borrows[0].0 < ranges[0].0 && ranges[0].0 < borrows[1].0 && borrows[1].0 < ranges[1].0
        );
        let call = body
            .instructions
            .iter()
            .find(|inst| {
                matches!(inst.operation, Operation::DirectCall { callee, .. }
            if module.function(callee).unwrap().name.contains("compare"))
            })
            .unwrap();
        let Operation::DirectCall { arguments, .. } = &call.operation else {
            unreachable!()
        };
        let [EntityId::Loan(a), EntityId::Loan(b)] = arguments.as_slice() else {
            panic!("two distinct descriptor arguments")
        };
        assert_ne!(a, b);
        let root_of = |loan| {
            let place = body
                .instructions
                .iter()
                .find_map(|inst| match (&inst.operation, inst.results.as_slice()) {
                    (Operation::BorrowBegin { place, .. }, [EntityId::Loan(result)])
                        if *result == loan =>
                    {
                        Some(*place)
                    }
                    _ => None,
                })
                .unwrap();
            body.instructions
                .iter()
                .find_map(|inst| match (&inst.operation, inst.results.as_slice()) {
                    (Operation::RootPlace { owner }, [EntityId::Place(result)])
                        if *result == place =>
                    {
                        Some(*owner)
                    }
                    _ => None,
                })
                .unwrap()
        };
        let position = |op| {
            let rows: Vec<_> = body
                .instructions
                .iter()
                .filter(|inst| inst.operation == op)
                .collect();
            let [only] = rows.as_slice() else {
                panic!("exactly one {op:?}")
            };
            only.id.index()
        };
        let drop = position(Operation::Drop { owner: *owner });
        for (i, arg) in [a, b].into_iter().enumerate() {
            let (_, root, returned) = borrows[i];
            let (_, source, view, protection, callee) = ranges[i];
            assert!(callee.contains(if (i == 0) != mirror { "take" } else { "drop" }));
            assert_eq!(root_of(root), *owner);
            assert_eq!(source, returned);
            assert_eq!(root_of(*arg), view);
            let order = [
                call.id.index(),
                position(Operation::BorrowEnd { loan: *arg }),
                position(Operation::RangeEnd {
                    view,
                    source: protection,
                }),
                position(Operation::BorrowEnd { loan: returned }),
                position(Operation::BorrowEnd { loan: root }),
                drop,
            ];
            assert!(order.windows(2).all(|pair| pair[0] < pair[1]), "{order:?}");
            eprintln!(
                "mirror={mirror}, operand={i}, observe/range/source/shared List drop={order:?}"
            );
        }
        assert!(
            position(Operation::BorrowEnd { loan: borrows[1].1 })
                < position(Operation::BorrowEnd { loan: *a }),
            "the later operand is completely retired before the earlier operand"
        );
        let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        if !mirror {
            let output = run_counted_allocations_in_order(&llvm, &[0]);
            assert_success(&output, b"seven\nnine\n");
        }
    }
}

fn lower_pair(source: &str, reverse: bool) -> (Program, FunctionId) {
    use lang_frontend::ownership_checking::{RangeUseSite, UnitLoanTarget};
    let mut sources = SourceMap::new();
    let (p, standard) = crate::ssa::unit_lower_test_support::parsed(
        &mut sources,
        "ranges.ko",
        include_str!("../../../../lang-std/koven/algorithms/ranges.ko"),
    );
    let (q, application) =
        crate::ssa::unit_lower_test_support::parsed(&mut sources, "main.ko", source);
    let mut inputs = [
        SourceUnitInput::new("std", "koven/algorithms/ranges.ko", p, &standard),
        SourceUnitInput::new("app", "app/main.ko", q, &application),
    ];
    if reverse {
        inputs.reverse();
    }
    let (environment, mut types) = standard_environments();
    types.authorize_range_source(&sources, p).unwrap();
    types.authorize_range_extension_source(&sources, p).unwrap();
    let (names, typed, owned) =
        crate::ssa::unit_lower_test_support::analyze(&sources, &inputs, &environment, &types);
    let [first, second] = owned.ownership().borrow_results().range_uses() else {
        panic!("exact two certified range providers");
    };
    let [RangeUseSite::Call(a), RangeUseSite::Call(b)] = [first.site(), second.site()] else {
        panic!("two synchronous handoffs");
    };
    assert_eq!(a, b);
    assert_eq!(first.origin(), second.origin());
    assert!(matches!(first.origin(), UnitLoanTarget::Place(place) if place.is_root()));
    assert_ne!(first.expression(), second.expression());
    let [Some(a), Some(b)] = [first.upstream_source_loan(), second.upstream_source_loan()] else {
        panic!("two real provider source loans");
    };
    assert_ne!(a.call(), b.call());
    assert_ne!(a.argument(), b.argument());
    let outcome = crate::ssa::unit_lower::lower_scalar_unit_with_entry(
        &sources,
        &inputs,
        &names,
        &types,
        &typed,
        &owned,
        crate::ssa::unit_lower_test_support::declaration(&names, "app", "main"),
    )
    .unwrap_or_else(|error| {
        panic!(
            "{error:?} {:?}",
            error.span.and_then(|s| sources.slice(s).ok())
        )
    });
    verify_program(&outcome.0).unwrap();
    outcome
}

#[test]
fn ordinary_shared_backing_range_pair_preserves_neighbor_rejections() {
    let std = include_str!("../../../../lang-std/koven/algorithms/ranges.ko");
    let source = |variant: &str| {
        format!(
            "{std}
        fun read(v: View<Int>): Unit {{}}
        fun compare(a: View<Int>, b: View<Int>): Unit {{ read(a); read(b) }}
        fun id(xs: List<Int>): borrow List<Int> from xs = xs
        fun consume(own xs: List<Int>): Unit {{}}
        fun check(): Unit {{
            val xs = listOf(7, 9)
            val n: Int = 1
            val other: Int = 1
            {variant}
        }}"
        )
    };
    for (variant, code) in [
        ("compare(take(id(xs), n), take(id(xs), n))", "L0164"),
        ("compare(take(id(xs), n), drop(id(xs), other))", "L0164"),
        ("compare(take(id(xs), n), drop(id(xs), 1))", "L0164"),
        (
            "borrow val hold = take(id(xs), n); consume(xs); compare(take(id(xs), n), drop(id(xs), n)); read(hold)",
            "L0135",
        ),
    ] {
        let src = source(variant);
        let rejected = UnitSource::analyze_with_type_environment(
            "shared-backing-negative.ko",
            &src,
            |sources, id, types| {
                types.authorize_range_source(sources, id).unwrap();
                types.authorize_range_extension_source(sources, id).unwrap();
            },
        )
        .err()
        .expect("unsupported neighboring shape");
        assert!(
            rejected
                .report
                .diagnostics
                .iter()
                .any(|(stage, diagnostic)| *stage == "ownership"
                    && diagnostic.code().to_string() == code),
            "{variant}: {rejected:?}"
        );
    }
}
