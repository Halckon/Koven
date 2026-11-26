//! Ordinary Unit evidence for a previously verified trusted Range tail.
use super::*;
use crate::native_tests::boxed_enum_tests::{
    assert_success, run_counted_allocations_in_order, unit_source::UnitSource,
};

const SOURCE: &str = r#"package p
            fun id(xs: List<Int>): borrow List<Int> from xs = xs
            fun sum_view(v: View<Int>, n: Int): Int {
                var total = n
                for (x in v) { total = total + x }
                return total
            }
            fun probe(flag: Boolean): Int {
                val xs = listOf(10, 20, 30, 40)
                borrow val alias = id(xs)
                return sum_view(rangeView(alias, 1, 3), 7)
            }
            fun entry(): Unit {
                if (probe(false) == 57) {
                    println("range checked")
                } else {
                    println("unexpected range result")
                }
            }"#;

fn lower(text: &str) -> Result<(Program, FunctionId), (crate::ssa::LoweringErrorKind, String)> {
    let mut sources = SourceMap::new();
    let (id, file) = crate::ssa::unit_lower_test_support::parsed(&mut sources, "p/main.ko", text);
    let inputs = [SourceUnitInput::new("root", "p/main.ko", id, &file)];
    let (name_environment, mut types) = standard_environments();
    types.authorize_range_source(&sources, id).unwrap();
    let (names, typed, owned) =
        crate::ssa::unit_lower_test_support::analyze(&sources, &inputs, &name_environment, &types);
    let entry = crate::ssa::unit_lower_test_support::declaration(&names, "p", "entry");
    crate::ssa::unit_lower::lower_scalar_unit_with_entry(
        &sources, &inputs, &names, &types, &typed, &owned, entry,
    )
    .map_err(|error| {
        (
            error.kind,
            sources.slice(error.span.unwrap()).unwrap().to_string(),
        )
    })
}

#[test]
fn original_authorized_named_range_scalar_tail() {
    let (program, root) = lower(SOURCE).expect("the original authorized Range tail");
    verify_program(&program).unwrap();
    let module = program.module(root.module()).unwrap();
    let probe = module
        .functions
        .iter()
        .find(|body| body.name.starts_with("koven.p.probe."))
        .unwrap();
    assert_named_range_releases_before_the_backing_owner(&program, probe.id, "p", None);
    let llvm = crate::llvm::render_verified_program_with_entry(&program, root).unwrap();
    assert_success(
        &run_counted_allocations_in_order(&llvm, &[0]),
        b"range checked\n",
    );
}

