//! Original complete owning RHS through the default Unit route.
use super::{ClosureCaptureOperand, EntityId, Operation, SymbolKind, UnitSource};
use crate::ssa::model::{BlockId, Edge, Function, FunctionId, PlaceAccess, TerminatorKind};

const READ: &str = "fun read(xs: List<Int>) {}";
const WORKER: &str = "fun run(own xs: List<Int>, own cb: move () -> Unit, flag: Boolean) { val f: move () -> Unit = if (flag) (move { read(xs) }) else cb
val used = f() }";
const CALLERS: &str = r#"
fun exercise(own xs: List<Int>, own text: String, flag: Boolean): Unit {
    val callback: move () -> Unit = move { println(text) }
    run(xs, callback, flag)
}
fun main(): Unit {
    exercise(listOf(9), "incoming".clone(), true)
    exercise(listOf(9), "incoming".clone(), false)
}"#;

fn verify_arm<'a>(
    worker: &'a Function,
    mut edge: &'a Edge,
    continuation: BlockId,
    joined: EntityId,
    list: EntityId,
    incoming: EntityId,
    is_true: bool,
) -> Option<FunctionId> {
    let [mut list, mut incoming, mut concrete, mut packed] =
        [Some(list), Some(incoming), None, None];
    let mut thunk = None;
    let mut seen = Vec::new();
    loop {
        assert!(!seen.contains(&edge.target), "acyclic RHS arm");
        seen.push(edge.target);
        let block = worker.block(edge.target).unwrap();
        for root in [&mut list, &mut incoming, &mut concrete, &mut packed] {
            if let Some(id) = *root {
                let mut matching = edge
                    .arguments
                    .iter()
                    .enumerate()
                    .filter_map(|(n, arg)| (*arg == id).then_some(n));
                *root = Some(matching.next().map_or(id, |n| block.parameters[n]));
                assert!(matching.next().is_none(), "no duplicate affine edge");
            }
        }
        for id in &block.instructions {
            let inst = worker.instruction(*id).unwrap();
            match &inst.operation {
                Operation::ClosureConstruct {
                    thunk: called,
                    captures,
                    ..
                } => {
                    assert!(is_true && thunk.is_none());
                    let Some(EntityId::Value(xs)) = list.take() else {
                        panic!("must move the original still-live List");
                    };
                    assert_eq!(captures.as_slice(), [ClosureCaptureOperand::Owned(xs)]);
                    let [payload @ EntityId::Value(_)] = inst.results.as_slice() else {
                        panic!("one concrete payload");
                    };
                    concrete = Some(*payload);
                    thunk = Some(*called);
                }
                Operation::PackScopedOwningCallable { payload } => {
                    assert!(is_true && packed.is_none());
                    assert_eq!(concrete.take(), Some(EntityId::Value(*payload)));
                    let [owner @ EntityId::Value(_)] = inst.results.as_slice() else {
                        panic!("one local carrier");
                    };
                    packed = Some(*owner);
                }
                Operation::Drop { owner } => {
                    let id = Some(EntityId::Value(*owner));
                    if is_true {
                        assert_eq!(incoming.take(), id, "only unused incoming cb is dropped");
                    } else {
                        assert_eq!(list.take(), id, "only unused original List is dropped");
                    }
                }
                Operation::CallableInvoke { callable, .. } => {
                    assert_eq!(block.id, continuation);
                    assert_eq!(EntityId::Value(*callable), joined);
                    assert!(list.is_none() && concrete.is_none());
                    assert_eq!(is_true, thunk.is_some());
                    if is_true {
                        assert!(incoming.is_none());
                        assert_eq!(packed, Some(joined));
                    } else {
                        assert!(packed.is_none());
                        assert_eq!(incoming, Some(joined));
                    }
                    return thunk;
                }
                _ => {}
            }
        }
        let TerminatorKind::Branch(next) = &block.terminator.as_ref().unwrap().kind else {
            panic!("both arms reach the same normal continuation");
        };
        edge = next;
    }
}

