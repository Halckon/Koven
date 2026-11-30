//! Exact checked internal owned callback prefix with a later abrupt argument.
use super::*;
#[cfg(target_os = "macos")]
mod native;
use crate::ssa::model::{
    ClosureCaptureOperand, Edge, EntityId, Function, Operation, TerminatorKind,
};
use lang_frontend::{
    name_resolution::{index_compilation_unit, resolve_compilation_unit_names},
    ownership_checking::{check_compilation_unit_ownership, owned_compilation_unit_view},
    type_checking::{UnitExpressionId, check_compilation_unit_types, standard_environments},
};

const CORE: &str = r#"fun read(xs: List<Int>) {}
fun invoke(own f: move () -> Unit, n: Int) { val used = f() }
fun run(own xs: List<Int>, own ys: List<Int>, flag: Boolean, early: Boolean) { val used = invoke(if (flag) (move { read(xs) }) else (move { read(ys) }), if (early) return else 0) }"#;

#[test]
fn ordinary_pending_owned_prefix_transfers_the_exact_arm_or_drops_it_before_return() {
    let text = format!("{CORE}\nfun main() {{ run(listOf(11), listOf(22), true, false) }}");
    for rooted in [false, true] {
        check(&text, rooted, Mode::Exact);
        // Same callable Value signature without a checked abrupt prefix must
        // still hit the original global unsupported-callable boundary.
        check(
            &text.replace("if (early) return else 0", "0"),
            rooted,
            Mode::ValueWithoutProof,
        );
        check(
            &text.replace("own f: move", "f: move"),
            rooted,
            Mode::Borrow,
        );
    }
}

enum Mode {
    Exact,
    ValueWithoutProof,
    Borrow,
}

