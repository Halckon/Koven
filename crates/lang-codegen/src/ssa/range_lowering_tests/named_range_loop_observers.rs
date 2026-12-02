//! Exercise only the ordinary checked permission and the actual provider it selects.
use super::super::local_control::support::{Pipeline, lower, lower_positive};
use crate::native_tests::boxed_enum_tests::{assert_success, run_counted_allocations_in_order};

const BRANCH: &str = "if(flag){read(part)}else{read(part)}";

#[test]
fn ordinary_named_range_loop_observers_preserve_provider_and_final_owner() {
    let source = format!(
        r#"
    fun read(part: View<Int>): Unit {{ println("read") }}
    fun other(part: View<Int>): Unit {{ println("other") }}
    fun consume(own root: List<Int>): Unit {{ println("owner") }}
    fun scan(flag:Boolean):Unit {{
        val root=listOf(7,9)
        block {{
            borrow val part=take(root,2)
            for(item in part){{{BRANCH}}}
            read(part)
        }}
        consume(root)
    }}
    fun main():Unit{{scan(true);scan(false)}}
    "#
    );
    for pipeline in [Pipeline::Unit, Pipeline::UnitReversed] {
        for (input, expected) in [
            (
                source.clone(),
                b"read\nread\nread\nowner\nread\nread\nread\nowner\n".as_slice(),
            ),
            (
                source.replace("take(root,2)", "take(root,0)"),
                b"read\nowner\nread\nowner\n".as_slice(),
            ),
        ] {
            let lowered = lower_positive(&input, BRANCH, pipeline);
            let span = lowered.expected_span;
            let (program, entry) =
                lowered.require_success("verified exact named Range provider/branch");
            assert_same_backedge(&program, entry, span);
            let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
            assert_success(&run_counted_allocations_in_order(&llvm, &[0, 1]), expected);
        }
        for wrong in [
            "if(!flag){read(part)}else{read(part)}",
            "if(flag){read(part)}else{other(part)}",
        ] {
            let input = source.replace(BRANCH, wrong);
            let lowered = lower(&input, wrong, pipeline);
            let error = lowered.result.err().expect("unproved guard/observer");
            assert_eq!(error.kind, crate::ssa::LoweringErrorKind::UnsupportedNode);
            assert_eq!(error.span, Some(lowered.expected_span));
        }
    }
}

fn assert_same_backedge(
    program: &crate::ssa::model::Program,
    entry: crate::ssa::model::FunctionId,
    span: lang_frontend::source::Span,
) {
    use crate::ssa::model::{Operation, TerminatorKind};
    let module = program.module(entry.module()).unwrap();
    let (f, selected) = module
        .functions
        .iter()
        .find_map(|f| {
            f.blocks.iter().find_map(|block| {
                let end = block.terminator.as_ref()?;
                if end.origin.span() == span
                    && let TerminatorKind::Conditional {
                        when_true,
                        when_false,
                        ..
                    } = &end.kind
                {
                    return Some((f, [when_true, when_false]));
                }
                None
            })
        })
        .expect("actual source-qualified conditional");
    let [left, right] = selected.map(|edge| {
        let arm = f.block(edge.target).unwrap();
        assert!(arm.instructions.iter().all(|i| !matches!(
            f.instruction(*i).unwrap().operation, Operation::RangeEnd { .. } | Operation::Drop { .. }
        )));
        assert_eq!(arm.instructions.iter().filter(|i| {
            matches!(f.instruction(**i).unwrap().operation,
                Operation::DirectCall { callee, .. } if module.function(callee).unwrap().name.contains("read"))
        }).count(), 1);
        let TerminatorKind::Branch(to) = &arm.terminator.as_ref().unwrap().kind else {
            panic!("both observer arms actually continue");
        };
        to.target
    });
    assert_eq!(
        left, right,
        "both observer arms join before ending the element"
    );
    let join = f.block(left).unwrap();
    let TerminatorKind::Branch(back) = &join.terminator.as_ref().unwrap().kind else {
        panic!("real iteration latch branches back");
    };
    assert!(
        matches!(
            f.block(back.target)
                .unwrap()
                .terminator
                .as_ref()
                .unwrap()
                .kind,
            TerminatorKind::Conditional { .. }
        ),
        "latch returns to the original has-next test"
    );
    assert!(
        join.instructions.iter().any(|i| matches!(
            f.instruction(*i).unwrap().operation,
            Operation::BorrowEnd { .. }
        )),
        "the actual latch ends the current element loan before re-entering"
    );
    assert!(
        join.instructions.iter().all(|i| !matches!(
            f.instruction(*i).unwrap().operation,
            Operation::RangeEnd { .. } | Operation::Drop { .. }
        )),
        "the Range and backing are never disposed on the backedge"
    );
    assert_eq!(
        f.instructions
            .iter()
            .filter(|i| matches!(i.operation, Operation::RangeEnd { .. }))
            .count(),
        1
    );
}