#[test]
fn original_authorized_named_range_scalar_tail_keeps_other_shapes_closed() {
    use crate::native_tests::boxed_enum_tests::unit_source::SourceRejectionKind;
    let rejected = UnitSource::analyze("unauthorized-app.ko", SOURCE)
        .err()
        .expect("an ordinary app cannot get permission for rangeView");
    assert!(matches!(rejected.kind, SourceRejectionKind::Diagnostics));
    assert!(
        rejected.report.diagnostics.iter().any(|(_, diagnostic)| {
            let span = diagnostic.primary_span();
            diagnostic.code().to_string() == "L0164"
                && SOURCE[span.start()..span.end()].starts_with("rangeView")
        }),
        "{rejected:?}"
    );

    const HEAD: &str = "borrow val alias = id(xs)";
    const TAIL: &str = "return sum_view(rangeView(alias, 1, 3), 7)";
    for (text, expected) in [
        (
            SOURCE
                .replacen(
                    "probe(flag: Boolean)",
                    "probe(flag: Boolean, other: List<Int>)",
                    1,
                )
                .replacen("probe(false)", "probe(false, listOf(10, 20, 30, 40))", 1)
                .replacen(TAIL, "return sum_view(rangeView(other, 1, 3), 7)", 1),
            "return sum_view(rangeView(other, 1, 3), 7)",
        ),
        (
            SOURCE
                .replacen(
                    HEAD,
                    "borrow val alias = id(xs); borrow val sibling = alias",
                    1,
                )
                .replacen(
                    TAIL,
                    "return sum_view(rangeView(alias, 1, 3), sibling.size)",
                    1,
                ),
            "return sum_view(rangeView(alias, 1, 3), sibling.size)",
        ),
        (
            SOURCE.replacen(
                TAIL,
                "return sum_view(rangeView(alias, 1, 3), if (flag) { return -1 } else { 7 })",
                1,
            ),
            "return -1",
        ),
    ] {
        let error = lower(&text)
            .err()
            .expect("the precise proof cannot be generalized");
        assert_eq!(
            error,
            (
                crate::ssa::LoweringErrorKind::UnsupportedNode,
                expected.to_string()
            ),
            "{text}"
        );
    }
}
fn assert_named_range_releases_before_the_backing_owner(
    program: &Program,
    root: FunctionId,
    package: &str,
    provider: Option<&str>,
) {
    let module = &program.modules[0];
    let entry = &module.functions[root.index()];
    assert_eq!(entry.blocks.len(), 1);
    let id = module
        .functions
        .iter()
        .find(|f| f.name.starts_with(&format!("koven.{package}.id.")))
        .unwrap()
        .id;
    let consumer = format!("koven.{package}.sum_view.");
    let observe = module
        .functions
        .iter()
        .find(|f| f.name.starts_with(&consumer))
        .unwrap()
        .id;
    let one = |matches: &dyn Fn(&Operation) -> bool| {
        let mut found = entry.instructions.iter().filter(|i| matches(&i.operation));
        let instruction = found.next().expect("expected one matching operation");
        assert!(found.next().is_none(), "an operation repeated");
        instruction
    };
    let producer = one(&|op| matches!(op, Operation::BorrowCall { callee, .. } if *callee == id));
    let Operation::BorrowCall {
        source, arguments, ..
    } = &producer.operation
    else {
        unreachable!()
    };
    assert_eq!(arguments, &[EntityId::Loan(*source)]);
    let [EntityId::Loan(alias)] = producer.results.as_slice() else {
        panic!("result loan");
    };
    let range = one(&|op| match op {
        Operation::RangeConstruct { source, .. } => provider.is_none() && source == alias,
        Operation::RangeCall { callee, source, .. } => {
            source == alias
                && provider.is_some_and(|expected| {
                    module.function(*callee).unwrap().name.starts_with(expected)
                })
        }
        _ => false,
    });
    let [EntityId::Value(view), EntityId::Loan(protection)] = range.results.as_slice() else {
        panic!("Range descriptor and protection");
    };
    let dispatch =
        one(&|op| matches!(op, Operation::DirectCall { callee, .. } if *callee == observe));
    let Operation::DirectCall { arguments, .. } = &dispatch.operation else {
        unreachable!()
    };
    let [EntityId::Loan(metadata), ..] = arguments.as_slice() else {
        panic!("consumer must borrow the descriptor");
    };
    {
        let [EntityId::Value(result)] = dispatch.results.as_slice() else {
            panic!("tail consumer yields one owned scalar");
        };
        let TerminatorKind::Return { values } = &entry.blocks[0].terminator.as_ref().unwrap().kind
        else {
            panic!("tail returns its scalar");
        };
        assert_eq!(values, &[*result]);
    }
    let descriptor_place = one(&|op| matches!(op, Operation::RootPlace { owner } if owner == view));
    let [EntityId::Place(view_place)] = descriptor_place.results.as_slice() else {
        panic!("descriptor place");
    };
    assert!(entry.instructions.iter().any(
        |i| matches!(i.operation, Operation::BorrowBegin { place, .. } if place == *view_place)
            && i.results == [EntityId::Loan(*metadata)]
    ));
    let list = one(&|op| matches!(op, Operation::ContainerConstruct { .. }));
    let [EntityId::Value(owner)] = list.results.as_slice() else {
        panic!("backing owner");
    };
    let backing_place =
        one(&|op| matches!(op, Operation::RootPlace { owner: actual } if actual == owner));
    let [EntityId::Place(root_place)] = backing_place.results.as_slice() else {
        panic!("backing place");
    };
    assert!(entry.instructions.iter().any(
        |i| matches!(i.operation, Operation::BorrowBegin { place, .. } if place == *root_place)
            && i.results == [EntityId::Loan(*source)]
    ));
    let [metadata_end, range_end, alias_end, source_end, owner_drop] = [
        Operation::BorrowEnd { loan: *metadata },
        Operation::RangeEnd {
            view: *view,
            source: *protection,
        },
        Operation::BorrowEnd { loan: *alias },
        Operation::BorrowEnd { loan: *source },
        Operation::Drop { owner: *owner },
    ]
    .map(|expected| one(&|op| *op == expected).id.index());
    assert!(
        [
            producer.id.index(),
            range.id.index(),
            dispatch.id.index(),
            metadata_end,
            range_end,
            alias_end,
            source_end,
            owner_drop
        ]
        .windows(2)
        .all(|w| w[0] < w[1])
    );
}

