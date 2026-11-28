//! Exact ordinary finite-loop acceptance; no feature-only route.
use super::*;
use lang_frontend::{
    name_resolution::{index_compilation_unit, resolve_compilation_unit_names},
    ownership_checking::{check_compilation_unit_ownership, owned_compilation_unit_view},
    type_checking::{UnitItemId, check_compilation_unit_types, standard_environments},
};

mod native;
mod replacement_edges;

const ORIGINAL: &str = "fun read(xs: List<Int>) {}
fun run(own xs: List<Int>, own ys: List<Int>, flags: List<Boolean>) {
            var f: () -> Unit = {}
            for (flag in flags) { f = if (flag) ({ read(xs) }) else ({ read(ys) }) }
            val used = f()
        }";

#[test]
fn finite_checked_unit_reaches_actual_refine() {
    exact_route(ORIGINAL, |_, _, _| {});
}

fn exact_route(text: &str, mut check: impl FnMut(Program, FunctionId, bool)) {
    let mut failed = Vec::new();
    for rooted in [false, true] {
        let mut sources = SourceMap::new();
        let (id, parsed) =
            crate::ssa::unit_lower_test_support::parsed(&mut sources, "finite.ko", text);
        let inputs = [if rooted {
            SourceUnitInput::new("src", "finite.ko", id, &parsed)
        } else {
            SourceUnitInput::memory_document(id, &parsed)
        }];
        let (names_env, types) = standard_environments();
        let index = index_compilation_unit(&sources, &inputs).unwrap();
        let names = resolve_compilation_unit_names(&sources, &inputs, &index, &names_env)
            .unwrap()
            .validate()
            .unwrap();
        let typed = check_compilation_unit_types(&sources, &inputs, &names, &types)
            .unwrap()
            .validate()
            .unwrap();
        let ownership = check_compilation_unit_ownership(&sources, &inputs, &names, &types, &typed)
            .unwrap()
            .validate()
            .unwrap_or_else(|error| {
                panic!(
                    "ordinary selected loop rooted={rooted}: {:?}",
                    error.diagnostics()
                )
            });
        let foreign = check_compilation_unit_types(&sources, &inputs, &names, &types)
            .unwrap()
            .validate()
            .unwrap();
        assert!(
            owned_compilation_unit_view(&sources, &inputs, &names, &types, &foreign, &ownership)
                .is_err()
        );
        let view =
            owned_compilation_unit_view(&sources, &inputs, &names, &types, &typed, &ownership)
                .unwrap();
        let facts = view.ownership();
        let run = names
            .names()
            .index()
            .declarations()
            .iter()
            .find(|d| d.name() == "run")
            .unwrap();
        let item = UnitItemId::new(run.source_unit(), run.root());
        let sealed = facts
            .selected_owned_function(item)
            .expect("authenticated selected site");
        assert!(sealed.provider_template().unwrap().exits().is_empty());
        assert!(facts.iteration(sealed.provider()).is_none());
        let (body, _, _) = sealed.provider_binding();
        let points = [
            sealed.retire_first().point(),
            lang_frontend::ownership_checking::UnitDropPoint::AfterStatement(body),
            lang_frontend::ownership_checking::UnitDropPoint::LoopExit(sealed.provider()),
            lang_frontend::ownership_checking::UnitDropPoint::CallReturn(
                sealed.terminal_inputs().2,
            ),
        ];
        assert!(
            points
                .iter()
                .all(|point| facts.iteration_cleanup_at(*point).is_none())
        );
        assert!(
            facts
                .drops()
                .iter()
                .all(|row| !points.contains(&row.point()))
        );
        let result = crate::ssa::unit_lower::lower_owned_unit_with_entry(&view, run.id());
        match result {
            Ok((program, function)) => {
                crate::ssa::verify::verify_program(&program).unwrap();
                check(program, function, rooted);
            }
            Err(error) => failed.push((rooted, error)),
        }
    }
    assert!(
        failed.is_empty(),
        "finite actual lowering failures: {failed:?}"
    );
}