#[path = "named_range_loop_read_continue.rs"]
mod read_continue;

#[test]
fn two_named_range_providers_keep_distinct_expiry_and_one_backing_move() {
    use crate::ssa::unit_lower_test_support::{declaration, parsed};
    use lang_frontend::{
        name_resolution::{
            SourceUnitInput, index_compilation_unit, resolve_compilation_unit_names,
        },
        ownership_checking::{
            UnitDropPoint, UnitIterationCleanupAction as Action, UnitIterationExitKind as Exit,
            UnitIterationSourceAccess, UnitLoanTarget, UnitValueDeliveryKind,
            check_compilation_unit_ownership, owned_compilation_unit_view,
        },
        parser::{Expression, Statement},
        source::SourceMap,
        type_checking::{
            IterationProvider, UnitExpressionId, UnitStatementId, check_compilation_unit_types,
            complete_compilation_unit_types, standard_environments,
        },
    };
    let app = r#"package app
import koven.algorithms.take
fun readItem(item: Int): Unit { println("first") }
fun read(part: View<Int>): Unit { println("second") }
fun consume(own root: List<Int>): Unit { println("owner") }
fun run(flag: Boolean): Unit {
    val root = listOf(7, 9)
    block {
        borrow val part = take(root, 2)
        for (first in part) { readItem(first) }
        for (second in part) { if(flag){read(part)}else{read(part)} }
        read(part)
    }
    consume(root)
}
fun main(): Unit { run(true); run(false) }
"#;
    for (reverse, variant) in [
        (false, "exact"),
        (true, "exact"),
        (false, "early-move"),
        (true, "early-move"),
        (false, "wrong-first-observer"),
        (false, "first-break"),
        (true, "first-break"),
        (false, "wrong-first-continue"),
        (false, "second-continue"),
        (true, "second-continue"),
        (false, "both-jumps"),
        (true, "both-jumps"),
        (false, "wrong-second-break"),
    ] {
        const CONTINUING_OBSERVER: &str = "if(flag){read(part);continue}else{read(part)}";
        let both_jumps = variant == "both-jumps";
        let second_continue = matches!(variant, "second-continue" | "both-jumps");
        let second_break = variant == "wrong-second-break";
        let app = if variant == "early-move" {
            app.replace(
                "        for (second",
                "        consume(root)\n        for (second",
            )
            .replace("\n    consume(root)\n", "\n")
        } else if variant == "wrong-first-observer" {
            app.replace("readItem(first)", "read(part)")
        } else if matches!(variant, "first-break" | "both-jumps") {
            app.replace(
                "readItem(first) }",
                "readItem(first); if (flag) { break } }",
            )
        } else if variant == "wrong-first-continue" {
            app.replace(
                "readItem(first) }",
                "readItem(first); if (flag) { continue } }",
            )
        } else {
            app.to_owned()
        };
        let second_control = if second_continue {
            CONTINUING_OBSERVER
        } else if second_break {
            "if(flag){read(part);break}else{read(part)}"
        } else {
            BRANCH
        };
        let mut app = app.replace(BRANCH, second_control);
        if both_jumps {
            // Separate parameters make the first provider's exit and the
            // second provider's latch independently observable in four runs.
            app = app.replace("run(flag: Boolean)", "run(stopFirst: Boolean, flag: Boolean)")
                .replace("if (flag) { break }", "if (stopFirst) { break }")
                .replace("run(true); run(false)",
                    r#"println("tt"); run(true, true); println("tf"); run(true, false); println("ft"); run(false, true); println("ff"); run(false, false)"#);
        }
        let provider = include_str!("../../../../lang-std/koven/algorithms/ranges.ko");
        let mut sources = SourceMap::new();
        let (app_id, parsed_app) = parsed(&mut sources, "main.ko", &app);
        let (std_id, std) = parsed(&mut sources, "ranges.ko", provider);
        let mut inputs = [
            SourceUnitInput::new("std", "koven/algorithms/ranges.ko", std_id, &std),
            SourceUnitInput::new("app", "app/main.ko", app_id, &parsed_app),
        ];
        if reverse {
            inputs.reverse();
        }
        let (environment, mut types) = standard_environments();
        types.authorize_range_source(&sources, std_id).unwrap();
        types
            .authorize_range_extension_source(&sources, std_id)
            .unwrap();
        let index = index_compilation_unit(&sources, &inputs).unwrap();
        let unit = index
            .source_units()
            .iter()
            .find(|u| u.source_id() == app_id)
            .unwrap()
            .id();
        let names = resolve_compilation_unit_names(&sources, &inputs, &index, &environment)
            .unwrap()
            .validate()
            .unwrap();
        let raw = check_compilation_unit_types(&sources, &inputs, &names, &types).unwrap();
        complete_compilation_unit_types(&sources, &inputs, &names, &types, &raw).unwrap();
        let typed = raw.validate().unwrap();
        let raw =
            check_compilation_unit_ownership(&sources, &inputs, &names, &types, &typed).unwrap();
        if variant == "early-move" {
            assert!(
                raw.diagnostics()
                    .iter()
                    .any(|diagnostic| diagnostic.code().to_string() == "L0135"
                        && sources.slice(diagnostic.primary_span()) == Ok("root")),
                "{:?}",
                raw.diagnostics()
            );
            assert!(raw.validate().is_err());
            continue;
        }
        let owned = raw.validate().expect("lexically live for both iterations");
        let owned_facts = owned.ownership();
        let [binding] = owned_facts.borrow_results().bindings() else {
            panic!("one real named descriptor");
        };
        let UnitLoanTarget::Place(backing) = binding.origin() else {
            panic!("one original List");
        };
        let ast = parsed_app.ast();
        let mut loops = ast
            .statements()
            .iter()
            .filter_map(|(id, row)| {
                let Statement::For { source, body, .. } = row.payload() else {
                    return None;
                };
                Some((
                    row.span().start(),
                    UnitStatementId::new(unit, id),
                    UnitExpressionId::new(unit, *source),
                    UnitStatementId::new(unit, *body),
                ))
            })
            .collect::<Vec<_>>();
        loops.sort_by_key(|row| row.0);
        let [first, second] = loops.as_slice() else {
            panic!("the two authored providers");
        };
        assert_ne!(
            first.2, second.2,
            "distinct source reads of the same binding"
        );
        assert_eq!(
            owned_facts
                .iterations()
                .iter()
                .filter(|plan| plan.descriptor().statement().source_unit() == unit)
                .count(),
            2
        );
        for &(_, stmt, source, body) in [first, second] {
            let plan = owned_facts.iteration(stmt).expect("source-qualified plan");
            assert_eq!(plan.descriptor().provider(), IterationProvider::RangeView);
            assert_eq!(plan.descriptor().source(), source);
            assert_eq!(plan.source_access(), UnitIterationSourceAccess::Shared);
            assert!(matches!(plan.source(), Some(UnitLoanTarget::Place(place))
                if place.is_root() && place.root() == binding.binding()));
            let [element] = plan.bindings() else {
                panic!("one acquired item");
            };
            use lang_frontend::ownership_checking::UnitIterationExitPlan;
            let suffix: &[UnitIterationExitPlan] = if (stmt == first.1
                && matches!(
                    variant,
                    "first-break" | "wrong-first-continue" | "both-jumps"
                ))
                || (stmt == second.1 && (second_continue || second_break))
            {
                let [early, suffix @ ..] = plan.exits() else {
                    panic!("actual qualified jump");
                };
                let breaks = (stmt == first.1 && variant != "wrong-first-continue")
                    || (stmt == second.1 && second_break);
                let keyword = if breaks { "break" } else { "continue" };
                let jump = ast
                    .expressions()
                    .iter()
                    .find_map(|(id, row)| {
                        (sources.slice(row.span()) == Ok(keyword))
                            .then_some(UnitExpressionId::new(unit, id))
                    })
                    .expect("authored qualified jump");
                let mut actions = vec![
                    Action::EndBinding {
                        statement: stmt,
                        symbol: element.symbol(),
                    },
                    Action::EndElement(stmt),
                ];
                if breaks {
                    assert_eq!(early.kind(), Exit::Break(jump));
                    actions.extend([Action::FinishProvider(stmt), Action::EndSource(stmt)]);
                } else {
                    assert_eq!(early.kind(), Exit::Continue(jump));
                }
                assert_eq!(early.point(), UnitDropPoint::ControlTransfer(jump));
                assert_eq!(early.actions(), actions);
                suffix
            } else {
                plan.exits()
            };
            let [backedge, exhausted] = suffix else {
                panic!("distinct normal exits");
            };
            assert_eq!(backedge.kind(), Exit::Fallthrough);
            assert_eq!(backedge.point(), UnitDropPoint::AfterStatement(body));
            assert_eq!(
                backedge.actions(),
                [
                    Action::EndBinding {
                        statement: stmt,
                        symbol: element.symbol()
                    },
                    Action::EndElement(stmt)
                ]
            );
            assert_eq!(exhausted.kind(), Exit::Exhaustion);
            assert_eq!(exhausted.point(), UnitDropPoint::LoopExit(stmt));
            assert_eq!(
                exhausted.actions(),
                [Action::FinishProvider(stmt), Action::EndSource(stmt)]
            );
        }
        let [end] = owned_facts.borrow_results().ends() else {
            panic!("the descriptor ends once");
        };
        assert_eq!(end.binding(), binding.binding());
        let UnitDropPoint::AfterStatement(scope) = end.point() else {
            panic!("actual lexical block");
        };
        let scope_span = ast.statements().get(scope.statement()).unwrap().span();
        let second_span = ast.statements().get(second.1.statement()).unwrap().span();
        assert!(scope_span.end() > second_span.end());
        let moves: Vec<_> = owned_facts
            .value_deliveries()
            .iter()
            .filter(|row| row.kind() == UnitValueDeliveryKind::Move && row.place() == Some(backing))
            .collect();
        let [moved] = moves.as_slice() else {
            panic!("only the actual outside owner move");
        };
        assert!(moved.span().start() > scope_span.end());
        let view =
            owned_compilation_unit_view(&sources, &inputs, &names, &types, &typed, &owned).unwrap();
        let entry = declaration(&names, "app", "main");
        let control = ast
            .expressions()
            .iter()
            .find_map(|(_, row)| {
                (matches!(row.payload(), Expression::If { .. })
                    && sources.slice(row.span()) == Ok(second_control))
                .then_some(row.span())
            })
            .expect("exact second-loop If");
        let lowered = crate::ssa::unit_lower::lower_owned_unit_with_entry(&view, entry);
        if variant == "wrong-first-observer" {
            let Err(error) = lowered else {
                panic!("a first provider reading the descriptor has no scalar-element proof");
            };
            assert_eq!(error.kind, crate::ssa::LoweringErrorKind::UnsupportedNode);
            assert_eq!(error.span, Some(control));
            continue;
        }
        if variant == "wrong-first-continue" {
            let Err(error) = lowered else {
                panic!("first Continue has no closed-provider authority");
            };
            assert_eq!(error.kind, crate::ssa::LoweringErrorKind::UnsupportedNode);
            assert_eq!(
                error.span.and_then(|span| sources.slice(span).ok()),
                Some("if (flag) { continue }")
            );
            continue;
        }
        if second_break {
            let Err(error) = lowered else {
                panic!("a second Break cannot borrow the second Continue authority");
            };
            assert_eq!(error.kind, crate::ssa::LoweringErrorKind::UnsupportedNode);
            assert_eq!(error.span, Some(control));
            continue;
        }
        let (program, entry) =
            lowered.expect("ordinary proof with two distinct provider completions");
        crate::ssa::verify::verify_program(&program).unwrap();
        if second_continue {
            let jump = ast
                .expressions()
                .iter()
                .find_map(|(_, row)| {
                    (sources.slice(row.span()) == Ok("continue")).then_some(row.span())
                })
                .expect("actual second Continue");
            read_continue::assert_physical_edges(&program, entry, control, jump, Some(second_span));
        } else {
            assert_same_backedge(&program, entry, control);
        }
        let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        if both_jumps {
            assert_success(
                &run_counted_allocations_in_order(&llvm, &[0, 1, 2, 3]),
                concat!(
                    "tt\nfirst\nsecond\nsecond\nsecond\nowner\n",
                    "tf\nfirst\nsecond\nsecond\nsecond\nowner\n",
                    "ft\nfirst\nfirst\nsecond\nsecond\nsecond\nowner\n",
                    "ff\nfirst\nfirst\nsecond\nsecond\nsecond\nowner\n",
                )
                .as_bytes(),
            );
            continue;
        }
        assert_success(
            &run_counted_allocations_in_order(&llvm, &[0, 1]),
            if variant == "first-break" {
                b"first\nsecond\nsecond\nsecond\nowner\nfirst\nfirst\nsecond\nsecond\nsecond\nowner\n"
            } else {
                b"first\nfirst\nsecond\nsecond\nsecond\nowner\nfirst\nfirst\nsecond\nsecond\nsecond\nowner\n"
            },
        );
    }
}
