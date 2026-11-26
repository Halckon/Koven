//! Native testing uses the actual Unit builder on a source-derived entry harness.
use crate::{
    native_tests::{TestDirectory, boxed_enum_tests::unit_source::UnitSource},
    ssa::model::{
        BlockId, ClosureCaptureOperand, Edge, EntityId, Function, Operation, TerminatorKind,
    },
};
use lang_frontend::name_resolution::SymbolKind;

const ORIGINAL: &str =
    "fun read(xs: List<Int>) {}\nfun run(xs: List<List<Int>>, flags: List<Boolean>) {
            for (n in xs) {
                var f: () -> Unit = {}
                for (_ in flags) { f = ({ read(n) }) }
                val used = f()
            }
        }";
const ENTRY: &str = r#"
fun entry(): Unit {
    val rows = listOf(listOf(7), listOf(9))
    println("zero")
    run(rows, listOf<Boolean>())
    println("one")
    run(rows, listOf(true))
    println("three")
    run(rows, listOf(true, false, true))
    println("done")
}
"#;

#[test]
fn source_native_rebind_tracks_physical_steady_generations_and_distinct_donors() {
    let native_source = ORIGINAL.replace(
        "fun read(xs: List<Int>) {}",
        r#"fun read(xs: List<Int>) { if (xs[0] == 7) { println("seven") } else { println("nine") } }"#,
    ) + ENTRY;
    for rooted in [false, true] {
        let analyze = |text: &str| {
            if rooted {
                UnitSource::analyze_rooted("borrowed-nested-native.ko", text)
            } else {
                UnitSource::analyze("borrowed-nested-native.ko", text)
            }
            .unwrap()
        };
        let original = analyze(ORIGINAL);
        original.assert_frontend_clean();
        let (verified, run) = original
            .lower_entry(original.declaration("run", SymbolKind::Function))
            .unwrap_or_else(|e| panic!("rooted={rooted} original: {e:?}"));
        trace_steady_pair(
            verified
                .module(run.module())
                .unwrap()
                .function(run)
                .unwrap(),
        );
        crate::llvm::render_verified_program(&verified).unwrap();

        let unit = analyze(&native_source);
        unit.assert_frontend_clean();
        let (program, entry) = unit
            .lower_entry(unit.declaration("entry", SymbolKind::Function))
            .unwrap_or_else(|e| panic!("rooted={rooted} native: {e:?}"));
        let module = program.module(entry.module()).unwrap();
        let caller = module.function(entry).unwrap();
        let targets = caller
            .instructions
            .iter()
            .filter_map(|i| match &i.operation {
                Operation::DirectCall {
                    callee, arguments, ..
                } if arguments.len() == 2 => Some(*callee),
                _ => None,
            })
            .collect::<Vec<_>>();
        let [zero, one, many] = targets.as_slice() else {
            panic!("actual three entry calls: {targets:?}");
        };
        assert_eq!(zero, one);
        assert_eq!(one, many);
        trace_steady_pair(module.function(*zero).unwrap());

        let directory = TestDirectory::create();
        let object = directory.join("borrowed.o");
        let executable = directory.join("borrowed");
        crate::llvm::emit_verified_object(&program, unit.sources(), entry, &object).unwrap();
        let linked = std::process::Command::new(crate::test_support::clang())
            .arg(object)
            .arg("-o")
            .arg(&executable)
            .output()
            .unwrap();
        assert!(linked.status.success(), "rooted={rooted} {linked:?}");
        let native = std::process::Command::new(executable).output().unwrap();
        assert!(native.status.success(), "rooted={rooted} {native:?}");
        assert_eq!(
            native.stdout, b"zero\none\nseven\nnine\nthree\nseven\nnine\ndone\n",
            "rooted={rooted}"
        );
        assert!(native.stderr.is_empty());

        // This production route must not silently consume a second terminal.
        let twice = analyze(&ORIGINAL.replace("val used = f()", "val used = f(); val again = f()"));
        twice.assert_frontend_clean();
        assert!(
            twice
                .lower_entry(twice.declaration("run", SymbolKind::Function))
                .is_err()
        );
    }
}

