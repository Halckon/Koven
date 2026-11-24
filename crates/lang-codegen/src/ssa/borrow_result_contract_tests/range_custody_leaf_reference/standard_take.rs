//! Standard-library take with real source-qualified borrow and last-use checks.
#[test]
fn standard_take_keeps_a_callers_named_borrow_without_trusting_app_source() {
    assert_standard_take(StandardRangeMode::Bound);
}

#[test]
fn immediate_standard_take_ends_source_only_after_the_view_consumer_returns() {
    assert_standard_take(StandardRangeMode::NamedImmediate);
}

#[test]
fn inline_standard_take_transports_the_source_loan_until_the_view_consumer_returns() {
    assert_standard_take(StandardRangeMode::InlineImmediate);
}

#[test]
fn bound_standard_take_from_an_inline_loan_holds_the_actual_backing_list() {
    assert_standard_take(StandardRangeMode::InlineBound);
}

#[test]
fn standard_take_inline_source_reads_its_named_immutable_count() {
    assert_standard_take(StandardRangeMode::InlineNamedCount);
}

#[test]
fn bound_standard_take_with_named_count_preserves_backing_until_last_consumer() {
    assert_standard_take(StandardRangeMode::InlineBoundNamedCount);
}

#[test]
fn standard_take_inline_source_borrows_the_actual_owned_parameter() {
    assert_standard_take(StandardRangeMode::InlineOwnedBacking);
}

#[test]
fn standard_take_inline_source_borrows_the_actual_owned_parameter_only() {
    use crate::native_tests::boxed_enum_tests::unit_source::{SourceRejectionKind, UnitSource};
    let provider = include_str!("../../../../../lang-std/koven/algorithms/ranges.ko")
        .strip_prefix("package koven.algorithms\n")
        .unwrap();
    for (parameter, operand) in [
        ("xs: List<Int>", "take(id(xs), 1)"),
        ("inout xs: List<Int>", "take(id(xs), 1)"),
        ("own xs: List<Int>", "rangeView(id(xs), 0, 1)"),
    ] {
        let source = format!(
            "{provider}
            fun id(xs: List<Int>): borrow List<Int> from xs = xs
            fun observe(part: View<Int>): Unit {{}}
            fun survey({parameter}): Unit {{ borrow val part = {operand}; observe(part) }}"
        );
        let rejected = UnitSource::analyze_with_type_environment(
            "inline-take-parameter-negative.ko",
            &source,
            |sources, source, types| {
                types.authorize_range_source(sources, source).unwrap();
                types
                    .authorize_range_extension_source(sources, source)
                    .unwrap();
            },
        )
        .err()
        .expect("only an owned entry parameter and named Range provider may use the new route");
        assert!(matches!(rejected.kind, SourceRejectionKind::Diagnostics));
        let [(stage, diagnostic)] = rejected.report.diagnostics.as_slice() else {
            panic!("one diagnostic for {parameter} and {operand}: {rejected:?}");
        };
        assert_eq!(*stage, "ownership");
        assert_eq!(diagnostic.code().to_string(), "L0164");
        let span = diagnostic.primary_span();
        assert_eq!(&source[span.start()..span.end()], "id(xs)");
    }
}

