//! Exact ordinary finite-loop acceptance; no feature-only route.
use super::*;
use lang_frontend::{
    name_resolution::{index_compilation_unit, resolve_compilation_unit_names},
    ownership_checking::{check_compilation_unit_ownership, owned_compilation_unit_view},
    type_checking::{UnitItemId, check_compilation_unit_types, standard_environments},
};

mod native;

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