fn near_shapes_keep_frontend_refusal() {
    // Each moved/extra shape still has a real owned shared closure in the loop.
    // These are not just arbitrary typed failures; all reach ownership checking.
    for (shape, text) in [
        (
            "extra-terminal",
            ORIGINAL.replace(
                "val used = f()",
                "val used = f()
            val again = f()",
            ),
        ),
        (
            "arity",
            ORIGINAL.replace("flags: List<Boolean>", "flags: List<Boolean>, extra: Int"),
        ),
        (
            "extra-control",
            ORIGINAL.replace(
                "f = if (flag)",
                "if (flag) {}
                f = if (flag)",
            ),
        ),
        (
            "early-move",
            ORIGINAL.replace(
                "for (flag in flags)",
                "val parked = xs
            for (flag in flags)",
            ),
        ),
        (
            "swapped-origin",
            ORIGINAL.replace(
                "read(xs) }) else ({ read(ys)",
                "read(ys) }) else ({ read(xs)",
            ),
        ),
    ] {
        for rooted in [false, true] {
            let mut sources = SourceMap::new();
            let (id, parsed) =
                crate::ssa::unit_lower_test_support::parsed(&mut sources, "finite-near.ko", &text);
            let inputs = [if rooted {
                SourceUnitInput::new("src", "finite-near.ko", id, &parsed)
            } else {
                SourceUnitInput::memory_document(id, &parsed)
            }];
            let (names_env, types) = standard_environments();
            let index = index_compilation_unit(&sources, &inputs).unwrap();
            let names = resolve_compilation_unit_names(&sources, &inputs, &index, &names_env)
                .unwrap()
                .validate()
                .unwrap();
            let typed = check_compilation_unit_types(&sources, &inputs, &names, &types)
                .unwrap()
                .validate()
                .unwrap();
            let ownership =
                check_compilation_unit_ownership(&sources, &inputs, &names, &types, &typed)
                    .unwrap();
            let run = names
                .names()
                .index()
                .declarations()
                .iter()
                .find(|d| d.name() == "run")
                .unwrap();
            let item = UnitItemId::new(run.source_unit(), run.root());
            assert!(ownership.selected_owned_function(item).is_none());
            assert!(
                !ownership.diagnostics().is_empty(),
                "{shape} rooted={rooted}"
            );
            if shape != "early-move" {
                assert!(
                    ownership
                        .diagnostics()
                        .iter()
                        .any(|diagnostic| diagnostic.code().to_string() == "L0164"),
                    "{shape} rooted={rooted} {:?}",
                    ownership.diagnostics()
                );
            }
            assert!(ownership.validate().is_err(), "rooted={rooted} {text}");
        }
    }
}

#[test]
fn exact_original_finite_owned_loop_carries_selected_holder_to_exhaustion() {
    assert_eq!(ORIGINAL.len(), 253);
    exact_route(ORIGINAL, |program, run, _| {
        assert_selected_carrier(
            ORIGINAL,
            program.module(run.module()).unwrap().function(run).unwrap(),
        );
    });
}

#[test]
fn exact_legacy_conditional_fallthrough_keeps_the_selected_source_until_terminal() {
    const SOURCE: &str = "fun read(xs: List<Int>) {}
fun run(own xs: List<Int>, own ys: List<Int>, flags: List<Boolean>) { var f: () -> Unit = {}
for (flag in flags) { f = if (flag) ({ read(xs) }) else ({ read(ys) })
 }
val used = f() }";
    assert_eq!(SOURCE.len(), 210);
    exact_route(SOURCE, |program, run, _| {
        assert_selected_carrier(
            SOURCE,
            program.module(run.module()).unwrap().function(run).unwrap(),
        );
    });
}

