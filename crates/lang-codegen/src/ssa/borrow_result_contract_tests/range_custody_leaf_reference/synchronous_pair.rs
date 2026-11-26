#[test]
fn synchronous_range_pair_retires_both_actual_backings_after_observing() {
    use crate::{
        native_tests::boxed_enum_tests::{assert_success, run_counted_allocations},
        ssa::{
            model::{EntityId, Operation},
            range_lowering_tests::unit_with_provider_order,
        },
    };

    let source = "package app
        import koven.algorithms.take
        fun id(xs: List<String>): borrow List<String> from xs = xs
        fun compare(a: View<String>, b: View<String>): Unit {
            for (item in a) { println(item) }
            for (item in b) { println(item) }
        }
        fun main(): Unit {
            val left = listOf(\"left\".clone())
            val right = listOf(\"right\".clone())
            compare(take(id(left), 1), take(id(right), 1))
        }";
    let (program, entry) = unit_with_provider_order(source, "", true);
    let module = program.module(entry.module()).unwrap();
    let body = module.function(entry).unwrap();
    let owners = body
        .instructions
        .iter()
        .filter_map(|inst| {
            matches!(inst.operation, Operation::ContainerConstruct { .. }).then(|| inst.results[0])
        })
        .collect::<Vec<_>>();
    let borrows = body
        .instructions
        .iter()
        .filter_map(|inst| match (&inst.operation, inst.results.as_slice()) {
            (Operation::BorrowCall { source, .. }, [EntityId::Loan(result)]) => {
                Some((*source, *result))
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    let ranges = body
        .instructions
        .iter()
        .filter_map(|inst| match (&inst.operation, inst.results.as_slice()) {
            (
                Operation::RangeCall { callee, source, .. },
                [EntityId::Value(view), EntityId::Loan(kept)],
            ) => {
                let producer = module.function(*callee).unwrap();
                assert!(producer.name.contains("take"));
                assert_ne!(
                    producer.origin.span().source_id(),
                    body.origin.span().source_id()
                );
                Some((*source, *view, *kept))
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    let [call] = body
        .instructions
        .iter()
        .filter(|inst| matches!(inst.operation, Operation::DirectCall { .. }))
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual synchronous consumer");
    };
    let Operation::DirectCall {
        callee, arguments, ..
    } = &call.operation
    else {
        unreachable!()
    };
    assert!(module.function(*callee).unwrap().name.contains("compare"));
    assert_eq!(
        (owners.len(), borrows.len(), ranges.len(), arguments.len()),
        (2, 2, 2, 2)
    );
    assert_ne!(owners[0], owners[1]);
    let root_of = |target| {
        let place = body
            .instructions
            .iter()
            .find_map(|inst| match (&inst.operation, inst.results.as_slice()) {
                (Operation::BorrowBegin { place, .. }, [EntityId::Loan(loan)])
                    if *loan == target =>
                {
                    Some(*place)
                }
                _ => None,
            })
            .unwrap();
        body.instructions
            .iter()
            .find_map(|inst| match (&inst.operation, inst.results.as_slice()) {
                (Operation::RootPlace { owner }, [EntityId::Place(p)]) if *p == place => {
                    Some(*owner)
                }
                _ => None,
            })
            .unwrap()
    };
    let position = |operation| {
        let [found] = body
            .instructions
            .iter()
            .filter(|inst| inst.operation == operation)
            .collect::<Vec<_>>()[..]
        else {
            panic!("expected exactly one {operation:?}");
        };
        found.id.index()
    };
    for i in 0..2 {
        let (root, returned) = borrows[i];
        let (range_source, view, protection) = ranges[i];
        let EntityId::Value(owner) = owners[i] else {
            panic!("real allocated List");
        };
        let EntityId::Loan(metadata) = arguments[i] else {
            panic!("real metadata borrow");
        };
        assert_eq!(range_source, returned);
        assert_eq!(root_of(root), owner);
        assert_eq!(root_of(metadata), view);
        let order = [
            call.id.index(),
            position(Operation::BorrowEnd { loan: metadata }),
            position(Operation::RangeEnd {
                view,
                source: protection,
            }),
            position(Operation::BorrowEnd { loan: returned }),
            position(Operation::BorrowEnd { loan: root }),
            position(Operation::Drop { owner }),
        ];
        assert!(order.windows(2).all(|pair| pair[0] < pair[1]), "{order:?}");
    }
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    let output = run_counted_allocations(&llvm, 4);
    assert_success(&output, b"left\nright\n");
}

#[test]
fn synchronous_range_pair_does_not_claim_aliases_or_unproved_operands() {
    use crate::native_tests::boxed_enum_tests::unit_source::{SourceRejectionKind, UnitSource};
    let std = include_str!("../../../../../lang-std/koven/algorithms/ranges.ko")
        .strip_prefix("package koven.algorithms\n")
        .unwrap();
    for body in [
        "compare(take(id(left), 1), take(id(left), 1))",
        "var n: Int = 1; compare(take(id(left), 1), take(id(right), n))",
        "triple(take(id(left), 1), take(id(right), 1), take(id(third), 1))",
    ] {
        let source = format!("{std}
            fun id(xs: List<Int>): borrow List<Int> from xs = xs
            fun compare(a: View<Int>, b: View<Int>): Unit {{}}
            fun triple(a: View<Int>, b: View<Int>, c: View<Int>): Unit {{}}
            fun main(): Unit {{ val left=listOf(7); val right=listOf(9); val third=listOf(11); {body} }}");
        let rejected = UnitSource::analyze_with_type_environment(
            "range-pair-negative.ko",
            &source,
            |sources, source, types| {
                types.authorize_range_source(sources, source).unwrap();
                types
                    .authorize_range_extension_source(sources, source)
                    .unwrap();
            },
        )
        .err()
        .expect("the independent-source proof must remain exact");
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
                        && &source[span.start()..span.end()] == "id(left)"
                }),
            "{body}: {rejected:?}"
        );
    }
}