#[test]
fn ordinary_opaque_rhs_joins_only_the_selected_owned_callable() {
    let source = format!("{READ}\n{WORKER}{CALLERS}");
    let unit = UnitSource::analyze("original-opaque-rhs.ko", &source).unwrap();
    unit.assert_frontend_clean();
    for (name, text) in [("run", WORKER), ("read", READ)] {
        let f = unit.declaration(name, SymbolKind::Function);
        assert_eq!(unit.sources().slice(unit.declaration_span(f)), Ok(text));
    }
    let main = unit.declaration("main", SymbolKind::Function);
    let (lowered, routes) = crate::ssa::refine::observe_routing(|| unit.lower_entry(main));
    let (program, entry) = lowered.expect("ordinary Unit lowering");
    crate::ssa::verify::verify_program(&program).unwrap();
    let module = program.module(entry.module()).unwrap();
    let workers = module
        .functions
        .iter()
        .filter(|f| f.name.contains(".run.d"))
        .collect::<Vec<_>>();
    let [worker] = workers.as_slice() else {
        panic!("one unspecialized worker");
    };
    assert!(routes.contains(&worker.name), "{routes:?}");
    let [
        list @ EntityId::Value(_),
        incoming @ EntityId::Value(_),
        EntityId::Loan(flag),
    ] = worker.blocks[0].parameters.as_slice()
    else {
        panic!("original List, callback and Boolean");
    };
    let splits = worker
        .blocks
        .iter()
        .filter_map(|block| match &block.terminator.as_ref()?.kind {
            TerminatorKind::Conditional {
                condition,
                when_true,
                when_false,
            } => Some((condition, when_true, when_false)),
            _ => None,
        })
        .collect::<Vec<_>>();
    let [(condition, when_true, when_false)] = splits.as_slice() else {
        panic!("one runtime choice");
    };
    assert!(
        worker.instructions.iter().any(|i| {
            i.results.as_slice() == [EntityId::Value(**condition)]
                && i.operation
                    == Operation::Read {
                        source: PlaceAccess::Loan(*flag),
                    }
        }),
        "selection reads the actual shared Boolean formal"
    );
    assert_ne!(when_true.target, when_false.target);

    let calls = worker
        .instructions
        .iter()
        .filter(|i| matches!(i.operation, Operation::CallableInvoke { .. }))
        .collect::<Vec<_>>();
    let [call] = calls.as_slice() else {
        panic!("one common invocation");
    };
    let Operation::CallableInvoke { callable, .. } = call.operation else {
        unreachable!();
    };
    assert_eq!(unit.sources().slice(call.origin.span()), Ok("f()"));
    let selected = EntityId::Value(callable);
    let continuation = worker.block(call.block).unwrap();
    assert!(
        continuation.parameters.contains(&selected),
        "real selected carrier parameter"
    );
    assert_eq!(
        worker.entity(selected).unwrap().ty.semantic_type(),
        module.scoped_owning_callable_type().unwrap()
    );
    let position = continuation
        .instructions
        .iter()
        .position(|id| *id == call.id)
        .unwrap();
    let drops = worker
        .instructions
        .iter()
        .filter(|i| matches!(i.operation, Operation::Drop { owner } if owner == callable))
        .collect::<Vec<_>>();
    let [drop] = drops.as_slice() else {
        panic!("one selected release");
    };
    assert_eq!(drop.block, call.block);
    assert!(continuation.instructions[position + 1..].contains(&drop.id));

    assert!(
        verify_arm(
            worker, when_false, call.block, selected, *list, *incoming, false
        )
        .is_none()
    );
    let thunk = verify_arm(
        worker, when_true, call.block, selected, *list, *incoming, true,
    )
    .expect("selected true carrier has the actual List closure thunk");
    assert!(module.function(thunk).unwrap().instructions.iter().any(
        |inst| matches!(inst.operation, Operation::DirectCall { callee, .. }
            if module.function(callee).unwrap().name.contains(".read.d"))
    ));
    let caller = module
        .functions
        .iter()
        .find(|f| f.name.contains(".exercise.d"))
        .unwrap();
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    let ir_function = |name: &str| {
        let signature = format!(".{name}(");
        llvm.split("\ndefine ")
            .find(|body| {
                body.lines()
                    .next()
                    .is_some_and(|line| line.contains(&signature))
            })
            .and_then(|body| body.split_once("\n}").map(|(body, _)| body))
            .unwrap_or_else(|| panic!("missing function {name} in {llvm}"))
    };
    let assert_original_slot = |body: &str, prefix: &str| {
        let raw = body
            .lines()
            .find_map(|line| {
                let (name, _) = line.trim().split_once(" = alloca ")?;
                name.starts_with(prefix).then_some(name.to_owned())
            })
            .unwrap_or_else(|| panic!("missing own original alloca in {body}"));
        let matching_marker = |intrinsic: &str| {
            let [marker] = body
                .lines()
                .filter(|line| line.contains(&format!("@llvm.lifetime.{intrinsic}")))
                .collect::<Vec<_>>()[..]
            else {
                panic!("one lifetime {intrinsic} in {body}");
            };
            assert!(
                marker.trim_end().ends_with(&format!("ptr {raw})")),
                "{marker}"
            );
            body.find(marker).unwrap()
        };
        (matching_marker("start"), matching_marker("end"))
    };
    let worker_ir = ir_function(&worker.name);
    let (start, end) = assert_original_slot(worker_ir, "%scoped.local.raw");
    let dispose = worker_ir
        .rfind("call void %selected.dispose")
        .expect("common disposal");
    assert!(start < dispose && dispose < end);
    let caller_ir = ir_function(&caller.name);
    let (start, end) = assert_original_slot(caller_ir, "%scoped.raw");
    let call_line = caller_ir
        .lines()
        .find(|line| {
            line.contains("notail call void @") && line.contains(&format!(".{}(", worker.name))
        })
        .expect("synchronous worker call");
    let call = caller_ir.find(call_line).unwrap();
    assert!(start < call && call < end);
}