fn assert_selected_carrier(source: &str, run: &crate::ssa::model::Function) {
    use crate::ssa::model::{
        ClosureCaptureOperand, Edge, EntityId, LoanKind, Operation, Origin, TerminatorKind,
    };

    let mut forms = [Vec::new(), Vec::new()];
    for form in &run.instructions {
        let Operation::ClosureConstruct { captures, .. } = &form.operation else {
            continue;
        };
        let Origin::Source(span) = form.origin else {
            panic!("selected callable lacks source identity");
        };
        let side = match &source[span.start()..span.end()] {
            "{ read(xs) }" => 0,
            "{ read(ys) }" => 1,
            syntax => panic!("unexpected callable formation: {syntax}"),
        };
        let [ClosureCaptureOperand::Shared(child)] = captures.as_slice() else {
            panic!("selected callable needs its exact shared child");
        };
        let [holder @ EntityId::Value(_)] = form.results.as_slice() else {
            panic!("selected callable needs a physical result");
        };
        assert!(run.instructions.iter().any(|begin| {
            begin.block == form.block
                && begin.results == [EntityId::Loan(*child)]
                && matches!(
                    begin.operation,
                    Operation::BorrowBegin {
                        kind: LoanKind::Shared,
                        ..
                    }
                )
        }));
        let branch = run.block(form.block).unwrap().terminator.as_ref().unwrap();
        let TerminatorKind::Branch(edge) = &branch.kind else {
            panic!("replacement must forward to a role header");
        };
        forms[side].push((edge, *holder, EntityId::Loan(*child)));
    }

    let mut physical = Vec::new();
    for same_origin in forms {
        let [(first, first_holder, first_child), _, _] = same_origin.as_slice() else {
            panic!("first delivery and both steady predecessors must form this capture");
        };
        let entry = |edge: &Edge, input| {
            edge.arguments
                .iter()
                .position(|actual| *actual == input)
                .expect("actual physical live-in must be forwarded, not reconstructed")
        };
        let holder_column = entry(first, *first_holder);
        let child_column = entry(first, *first_child);
        assert_ne!(holder_column, child_column);
        let header = run.block(first.target).unwrap();
        for (edge, holder, child) in &same_origin {
            assert_eq!(edge.target, header.id);
            assert_eq!(edge.arguments[holder_column], *holder);
            assert_eq!(edge.arguments[child_column], *child);
        }
        let TerminatorKind::Conditional {
            when_true,
            when_false,
            ..
        } = &header.terminator.as_ref().unwrap().kind
        else {
            panic!("the steady header must guard actual delivery versus exhaustion");
        };
        let carried_holder = header.parameters[holder_column];
        let carried_child = header.parameters[child_column];
        let exhausted = run.block(when_false.target).unwrap();
        let exhausted_holder = exhausted.parameters[entry(when_false, carried_holder)];
        let exhausted_child = exhausted.parameters[entry(when_false, carried_child)];
        let instructions: Vec<_> = exhausted
            .instructions
            .iter()
            .map(|id| &run.instruction(*id).unwrap().operation)
            .collect();
        let [
            Operation::BorrowEnd { loan: provider },
            Operation::Drop { owner: early },
            Operation::CallableInvoke {
                callable,
                arguments,
            },
            Operation::Drop { owner: retired },
            Operation::Drop { owner: late },
        ] = instructions.as_slice()
        else {
            panic!("exhaustion must not read a selector or recreate a holder: {instructions:?}");
        };
        assert!(arguments.is_empty());
        assert_ne!(early, late);
        assert_eq!(exhausted_holder, EntityId::Value(*callable));
        assert_eq!(retired, callable);
        assert_ne!(exhausted_child, EntityId::Loan(*provider));
        let provider_column = exhausted
            .parameters
            .iter()
            .position(|entity| *entity == EntityId::Loan(*provider))
            .expect("actual provider loan parameter at exhaustion");
        let delivery = run.block(when_true.target).unwrap();
        let delivery_provider =
            delivery.parameters[entry(when_true, when_false.arguments[provider_column])];
        assert!(delivery.instructions.iter().any(|id| {
            matches!(run.instruction(*id).unwrap().operation,
                Operation::ContainerElementPlace { owner, .. } if owner == delivery_provider)
        }));
        let TerminatorKind::Branch(join) = &exhausted.terminator.as_ref().unwrap().kind else {
            panic!("exhaustion may not select again");
        };
        assert!(join.arguments.is_empty());
        physical.push((
            header.id,
            exhausted.id,
            carried_holder,
            carried_child,
            exhausted_holder,
            exhausted_child,
            join.target,
        ));
    }
    let [x, y] = physical.as_slice() else {
        unreachable!()
    };
    assert_ne!(x.0, y.0);
    assert_ne!(x.1, y.1);
    assert_ne!(x.2, y.2);
    assert_ne!(x.3, y.3);
    assert_ne!(x.4, y.4);
    assert_ne!(x.5, y.5);
    assert_eq!(x.6, y.6);
}

#[test]
fn ordinary_exact_conditional_continue_application_keeps_backedge_roles_and_retires_roots() {
    use lang_frontend::ownership_checking::{UnitDropPoint, UnitIterationExitKind};
    use lang_frontend::type_checking::{UnitExpressionId, complete_compilation_unit_types};
    const SOURCE: &str = "fun read(xs: List<Int>) {}
fun run(own xs: List<Int>, own ys: List<Int>, flags: List<Boolean>) { var f: () -> Unit = {}
for (flag in flags) { f = if (flag) ({ read(xs) }) else ({ read(ys) })
continue }
val used = f() }";
    const MAIN: &str = "fun main(): Unit {
val none = listOf<Boolean>(); run(listOf(11), listOf(22), none)
val yes = listOf(false, true); run(listOf(33), listOf(44), yes)
val no = listOf(true, false); run(listOf(55), listOf(66), no) }";
    const BAD: &str = "package z