#[test]
fn bound_standard_take_with_named_count_rejects_invalid_counts_and_premature_move() {
    use crate::native_tests::boxed_enum_tests::unit_source::{SourceRejectionKind, UnitSource};

    let provider = include_str!("../../../../../lang-std/koven/algorithms/ranges.ko")
        .strip_prefix("package koven.algorithms\n")
        .unwrap();
    for (body, code, rejected_expression) in [
        (
            "var n: Int = 2; observe(take(id(xs), n))",
            "L0164",
            "id(xs)",
        ),
        (
            "val n: Int = 1; observe(take(id(xs), n + 1))",
            "L0164",
            "id(xs)",
        ),
        (
            "var n: Int = 2; borrow val part = take(id(xs), n); observe(part)",
            "L0164",
            "id(xs)",
        ),
        (
            "val n: Int = 1; borrow val part = take(id(xs), n + 1); observe(part)",
            "L0164",
            "id(xs)",
        ),
        (
            "val n: Int = 2; borrow val part = take(id(xs), n); observe(part); consume(xs); observe(part)",
            "L0135",
            "xs",
        ),
    ] {
        let source = format!(
            "{provider}
        fun id(xs: List<Int>): borrow List<Int> from xs = xs
        fun observe(v: View<Int>): Unit {{}}
        fun consume(own xs: List<Int>): Unit {{}}
        fun main(): Unit {{ val xs = listOf(7, 9); {body} }}"
        );
        let rejected = UnitSource::analyze_with_type_environment(
            "inline-take-count-negative.ko",
            &source,
            |sources, source, types| {
                types.authorize_range_source(sources, source).unwrap();
                types
                    .authorize_range_extension_source(sources, source)
                    .unwrap();
            },
        )
        .err()
        .expect("the negative case must fail ordinary ownership checking");
        assert!(matches!(rejected.kind, SourceRejectionKind::Diagnostics));
        let [(stage, diagnostic)] = rejected.report.diagnostics.as_slice() else {
            panic!("one ownership error for {body}: {rejected:?}");
        };
        assert_eq!(*stage, "ownership");
        assert_eq!(diagnostic.code().to_string(), code, "{body}: {rejected:?}");
        let span = diagnostic.primary_span();
        assert_eq!(
            &source[span.start() as usize..span.end() as usize],
            rejected_expression,
        );
    }
}

enum StandardRangeMode {
    Bound,
    NamedImmediate,
    InlineImmediate,
    InlineBound,
    InlineNamedCount,
    InlineBoundNamedCount,
    InlineOwnedBacking,
}