fn std_consumer() -> String {
    SOURCE
        .replacen("package p", "package app\nimport koven.algorithms.take", 1)
        .replacen("rangeView(alias, 1, 3)", "take(alias, 2)", 1)
        .replacen("fun entry()", "fun main()", 1)
        .replacen("probe(false) == 57", "probe(false) == 37", 1)
}

#[test]
fn ordinary_app_named_std_range_scalar_tail() {
    let consumer = std_consumer();
    for reverse in [false, true] {
        let (program, root) = unit_with_provider_order(&consumer, "", reverse);
        verify_program(&program).unwrap();
        let module = program.module(root.module()).unwrap();
        let probe = module
            .functions
            .iter()
            .find(|body| body.name.starts_with("koven.app.probe."))
            .unwrap();
        assert_named_range_releases_before_the_backing_owner(
            &program,
            probe.id,
            "app",
            Some("koven.koven.algorithms.take."),
        );
        let llvm = crate::llvm::render_verified_program_with_entry(&program, root).unwrap();
        assert_success(
            &run_counted_allocations_in_order(&llvm, &[0]),
            b"range checked\n",
        );
    }
}

#[test]
fn ordinary_app_named_std_range_scalar_tail_does_not_claim_computed_counts() {
    let mut sources = SourceMap::new();
    let provider = include_str!("../../../../lang-std/koven/algorithms/ranges.ko");
    let consumer = std_consumer().replace("take(alias, 2)", "take(alias, 1 + 1)");
    let (p, std_file) =
        crate::ssa::unit_lower_test_support::parsed(&mut sources, "ranges.ko", provider);
    let (q, app) = crate::ssa::unit_lower_test_support::parsed(&mut sources, "main.ko", &consumer);
    let inputs = [
        SourceUnitInput::new("std", "koven/algorithms/ranges.ko", p, &std_file),
        SourceUnitInput::new("app", "app/main.ko", q, &app),
    ];
    let (environment, mut types) = standard_environments();
    types.authorize_range_source(&sources, p).unwrap();
    types.authorize_range_extension_source(&sources, p).unwrap();
    let (names, typed, owned) =
        crate::ssa::unit_lower_test_support::analyze(&sources, &inputs, &environment, &types);
    let result = crate::ssa::unit_lower::lower_scalar_unit_with_entry(
        &sources,
        &inputs,
        &names,
        &types,
        &typed,
        &owned,
        crate::ssa::unit_lower_test_support::declaration(&names, "app", "main"),
    );
    let err = result
        .err()
        .expect("the fixed scalar tail does not prove arbitrary count evaluation");
    assert_eq!(err.kind, crate::ssa::LoweringErrorKind::UnsupportedNode);
    assert!(matches!(
        sources.slice(err.span.unwrap()),
        Ok("1 + 1" | "return sum_view(take(alias, 1 + 1), 7)")
    ));
}