fn check(text: &str, rooted: bool, mode: Mode) {
    let admitted = matches!(mode, Mode::Exact);
    let mut sources = SourceMap::new();
    let id = sources.add_source("pending-owned.ko", text).unwrap();
    let parsed = lang_frontend::parser::parse_file(
        &sources,
        &lang_frontend::lexer::lex(&sources, id).unwrap(),
    )
    .unwrap();
    let inputs = [if rooted {
        SourceUnitInput::new("root", "pending-owned.ko", id, &parsed)
    } else {
        SourceUnitInput::memory_document(id, &parsed)
    }];
    let (env, environment) = standard_environments();
    let index = index_compilation_unit(&sources, &inputs).unwrap();
    let names = resolve_compilation_unit_names(&sources, &inputs, &index, &env)
        .unwrap()
        .validate()
        .unwrap();
    let typed = check_compilation_unit_types(&sources, &inputs, &names, &environment)
        .unwrap()
        .validate()
        .unwrap();
    let raw =
        check_compilation_unit_ownership(&sources, &inputs, &names, &environment, &typed).unwrap();
    let declaration = |label| {
        names
            .names()
            .index()
            .declarations()
            .iter()
            .find(|row| sources.slice(row.name_span()) == Ok(label))
            .unwrap()
    };
    let main = declaration("main");
    let run = declaration("run");
    let (call, _) = parsed
        .ast()
        .expressions()
        .iter()
        .find(|(_, node)| {
            sources
                .slice(node.span())
                .is_ok_and(|s| s.starts_with("invoke(if (flag)"))
        })
        .unwrap();
    let call = UnitExpressionId::new(run.source_unit(), call);
    assert_eq!(raw.pending_owned_callable_at(call).is_some(), admitted);
    if matches!(mode, Mode::Borrow) {
        return;
    }
    let ownership = raw.validate().unwrap();
    let view =
        owned_compilation_unit_view(&sources, &inputs, &names, &environment, &typed, &ownership)
            .unwrap();
    let lowered = crate::ssa::unit_lower::lower_owned_unit_with_entry(&view, main.id());
    if !admitted {
        assert!(matches!(
            lowered,
            Err(LoweringError {
                kind: LoweringErrorKind::UnsupportedNode,
                ..
            })
        ));
        return;
    }
    let (program, main) = lowered.unwrap_or_else(|err| panic!("ordinary rooted={rooted} {err:?}"));
    verify_program(&program).unwrap();
    crate::llvm::render_verified_program(&program).unwrap();
    let module = program.module(main.module()).unwrap();
    let main = module.function(main).unwrap();
    let [run_id] = main
        .instructions
        .iter()
        .filter_map(|op| match op.operation {
            Operation::DirectCall { callee, .. } => Some(callee),
            _ => None,
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one normal main call");
    };
    let run = module.function(run_id).unwrap();
    let entry = run.block(run.entry_block().unwrap()).unwrap();
    let operations = |block| {
        run.block(block)
            .unwrap()
            .instructions
            .iter()
            .map(|id| run.instruction(*id).unwrap())
            .collect::<Vec<_>>()
    };
    let roots = &entry.parameters[..2];
    let formations = run
        .instructions
        .iter()
        .filter(|row| matches!(row.operation, Operation::ClosureConstruct { .. }))
        .collect::<Vec<_>>();
    assert_eq!(formations.len(), 2);
    let mut targets = Vec::new();
    let mut closures = Vec::new();
    let mut deliveries = Vec::new();
    let TerminatorKind::Conditional {
        when_true: first,
        when_false: second,
        ..
    } = &entry.terminator.as_ref().unwrap().kind
    else {
        panic!("actual flag branch");
    };
    let arm_targets = [first.target, second.target];
    for (arm, source) in ["move { read(xs) }", "move { read(ys) }"]
        .into_iter()
        .enumerate()
    {
        let formation = formations
            .iter()
            .copied()
            .find(|row| sources.slice(row.origin.span()) == Ok(source))
            .unwrap();
        let Operation::ClosureConstruct {
            closure, captures, ..
        } = &formation.operation
        else {
            unreachable!()
        };
        let [ClosureCaptureOperand::Owned(backing)] = captures.as_slice() else {
            panic!("one actual owned closure capture");
        };
        assert!(lineage(run, EntityId::Value(*backing), roots[arm]));
        assert_eq!(formation.block, arm_targets[arm]);
        let [owner] = formation.results.as_slice() else {
            panic!("one concrete generated owner");
        };
        closures.push(*closure);
        let branch = run.block(formation.block).unwrap();
        let TerminatorKind::Conditional {
            when_true,
            when_false,
            ..
        } = &branch.terminator.as_ref().unwrap().kind
        else {
            panic!("later real early-argument guard");
        };
        let unselected = operations(formation.block).into_iter().filter(|row|
            matches!(row.operation, Operation::Drop { owner } if lineage(run, EntityId::Value(owner), roots[1-arm]))
        ).count();
        assert_eq!(unselected, 1);
        let early = operations(when_true.target);
        assert_eq!(
            early
                .iter()
                .filter(
                    |row| matches!(row.operation, Operation::Drop { owner: found }
            if lineage(run, EntityId::Value(found), *owner))
                )
                .count(),
            1
        );
        assert!(
            !early
                .iter()
                .any(|row| matches!(row.operation, Operation::DirectCall { .. }))
        );
        assert!(matches!(
            run.block(when_true.target)
                .unwrap()
                .terminator
                .as_ref()
                .unwrap()
                .kind,
            TerminatorKind::Return { .. }
        ));
        let normal = operations(when_false.target);
        let calls = normal
            .iter()
            .filter_map(|row| match &row.operation {
                Operation::DirectCall {
                    callee, arguments, ..
                } => Some((row.id, *callee, arguments)),
                _ => None,
            })
            .collect::<Vec<_>>();
        let [(delivery, target, args)] = calls.as_slice() else {
            panic!("one selected direct delivery");
        };
        assert_eq!(args.len(), 2);
        assert!(lineage(run, args[0], *owner));
        assert!(!normal.iter().any(
            |row| matches!(row.operation, Operation::Drop { owner: found }
            if lineage(run, EntityId::Value(found), *owner))
        ));
        targets.push(*target);
        deliveries.push(*delivery);
        let callee = module.function(*target).unwrap();
        let exact_entry = callee
            .block(callee.entry_block().unwrap())
            .unwrap()
            .parameters[0];
        assert_eq!(
            callee.entity(exact_entry).unwrap().ty,
            crate::ssa::model::EntityType::Value(*closure)
        );
        let events = callee
            .instructions
            .iter()
            .filter_map(|row| match row.operation {
                Operation::CallableInvoke { callable, .. }
                    if lineage(callee, EntityId::Value(callable), exact_entry) =>
                {
                    Some("invoke")
                }
                Operation::Drop { owner }
                    if lineage(callee, EntityId::Value(owner), exact_entry) =>
                {
                    Some("drop")
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(events, ["invoke", "drop"]);
    }
    assert_ne!(targets[0], targets[1]);
    assert_ne!(closures[0], closures[1]);
    // Mutate only the ordinary signature on one arm, without altering any
    // source, closure construction, or ownership edge.
    let mut wrong = program;
    let wrong_run = wrong
        .module_mut(run_id.module())
        .unwrap()
        .function_mut(run_id)
        .unwrap();
    let Operation::DirectCall { callee, .. } =
        &mut wrong_run.instructions[deliveries[0].index()].operation
    else {
        panic!("original exact delivery");
    };
    *callee = targets[1];
    assert!(
        verify_program(&wrong).is_err(),
        "opposite concrete callee cannot receive this arm"
    );
}

fn lineage(function: &Function, entity: EntityId, anchor: EntityId) -> bool {
    let edges = |term: &TerminatorKind| -> Vec<Edge> {
        match term {
            TerminatorKind::Branch(e) => vec![e.clone()],
            TerminatorKind::Conditional {
                when_true,
                when_false,
                ..
            } => vec![when_true.clone(), when_false.clone()],
            _ => vec![],
        }
    };
    let edges = function
        .blocks
        .iter()
        .flat_map(|block| edges(&block.terminator.as_ref().unwrap().kind))
        .collect::<Vec<_>>();
    let mut todo = vec![entity];
    let mut seen = Vec::new();
    while let Some(id) = todo.pop() {
        if id == anchor {
            return true;
        }
        if seen.contains(&id) {
            continue;
        }
        seen.push(id);
        for block in &function.blocks {
            if let Some(position) = block.parameters.iter().position(|p| *p == id) {
                todo.extend(
                    edges
                        .iter()
                        .filter(|edge| edge.target == block.id)
                        .filter_map(|edge| edge.arguments.get(position).copied()),
                );
            }
        }
    }
    false
}