fn assert_standard_take(mode: StandardRangeMode) {
    use crate::{
        native_tests::boxed_enum_tests::{assert_success, run_counted_allocations_in_order},
        ssa::{
            model::{EntityId, Operation},
            range_lowering_tests::unit_with_provider_order,
        },
    };
    let source = "package app
        import koven.algorithms.take
        fun id(xs: List<Int>): borrow List<Int> from xs = xs
        fun observe(v: View<Int>): Unit { for (item in v) { if (item == 7) { println(\"range\") } else { println(\"wrong item\") } } }
        fun consume(own xs: List<Int>): Unit { if (xs.size == 2) { println(\"moved\") } }
        fun main(): Unit { val xs = listOf(7, 9); borrow val backing = id(xs); borrow val part = take(backing, 1); observe(part); consume(xs) }";
    let source = match mode {
        StandardRangeMode::Bound => source.to_owned(),
        StandardRangeMode::NamedImmediate => source.replace(
            "borrow val part = take(backing, 1); observe(part)",
            "observe(take(backing, 1))",
        ),
        StandardRangeMode::InlineImmediate => source.replace(
            "borrow val backing = id(xs); borrow val part = take(backing, 1); observe(part)",
            "observe(take(id(xs), 1))",
        ),
        StandardRangeMode::InlineNamedCount => source
            .replace(
                "borrow val backing = id(xs); borrow val part = take(backing, 1); observe(part)",
                "val n: Int = 2; observe(take(id(xs), n))",
            )
            .replace("println(\"wrong item\")", "println(\"second\")"),
        StandardRangeMode::InlineBoundNamedCount => source
            .replace(
                "borrow val backing = id(xs); borrow val part = take(backing, 1); observe(part)",
                "val n: Int = 2; borrow val part = take(id(xs), n); observe(part); observe(part)",
            )
            .replace("println(\"wrong item\")", "println(\"second\")"),
        StandardRangeMode::InlineOwnedBacking => source
            .replace(
                "fun main(): Unit { val xs = listOf(7, 9); borrow val backing = id(xs); borrow val part = take(backing, 1); observe(part); consume(xs) }",
                "fun survey(own xs: List<Int>): Unit { val n: Int = 2; borrow val part = take(id(xs), n); observe(part); observe(part); consume(xs) }
                fun main(): Unit { val sibling = listOf(11, 12); survey(listOf(7, 9)); consume(sibling) }",
            )
            .replace("println(\"wrong item\")", "println(\"second\")"),
        StandardRangeMode::InlineBound => source.replace(
            "borrow val backing = id(xs); borrow val part = take(backing, 1)",
            "borrow val part = take(id(xs), 1)",
        ),
    };
    for reverse in [false, true] {
        let (program, entry) = unit_with_provider_order(&source, "", reverse);
        let module = program.module(entry.module()).unwrap();
        let uses_owned_backing = matches!(mode, StandardRangeMode::InlineOwnedBacking);
        let body = if uses_owned_backing {
            module
                .functions
                .iter()
                .find(|function| function.name.contains("survey"))
                .unwrap()
        } else {
            module.function(entry).unwrap()
        };
        let [block] = body.blocks.as_slice() else {
            panic!("the application caller should remain a straight-line body");
        };
        let owners = if uses_owned_backing {
            assert!(
                !body
                    .instructions
                    .iter()
                    .any(|inst| matches!(inst.operation, Operation::ContainerConstruct { .. }))
            );
            block.parameters.as_slice()
        } else {
            body.instructions
                .iter()
                .find_map(|inst| {
                    matches!(inst.operation, Operation::ContainerConstruct { .. })
                        .then_some(inst.results.as_slice())
                })
                .unwrap()
        };
        let [owner @ EntityId::Value(_)] = owners else {
            panic!("one backing list");
        };
        let (root, returned) = body
            .instructions
            .iter()
            .find_map(|inst| match (&inst.operation, inst.results.as_slice()) {
                (Operation::BorrowCall { source, .. }, [EntityId::Loan(returned)]) => {
                    Some((*source, *returned))
                }
                _ => None,
            })
            .unwrap();
        let (range, view, protection, count_loan) = body
            .instructions
            .iter()
            .find_map(|inst| match (&inst.operation, inst.results.as_slice()) {
                (
                    Operation::RangeCall {
                        callee,
                        source,
                        arguments,
                    },
                    [EntityId::Value(view), EntityId::Loan(protection)],
                ) => {
                    assert_eq!(*source, returned);
                    let producer = module.function(*callee).unwrap();
                    assert!(producer.name.contains("take"));
                    assert_ne!(
                        producer.origin.span().source_id(),
                        body.origin.span().source_id()
                    );
                    let [EntityId::Loan(src), EntityId::Loan(count)] = arguments.as_slice() else {
                        panic!("take receives backing and count by borrow")
                    };
                    assert_eq!(src, source);
                    Some((inst.id, *view, *protection, *count))
                }
                _ => None,
            })
            .unwrap();
        if matches!(
            mode,
            StandardRangeMode::InlineNamedCount
                | StandardRangeMode::InlineBoundNamedCount
                | StandardRangeMode::InlineOwnedBacking
        ) {
            use crate::ssa::model::ScalarConstant;
            let root_of = |id| {
                let place = body
                    .instructions
                    .iter()
                    .find_map(|inst| match (&inst.operation, inst.results.as_slice()) {
                        (Operation::BorrowBegin { place, .. }, [EntityId::Loan(loan)])
                            if *loan == id =>
                        {
                            Some(*place)
                        }
                        _ => None,
                    })
                    .expect("the actual incoming loan has a BorrowBegin");
                body.instructions
                    .iter()
                    .find_map(|inst| match (&inst.operation, inst.results.as_slice()) {
                        (Operation::RootPlace { owner }, [EntityId::Place(p)]) if *p == place => {
                            Some(*owner)
                        }
                        _ => None,
                    })
                    .expect("the loan has a real root place")
            };
            assert_eq!(EntityId::Value(root_of(root)), *owner);
            assert_ne!(count_loan, root);
            assert_ne!(count_loan, returned);
            let count_owner = root_of(count_loan);
            assert!(body.instructions.iter().any(|inst| inst.results.as_slice()
                == [EntityId::Value(count_owner)]
                && inst.operation == Operation::Constant(ScalarConstant::Integer(2))));
        }
        let after_range = block
            .instructions
            .iter()
            .skip_while(|id| **id != range)
            .skip(1)
            .map(|id| &body.instruction(*id).unwrap().operation)
            .collect::<Vec<_>>();
        if matches!(
            mode,
            StandardRangeMode::NamedImmediate
                | StandardRangeMode::InlineImmediate
                | StandardRangeMode::InlineNamedCount
        ) {
            let [
                Operation::BorrowEnd {
                    loan: retired_count,
                },
                Operation::RootPlace {
                    owner: metadata_owner,
                },
                Operation::BorrowBegin { .. },
                Operation::DirectCall {
                    arguments, callee, ..
                },
                Operation::BorrowEnd { loan: view_loan },
                Operation::RangeEnd {
                    view: actual_view,
                    source: actual_protection,
                },
                ..,
            ] = after_range.as_slice()
            else {
                panic!(
                    "the real synchronous View consumer precedes metadata and Range retirement: {after_range:?}"
                );
            };
            assert_eq!(*retired_count, count_loan);
            assert_eq!(*metadata_owner, view);
            assert!(module.function(*callee).unwrap().name.contains("observe"));
            assert_eq!(arguments.as_slice(), &[EntityId::Loan(*view_loan)]);
            assert_eq!((*actual_view, *actual_protection), (view, protection));
        }
        if matches!(
            mode,
            StandardRangeMode::InlineBoundNamedCount | StandardRangeMode::InlineOwnedBacking
        ) {
            let at = |op: Operation| {
                let positions = after_range
                    .iter()
                    .enumerate()
                    .filter_map(|(i, &actual)| (*actual == op).then_some(i))
                    .collect::<Vec<_>>();
                let [only] = positions.as_slice() else {
                    panic!("expected one exact retirement: {op:?}");
                };
                *only
            };
            let end_count = at(Operation::BorrowEnd { loan: count_loan });
            let end_range = at(Operation::RangeEnd {
                view,
                source: protection,
            });
            let calls = body
                .instructions
                .iter()
                .filter_map(|inst| match &inst.operation {
                    Operation::DirectCall {
                        callee, arguments, ..
                    } if module.function(*callee).unwrap().name.contains("observe") => {
                        let [EntityId::Loan(loan)] = arguments.as_slice() else {
                            panic!("observe must receive one actual metadata loan");
                        };
                        Some((&inst.operation, *loan))
                    }
                    _ => None,
                })
                .collect::<Vec<_>>();
            let [(first, first_loan), (second, second_loan)] = calls.as_slice() else {
                panic!("both uses of the bound view survive native lowering");
            };
            let index = |op: &Operation| {
                after_range
                    .iter()
                    .position(|&actual| std::ptr::eq(op, actual))
                    .unwrap()
            };
            let same_view = |id| {
                body.instructions.iter().any(|inst| {
                    let Operation::BorrowBegin { place, .. } = inst.operation else {
                        return false;
                    };
                    inst.results.as_slice() == [EntityId::Loan(id)]
                        && body.instructions.iter().any(|root| {
                            root.operation == Operation::RootPlace { owner: view }
                                && root.results.as_slice() == [EntityId::Place(place)]
                        })
                })
            };
            assert_eq!(end_count, 0);
            assert!(same_view(*first_loan) && same_view(*second_loan));
            assert!(
                end_count < index(first)
                    && index(first) < index(second)
                    && index(second) < end_range
            );
        }
        let retired = after_range
            .into_iter()
            .filter_map(|op| match op {
                Operation::BorrowEnd { loan } if *loan == returned || *loan == root => Some(op),
                Operation::RangeEnd { .. } => Some(op),
                Operation::DirectCall { arguments, .. } if arguments.as_slice() == [*owner] => {
                    Some(op)
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        let [end_view, end_returned, end_root, move_owner] = retired.as_slice() else {
            panic!("one retirement for each dependency, then one owner move: {retired:?}");
        };
        assert_eq!(
            **end_view,
            Operation::RangeEnd {
                view,
                source: protection
            }
        );
        assert_eq!(**end_returned, Operation::BorrowEnd { loan: returned });
        assert_eq!(**end_root, Operation::BorrowEnd { loan: root });
        assert!(matches!(move_owner, Operation::DirectCall { .. }));
        let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        let output = run_counted_allocations_in_order(
            &llvm,
            if uses_owned_backing { &[1, 0] } else { &[0] },
        );
        if uses_owned_backing {
            assert_success(&output, b"range\nsecond\nrange\nsecond\nmoved\nmoved\n");
        } else if matches!(
            mode,
            StandardRangeMode::InlineBoundNamedCount | StandardRangeMode::InlineOwnedBacking
        ) {
            assert_success(&output, b"range\nsecond\nrange\nsecond\nmoved\n");
        } else if matches!(mode, StandardRangeMode::InlineNamedCount) {
            assert_success(&output, b"range\nsecond\nmoved\n");
        } else {
            assert_success(&output, b"range\nmoved\n");
        }
    }
}