#[test]
fn named_range_join_ends_after_observe_before_moving_backing() {
    let source = r#"package app
        import koven.algorithms.take
        fun mark(n: Int): Unit { if (n == 1) { println("left") } else { println("right") } }
        fun observe(window: View<Int>): Unit { for (value in window) {
            if (value == 7) { println("seven") } else { println("unexpected") }
        } }
        fun consume(own value: List<Int>): Unit { println("moved") }
        fun run(flag: Boolean): Unit {
            val backing = listOf(7, 9)
            borrow val part = take(backing, 1)
            if (flag) { mark(1) } else { mark(2) }
            observe(part)
            consume(backing)
        }
        fun main(): Unit { run(true); run(false) }"#;
    for provider_first in [true, false] {
        let (program, entry) = unit_with_provider_order(source, "", provider_first);
        let module = program.module(entry.module()).unwrap();
        let body = module
            .functions
            .iter()
            .find(|f| f.name.contains("run"))
            .unwrap();
        let actions: Vec<_> = body
            .instructions
            .iter()
            .filter_map(|inst| {
                let label = match &inst.operation {
                    Operation::RangeEnd { .. } => "range",
                    Operation::DirectCall { callee, .. }
                        if module.function(*callee).unwrap().name.contains("observe") =>
                    {
                        "observe"
                    }
                    Operation::DirectCall { callee, .. }
                        if module.function(*callee).unwrap().name.contains("consume") =>
                    {
                        "consume"
                    }
                    _ => return None,
                };
                Some((label, inst.block))
            })
            .collect();
        let [("observe", common), ("range", end), ("consume", moved)] = actions.as_slice() else {
            panic!("observed only once in the join before retirement and delivery: {actions:?}");
        };
        assert_eq!((common, common), (end, moved));
        let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        let output = run_counted_allocations_in_order(&llvm, &[0, 1]);
        assert_success(&output, b"left\nseven\nmoved\nright\nseven\nmoved\n");
    }
}

#[path = "shared_backing_pair.rs"]
mod shared_backing_pair;

#[test]
fn range_join_native_preserves_original_backing_when_the_other_list_is_reinitialized() {
    check_range_join_with_independent_reinitialization(false, false);
}

#[test]
fn range_join_moves_current_independent_owner_after_retiring_backing() {
    check_range_join_with_independent_reinitialization(true, false);
}

#[test]
fn range_join_preserves_backing_when_both_arms_move_and_reinitialize_other() {
    check_range_join_with_independent_reinitialization(true, true);
}