fun consume(own value: String): String = value
fun bad(value: String): Unit { val took = consume(value) }";
    assert_eq!(SOURCE.len(), 218);
    for (rooted, near, bad) in [
        (false, false, false),
        (true, false, false),
        (false, true, false),
        (true, false, true),
    ] {
        let text = format!("{SOURCE}\n{MAIN}");
        let text = if near {
            text.replace("continue }", "val extra = listOf(1); continue }")
        } else {
            text
        };
        let text = if rooted {
            format!("package a\n{text}")
        } else {
            text
        };
        let mut sources = SourceMap::new();
        let path = if rooted {
            "a/a.ko"
        } else {
            "finite-continue.ko"
        };
        let (id, parsed) = crate::ssa::unit_lower_test_support::parsed(&mut sources, path, &text);
        let other =
            bad.then(|| crate::ssa::unit_lower_test_support::parsed(&mut sources, "z/z.ko", BAD));
        let mut inputs = vec![if rooted {
            SourceUnitInput::new("src", path, id, &parsed)
        } else {
            SourceUnitInput::memory_document(id, &parsed)
        }];
        if let Some((id, parsed)) = &other {
            inputs.push(SourceUnitInput::new("src", "z/z.ko", *id, parsed));
        }
        let (names_env, types) = standard_environments();
        let index = index_compilation_unit(&sources, &inputs).unwrap();
        let names = resolve_compilation_unit_names(&sources, &inputs, &index, &names_env)
            .unwrap()
            .validate()
            .unwrap();
        let typed = check_compilation_unit_types(&sources, &inputs, &names, &types).unwrap();
        complete_compilation_unit_types(&sources, &inputs, &names, &types, &typed).unwrap();
        let typed = typed.validate().unwrap();
        let find = |name| {
            names
                .names()
                .index()
                .declarations()
                .iter()
                .find(|decl| decl.name() == name)
                .unwrap()
        };
        let run = find("run");
        let item = UnitItemId::new(run.source_unit(), run.root());
        let (jump_id, jump_node) = parsed
            .ast()
            .expressions()
            .iter()
            .find(|(_, node)| sources.slice(node.span()) == Ok("continue"))
            .unwrap();
        let jump = UnitExpressionId::new(run.source_unit(), jump_id);
        let checked =
            check_compilation_unit_ownership(&sources, &inputs, &names, &types, &typed).unwrap();
        if near || bad {
            assert!(
                checked
                    .diagnostics()
                    .iter()
                    .any(|row| row.code().to_string() == "L0164")
            );
            if bad {
                assert!(
                    checked
                        .diagnostics()
                        .iter()
                        .any(|row| row.code().to_string() == "L0133")
                );
            }
            assert!(checked.loans().is_empty() && checked.drops().is_empty());
            assert!(checked.selected_owned_function(item).is_none());
            assert!(checked.validate().is_err());
            continue;
        }
        let checked = checked.validate().unwrap_or_else(|why| {
            panic!(
                "ordinary checked Continue rooted={rooted}: {:?}",
                why.diagnostics()
            )
        });
        let view = owned_compilation_unit_view(&sources, &inputs, &names, &types, &typed, &checked)
            .unwrap();
        let receipt = view
            .ownership()
            .selected_owned_function(item)
            .expect("ordinary typed plan");
        assert_eq!(
            receipt.completed_edge(),
            (
                UnitIterationExitKind::Continue(jump),
                UnitDropPoint::ControlTransfer(jump)
            )
        );
        let (program, entry) =
            crate::ssa::unit_lower::lower_owned_unit_with_entry(&view, find("main").id())
                .unwrap_or_else(|why| panic!("ordinary Continue rooted={rooted}: {why:?}"));
        crate::ssa::verify::verify_program(&program).unwrap();
        let function = ordinary_continue_instance(&program, entry);
        assert_selected_carrier(&text, function);
        assert_continue_edge_origins(function, jump_node.span());
        super::conditional_break_intake::run_counted_native(&program, entry, rooted);
    }
}