#[cfg(target_os = "macos")]
#[test]
fn ordinary_opaque_rhs_executes_both_selected_carriers_and_releases_their_inputs() {
    use crate::native_tests::boxed_enum_tests::{assert_success, run_counted_allocations};

    // Keep the original worker and empty reader byte-for-byte. Main labels
    // the calls; the first label must not be followed by the incoming thunk.
    let callers = CALLERS
        .replace(r#""incoming".clone()"#, r#""from-incoming".clone()"#)
        .replace(
            r#"    exercise(listOf(9), "from-incoming".clone(), true)"#,
            r#"    println("true"); exercise(listOf(9), "from-incoming".clone(), true)"#,
        )
        .replace(
            r#"    exercise(listOf(9), "from-incoming".clone(), false)"#,
            r#"    println("false"); exercise(listOf(9), "from-incoming".clone(), false)"#,
        );
    let source = format!("{READ}\n{WORKER}{callers}");
    let unit = UnitSource::analyze("visible-opaque-rhs.ko", &source).unwrap();
    unit.assert_frontend_clean();
    let run = unit.declaration("run", SymbolKind::Function);
    assert_eq!(unit.sources().slice(unit.declaration_span(run)), Ok(WORKER));
    let main = unit.declaration("main", SymbolKind::Function);
    let (program, entry) = unit.lower_entry(main).expect("ordinary Unit lowering");
    crate::ssa::verify::verify_program(&program).unwrap();
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    // Each execution has one nonempty List buffer and one cloned String;
    // the sealed carrier environments are stack-backed, not extra heap owners.
    let output = run_counted_allocations(&llvm, 4);
    assert_success(&output, b"true\nfalse\nfrom-incoming\n");
}