fn check_range_join_with_independent_reinitialization(with_tail: bool, both_arms: bool) {
    let source = r#"package app
        import koven.algorithms.take
        fun mark(n: Int): Unit { if (n == 2) { println("unchanged") } }
        fun observe(window: View<Int>): Unit { for (value in window) {
            if (value == 7) { println("seven") } else { println("unexpected") }
        } }
        fun consume(own value: List<Int>): Unit {
            if (value.size == 1) { println("other") }
            else { if (value.size == 2) { println("backing") } else { println("fresh") } }
        }
        fun run(flag: Boolean): Unit {
            var other = listOf(4)
            val backing = listOf(7, 9)
            borrow val part = take(backing, 1)
            if (flag) { consume(other); other = listOf(8, 10, 12) } else { mark(2) }
            observe(part)
            consume(backing)
        }
        fun main(): Unit { run(true); run(false) }"#;
    let source = if both_arms {
        source
            .replace("else { mark(2) }", "else { consume(other); other = listOf(20, 22, 24, 26) }")
            .replace("else { println(\"fresh\") }", "else { if (value.size == 3) { println(\"fresh\") } else { println(\"fresh-right\") } }")
    } else {
        source.to_owned()
    };
    let source = if with_tail {
        source.replace(
            "consume(backing)\n",
            "consume(backing)\n            consume(other)\n",
        )
    } else {
        source.to_owned()
    };
    for provider_first in [true, false] {
        let (program, entry) = unit_with_provider_order(&source, "", provider_first);
        let module = program.module(entry.module()).unwrap();
        let body = module
            .functions
            .iter()
            .find(|f| f.name.contains("run"))
            .unwrap();
        let actions: Vec<_> = body
            .instructions
            .iter()
            .filter_map(|inst| {
                let label = match &inst.operation {
                    Operation::RangeEnd { .. } => "range",
                    Operation::DirectCall { callee, .. } => {
                        let name = &module.function(*callee).unwrap().name;
                        if name.contains("observe") {
                            "observe"
                        } else if name.contains("consume") {
                            "consume"
                        } else {
                            return None;
                        }
                    }
                    _ => return None,
                };
                Some((label, inst.block))
            })
            .collect();
        let actions = if both_arms {
            let [("consume", then_arm), ("consume", else_arm), rest @ ..] = actions.as_slice()
            else {
                panic!("both actual move arms: {actions:?}");
            };
            assert_ne!(then_arm, else_arm);
            let [
                ("observe", common),
                ("range", end),
                ("consume", moved),
                ("consume", independent),
            ] = rest
            else {
                panic!("one common observer, Range end and separate owner moves");
            };
            assert!(![then_arm, else_arm].contains(&common));
            assert_eq!([common; 3], [end, moved, independent]);
            None
        } else {
            Some(actions.as_slice())
        };
        if let Some(actions) = actions {
            let [
                ("consume", arm),
                ("observe", common),
                ("range", end),
                ("consume", moved),
                tail @ ..,
            ] = actions
            else {
                panic!("true arm and common last use: {actions:?}");
            };
            assert_ne!(arm, common);
            assert_eq!((common, common), (end, moved));
            if with_tail {
                assert_eq!(tail, &[("consume", *common)]);
            } else {
                assert!(tail.is_empty());
            }
        }
        let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        if provider_first {
            let output = crate::native_tests::boxed_enum_tests::run_counted_allocations(
                &llvm,
                if both_arms { 6 } else { 5 },
            );
            assert_success(
                &output,
                if both_arms {
                    b"other\nseven\nbacking\nfresh\nother\nseven\nbacking\nfresh-right\n"
                } else if with_tail {
                    b"other\nseven\nbacking\nfresh\nunchanged\nseven\nbacking\nother\n"
                } else {
                    b"other\nseven\nbacking\nunchanged\nseven\nbacking\n"
                },
            );
        }
    }
    if both_arms {
        let std = include_str!("../../../../lang-std/koven/algorithms/ranges.ko");
        let source = source
            .replace("package app", "")
            .replace("import koven.algorithms.take", "")
            .replace("val backing = ", "var backing = ")
            .replace(
                "consume(other); other = listOf(20",
                "consume(backing); backing = listOf(20",
            );
        let joined = format!("{std}\n{source}");
        let rejected = UnitSource::analyze_with_type_environment(
            "range-join-moves-real-backing.ko",
            &joined,
            |sources, source, types| {
                types.authorize_range_source(sources, source).unwrap();
                types
                    .authorize_range_extension_source(sources, source)
                    .unwrap();
            },
        )
        .err()
        .expect("the true borrowed backing is not an independent owner");
        assert!(
            rejected.report.diagnostics.iter().any(|(_, diagnostic)| {
                diagnostic.code().to_string() == "L0135"
                    && rejected.sources.slice(diagnostic.primary_span()) == Ok("backing")
            }),
            "{:?}",
            rejected.report.diagnostics
        );
    }
}