fn ordinary_continue_instance(program: &Program, entry: FunctionId) -> &Function {
    use crate::ssa::model::Operation;
    let module = program.module(entry.module()).unwrap();
    let app = module.function(entry).unwrap();
    let calls = app
        .instructions
        .iter()
        .filter_map(|inst| match inst.operation {
            Operation::DirectCall { callee, .. } => Some(callee),
            _ => None,
        })
        .collect::<Vec<_>>();
    let [run, y_then_x, x_then_y] = calls.as_slice() else {
        panic!("three ordinary source main calls")
    };
    assert_eq!(run, y_then_x);
    assert_eq!(run, x_then_y);
    let function = module.function(*run).unwrap();
    let thunks = function
        .instructions
        .iter()
        .filter_map(|inst| match inst.operation {
            Operation::ClosureConstruct { thunk, .. } => Some(thunk),
            _ => None,
        })
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let [left, right] = thunks.as_slice() else {
        panic!("two actual normal thunk instances")
    };
    let readers = [left, right].map(|id| {
        let thunk = module.function(*id).unwrap();
        let targets = thunk
            .instructions
            .iter()
            .filter_map(|inst| match inst.operation {
                Operation::DirectCall { callee, .. } => Some(callee),
                _ => None,
            })
            .collect::<Vec<_>>();
        let [reader] = targets.as_slice() else {
            panic!("actual normal reader declaration")
        };
        *reader
    });
    assert_eq!(readers[0], readers[1]);
    assert_ne!(readers[0], *run);
    assert!(module.function(readers[0]).is_some());
    function
}

fn assert_continue_edge_origins(function: &Function, at: Span) {
    use crate::ssa::model::{
        BinaryOperator, ClosureCaptureOperand, EntityId, Operation, Origin, TerminatorKind,
    };
    let origin = Origin::Source(at);
    let mut actual = 0;
    for formation in &function.instructions {
        let Operation::ClosureConstruct { captures, .. } = &formation.operation else {
            continue;
        };
        let [ClosureCaptureOperand::Shared(child)] = captures.as_slice() else {
            panic!("actual Shared child")
        };
        let block = function.block(formation.block).unwrap();
        let terminator = block.terminator.as_ref().unwrap();
        assert_eq!(terminator.origin, origin);
        let TerminatorKind::Branch(edge) = &terminator.kind else {
            panic!("Continue must branch")
        };
        let [holder] = formation.results.as_slice() else {
            panic!("real holder")
        };
        assert!(
            edge.arguments.contains(holder) && edge.arguments.contains(&EntityId::Loan(*child))
        );
        let header = function.block(edge.target).unwrap();
        let TerminatorKind::Conditional { when_true, .. } =
            &header.terminator.as_ref().unwrap().kind
        else {
            panic!("receiving role actually guards next delivery")
        };
        let delivery = function.block(when_true.target).unwrap();
        let provider = delivery
            .instructions
            .iter()
            .find_map(|id| {
                let inst = function.instruction(*id).unwrap();
                match inst.operation {
                    Operation::ContainerElementPlace { owner, .. } => Some(owner),
                    _ => None,
                }
            })
            .expect("existing real provider delivers");
        let delivered_column = delivery
            .parameters
            .iter()
            .position(|entity| *entity == provider)
            .unwrap();
        let header_column = header
            .parameters
            .iter()
            .position(|entity| *entity == when_true.arguments[delivered_column])
            .unwrap();
        let carried_provider = edge.arguments[header_column];
        assert!(
            matches!(carried_provider, EntityId::Loan(_))
                && carried_provider != EntityId::Loan(*child)
        );
        let edge_ops = block
            .instructions
            .iter()
            .filter_map(|id| {
                let inst = function.instruction(*id).unwrap();
                (inst.origin == origin).then_some(inst)
            })
            .collect::<Vec<_>>();
        let [end, advance] = edge_ops.as_slice() else {
            panic!("Continue must only EndElement then advance the genuine cursor");
        };
        assert!(matches!(end.operation, Operation::BorrowEnd { loan }
            if EntityId::Loan(loan) != carried_provider && loan != *child
            && !edge.arguments.contains(&EntityId::Loan(loan))));
        assert!(matches!(
            advance.operation,
            Operation::Binary {
                operator: BinaryOperator::Add,
                ..
            }
        ));
        let [cursor] = advance.results.as_slice() else {
            panic!("real new cursor")
        };
        assert!(edge.arguments.contains(cursor));
        actual += 1;
    }
    assert_eq!(actual, 6, "two first and four steady exact Continue edges");
}