fn trace_steady_pair(run: &Function) {
    let ops = |block: BlockId| {
        run.block(block)
            .unwrap()
            .instructions
            .iter()
            .map(|id| run.instruction(*id).unwrap())
            .collect::<Vec<_>>()
    };
    let term = |block| &run.block(block).unwrap().terminator.as_ref().unwrap().kind;
    let forward = |edge: &Edge, sent: EntityId| {
        let matches = edge
            .arguments
            .iter()
            .enumerate()
            .filter_map(|(index, arg)| (*arg == sent).then_some(index))
            .collect::<Vec<_>>();
        let [index] = matches.as_slice() else {
            panic!("linear entity must be handed across exactly once: {sent:?} {edge:?}");
        };
        run.block(edge.target).unwrap().parameters[*index]
    };
    let back = |block| {
        let TerminatorKind::Branch(edge) = term(block) else {
            panic!("actual provider backedge {block:?}");
        };
        edge
    };
    let as_val = |entity| match entity {
        EntityId::Value(id) => id,
        _ => panic!("actual owner"),
    };
    let as_loan = |entity| match entity {
        EntityId::Loan(id) => id,
        _ => panic!("actual loan"),
    };
    let formations = run
        .blocks
        .iter()
        .flat_map(|block| {
            ops(block.id)
                .into_iter()
                .enumerate()
                .filter_map(move |(index, inst)| match &inst.operation {
                    Operation::ClosureConstruct {
                        closure,
                        thunk,
                        captures,
                    } => Some((block.id, index, inst.results[0], *closure, *thunk, captures)),
                    _ => None,
                })
        })
        .collect::<Vec<_>>();
    let [left, right] = formations.as_slice() else {
        panic!("exact two source formation sites: {formations:?}");
    };
    assert_eq!((left.3, left.4), (right.3, right.4)); // same concrete type and original thunk
    let header = back(left.0).target;
    assert_eq!(back(right.0).target, header);
    let TerminatorKind::Conditional {
        when_true: body,
        when_false: exit,
        ..
    } = term(header)
    else {
        panic!("actual steady condition");
    };
    let (first, steady) = if body.target == left.0 {
        (right, left)
    } else {
        assert_eq!(body.target, right.0);
        (left, right)
    };
    let trace = |(block, index, environment, _, _, captures): &(
        BlockId,
        usize,
        EntityId,
        _,
        _,
        &Vec<ClosureCaptureOperand>,
    )| {
        let [ClosureCaptureOperand::Shared(child)] = captures.as_slice() else {
            panic!("actual borrowed n, not a copied or owned slot");
        };
        let body_ops = ops(*block);
        let donor = body_ops[..*index]
            .iter()
            .find_map(|inst| match inst.operation {
                Operation::SharedReborrow { source }
                    if inst.results == [EntityId::Loan(*child)] =>
                {
                    Some(source)
                }
                _ => None,
            })
            .expect("actual reborrow preparing this formation");
        let edge = back(*block);
        (
            forward(edge, *environment),
            forward(edge, EntityId::Loan(*child)),
            forward(edge, EntityId::Loan(donor)),
            donor,
        )
    };
    let first_pair = trace(first);
    let steady_pair = trace(steady);
    assert_eq!(
        (first_pair.0, first_pair.1, first_pair.2),
        (steady_pair.0, steady_pair.1, steady_pair.2)
    );
    assert_ne!(
        steady_pair.1, steady_pair.2,
        "child and stable parent are different slots"
    );
    let previous = as_val(forward(body, steady_pair.0));
    let previous_loan = as_loan(forward(body, steady_pair.1));
    assert_ne!(as_val(steady.2), previous);
    assert!(
        !steady
            .5
            .contains(&ClosureCaptureOperand::Shared(previous_loan))
    );
    assert_eq!(as_loan(forward(body, steady_pair.2)), steady_pair.3);
    let steady_ops = ops(steady.0);
    assert!(
        steady_ops[steady.1 + 1..]
            .iter()
            .any(|inst| inst.operation == Operation::Drop { owner: previous })
    );
    assert!(
        !steady_ops[..steady.1]
            .iter()
            .any(|inst| inst.operation == Operation::Drop { owner: previous })
    );
    assert!(!steady_ops.iter().any(|inst| matches!(inst.operation, Operation::BorrowEnd { loan } if loan == previous_loan || loan == steady_pair.3)));
    let final_owner = as_val(forward(exit, steady_pair.0));
    let final_loan = as_loan(forward(exit, steady_pair.1));
    let donor = as_loan(forward(exit, steady_pair.2));
    let exit_ops = ops(exit.target);
    let called = exit_ops
        .iter()
        .position(|inst| {
            matches!(inst.operation,
                Operation::CallableInvoke { callable, .. } if callable == final_owner
            )
        })
        .expect("same actual selected owner invokes after exhaustion");
    let retired = exit_ops
        .iter()
        .position(|inst| inst.operation == Operation::Drop { owner: final_owner })
        .unwrap();
    assert!(called < retired);
    assert!(
        !exit_ops[..=retired]
            .iter()
            .any(|inst| matches!(inst.operation,
                Operation::BorrowEnd { loan } if loan == donor || loan == final_loan
            ))
    );
}
