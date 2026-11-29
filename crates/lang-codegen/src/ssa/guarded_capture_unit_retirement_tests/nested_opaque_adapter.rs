//! The final old witness, verified without modifying the actual worker or reader.
use super::{EntityId, Operation, SymbolKind, UnitSource};
use crate::ssa::model::{FunctionId, Program, ScopedOwningBody, TerminatorKind};

const CALLERS: &str = r#"
fun dispatch(flags: List<Boolean>): Unit {
    val s = "incoming".clone()
    val callback: move () -> Unit = move { println(s) }
    run(callback, flags)
}
fun main(): Unit {
    val empty = listOf<Boolean>()
    val known = listOf(true)
    val opaque = listOf(false)
    println("zero")
    dispatch(empty)
    println("true")
    dispatch(known)
    println("false")
    dispatch(opaque)
    println("done")
}"#;

fn analyze() -> UnitSource {
    let text = format!("{NESTED_OPAQUE_READ}\n{NESTED_OPAQUE_RUN}{CALLERS}");
    let unit = UnitSource::analyze("original-nested-opaque-break.ko", &text).unwrap();
    unit.assert_frontend_clean();
    unit
}

fn lower(unit: &UnitSource) -> (Program, FunctionId, FunctionId) {
    let main = unit.declaration("main", SymbolKind::Function);
    let (result, routes) = crate::ssa::refine::observe_routing(|| unit.lower_entry(main));
    let (program, entry) = result.expect("original nesting must use ordinary Unit lowering");
    crate::ssa::verify::verify_program(&program).unwrap();
    let module = program.module(entry.module()).unwrap();
    let [worker] = module
        .functions
        .iter()
        .filter(|f| f.name.contains(".run.d"))
        .collect::<Vec<_>>()[..]
    else {
        panic!("one ordinary unspecialized worker");
    };
    assert!(routes.contains(&worker.name), "{routes:?}");
    let worker = worker.id;
    (program, entry, worker)
}

const NESTED_OPAQUE_READ: &str = "fun read(xs: List<Int>) {}";
const NESTED_OPAQUE_RUN: &str = "fun run(own cb: move () -> Unit, flags: List<Boolean>) {
            var f: move () -> Unit = move {}
            for (flag in flags) {
                val xs = listOf(1)
                var g: move () -> Unit = cb
                if (flag) { g = move { read(xs) } }
                f = move { val used = g() }
                break
            }
            val used = f()
        }";

fn assert_frontend_facts(unit: &UnitSource) {
    use lang_frontend::{
        ownership_checking::{
            ClosureCaptureEffect, ClosureCaptureMode, UnitCallableOrigin, UnitClosureCaptureSource,
            UnitDropPoint, UnitIterationCleanupAction as Action, UnitIterationExitKind,
            UnitLoanTarget, UnitValueDeliveryKind,
        },
        parser::Expression,
        type_checking::{UnitCallTarget, UnitCallableTarget, UnitExpressionId},
    };
    let run = unit.declaration("run", SymbolKind::Function);
    let read = unit.declaration("read", SymbolKind::Function);
    assert_eq!(
        unit.sources().slice(unit.declaration_span(run)),
        Ok(NESTED_OPAQUE_RUN)
    );
    assert_eq!(
        unit.sources().slice(unit.declaration_span(read)),
        Ok(NESTED_OPAQUE_READ)
    );
    let [source] = unit.names().names().source_units() else {
        panic!("original single Unit");
    };
    let qualified = |id| UnitExpressionId::new(source.source_unit(), id);
    let signature = crate::ssa::unit_plan::unit_callable_signature(
        unit.types(),
        UnitCallableTarget::Declaration(run),
    )
    .unwrap();
    let [cb, flags] = signature.parameters() else {
        panic!("original formals");
    };
    let (cb_symbol, flags_symbol) = (cb.symbol().unwrap(), flags.symbol().unwrap());
    let expression = |spelling| {
        unit.parsed()
            .ast()
            .expressions()
            .iter()
            .find_map(|(id, node)| {
                (unit.sources().slice(node.span()) == Ok(spelling)).then_some(qualified(id))
            })
            .expect("the exact original expression")
    };
    let outer = expression("run(callback, flags)");
    let nested_call = expression("g()");
    let final_call = expression("f()");
    assert_eq!(
        unit.types().call(outer).unwrap().target(),
        UnitCallTarget::Declaration(run)
    );
    let owned = unit.ownership();
    assert!(
        owned.deferred().is_empty(),
        "ordinary Unit has no legacy replay deferral"
    );
    assert_eq!(owned.call_may_dispatch(outer), Some(true));
    for invoke in [nested_call, final_call] {
        assert_eq!(
            unit.types().call(invoke).unwrap().target(),
            UnitCallTarget::FunctionValue
        );
        assert_eq!(owned.call_may_dispatch(invoke), Some(true));
    }
    let outer_node = unit
        .parsed()
        .ast()
        .expressions()
        .get(outer.expression())
        .unwrap();
    let Expression::Call { arguments, .. } = outer_node.payload() else {
        unreachable!()
    };
    let [actual, _] = arguments.as_slice() else {
        panic!("one incoming owner with borrowed flags");
    };
    let [delivery] = owned
        .value_deliveries()
        .iter()
        .filter(|row| row.call() == outer && row.argument() == qualified(actual.value))
        .collect::<Vec<_>>()[..]
    else {
        panic!("one real ordinary incoming Move");
    };
    assert_eq!(delivery.kind(), UnitValueDeliveryKind::Move);
    assert_eq!(delivery.parameter_span(), Some(cb.span()));
    let caller_owner = delivery
        .place()
        .filter(|place| place.is_root())
        .unwrap()
        .root();
    let name = |symbol: lang_frontend::name_resolution::UnitSymbolId| {
        assert_eq!(symbol.source_unit(), source.source_unit());
        let declaration = source
            .resolution()
            .symbols()
            .iter()
            .find(|row| row.id() == symbol.symbol())
            .unwrap();
        unit.sources().slice(declaration.span()).unwrap()
    };
    assert_eq!(name(caller_owner), "callback");
    assert_eq!(
        owned
            .callable_origin(expression("cb"))
            .map(|row| row.origin()),
        Some(UnitCallableOrigin::Parameter(cb_symbol))
    );

    let thin = expression("move {}");
    let known = expression("move { read(xs) }");
    let wrapping = expression("move { val used = g() }");
    assert!(owned.captures_of(thin).next().is_none());
    for (formation, binder) in [(known, "xs"), (wrapping, "g")] {
        assert_eq!(
            owned.callable_origin(formation).map(|row| row.origin()),
            Some(UnitCallableOrigin::Lambda(formation))
        );
        let captures = owned.captures_of(formation).collect::<Vec<_>>();
        let [capture] = captures.as_slice() else {
            panic!("one actual owned source for {binder}");
        };
        let UnitClosureCaptureSource::Symbol(symbol) = capture.source() else {
            panic!("actual source binder");
        };
        assert_eq!(name(symbol), binder);
        assert_eq!(capture.mode(), ClosureCaptureMode::Owned);
        assert_eq!(capture.effect(), ClosureCaptureEffect::Move);
    }

    let [provider] = owned.iterations() else {
        panic!("one checked provider");
    };
    let statement = provider.descriptor().statement();
    assert!(
        matches!(provider.source(), Some(UnitLoanTarget::Place(place))
        if place.is_root() && place.root() == flags_symbol)
    );
    let jump = expression("break");
    let [break_edge, zero_edge] = provider.exits() else {
        panic!("actual break and separate exhaustion");
    };
    assert_eq!(break_edge.kind(), UnitIterationExitKind::Break(jump));
    assert_eq!(break_edge.point(), UnitDropPoint::ControlTransfer(jump));
    assert_eq!(zero_edge.kind(), UnitIterationExitKind::Exhaustion);
    assert_eq!(zero_edge.point(), UnitDropPoint::LoopExit(statement));
    for edge in [break_edge, zero_edge] {
        let actions = edge.actions();
        let end = |action: Action| {
            actions
                .iter()
                .position(|row| *row == action)
                .expect("same provider is completed and released on both edges")
        };
        assert!(end(Action::FinishProvider(statement)) < end(Action::EndSource(statement)));
    }
    assert!(
        !owned.drops().is_empty(),
        "do not confuse raw Unit facts with the legacy deferral"
    );
}

#[test]
fn original_nested_opaque_worker_preserves_qualified_ownership_and_actual_dispatch() {
    let unit = analyze();
    assert_frontend_facts(&unit);
    let (program, entry, worker) = lower(&unit);
    let module = program.module(entry.module()).unwrap();
    let worker = module.function(worker).unwrap();
    let [incoming @ EntityId::Value(_), EntityId::Loan(_)] = worker.blocks[0].parameters.as_slice()
    else {
        panic!("ordinary callback and borrowed flags");
    };
    let wraps = worker
        .instructions
        .iter()
        .filter(|i| matches!(i.operation, Operation::WrapScopedOwningCallable { .. }))
        .collect::<Vec<_>>();
    let [empty, nested] = wraps.as_slice() else {
        panic!("one thin and one nested formation, not an arbitrary layout");
    };
    assert!(matches!(
        empty.operation,
        Operation::WrapScopedOwningCallable {
            body: ScopedOwningBody::Empty { .. }
        }
    ));
    assert_eq!(unit.sources().slice(empty.origin.span()), Ok("move {}"));
    let Operation::WrapScopedOwningCallable {
        body: ScopedOwningBody::Capture { inner },
    } = nested.operation
    else {
        panic!("one actually wrapped inner descriptor");
    };
    assert_eq!(
        unit.sources().slice(nested.origin.span()),
        Ok("move { val used = g() }")
    );
    let inner = EntityId::Value(inner);
    assert_ne!(*incoming, inner);
    assert!(
        worker
            .block(nested.block)
            .unwrap()
            .parameters
            .contains(&inner),
        "cb or local descriptor through a real join column"
    );
    let [call] = worker
        .instructions
        .iter()
        .filter(|i| matches!(i.operation, Operation::CallableInvoke { .. }))
        .collect::<Vec<_>>()[..]
    else {
        panic!("one original f call");
    };
    assert_eq!(unit.sources().slice(call.origin.span()), Ok("f()"));
    let Operation::CallableInvoke { callable, .. } = call.operation else {
        unreachable!()
    };
    assert!(
        worker
            .block(call.block)
            .unwrap()
            .parameters
            .contains(&EntityId::Value(callable))
    );

    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    let function_ir = |name: &str| {
        let signature = format!("{name}(");
        llvm.split("\ndefine ")
            .find(|body| {
                body.lines()
                    .next()
                    .is_some_and(|line| line.contains(&signature))
            })
            .and_then(|body| body.split_once("\n}").map(|(body, _)| body))
            .unwrap_or_else(|| panic!("missing function {name}"))
    };
    let worker_ir = function_ir(&format!(".{}", worker.name));
    let final_dispose = worker_ir
        .rfind("call void %selected.dispose")
        .expect("selected f releases its actually selected backing");
    for field in ["%scoped.local.raw", "%scoped.nested.raw"] {
        let start = worker_ir
            .lines()
            .find(|line| {
                line.contains("@llvm.lifetime.start") && line.ends_with(&format!("ptr {field})"))
            })
            .expect("worker-specific lifetime start");
        let end = worker_ir
            .lines()
            .find(|line| {
                line.contains("@llvm.lifetime.end") && line.ends_with(&format!("ptr {field})"))
            })
            .expect("worker-specific lifetime end");
        assert!(worker_ir.find(start).unwrap() < final_dispose);
        assert!(final_dispose < worker_ir.find(end).unwrap());
    }
    for (name, slot) in [("invoke", 1), ("dispose", 2)] {
        let witness = function_ir(&format!("@scoped.nested.{name}"));
        assert!(witness.contains(&format!("%selected.child, {slot}")));
        assert!(
            witness.contains("notail call void %selected.child.action(ptr %selected.child.raw)")
        );
    }
    #[cfg(target_os = "macos")]
    {
        use crate::native_tests::boxed_enum_tests::{assert_success, run_counted_allocations};
        // Three incoming Strings, two nonempty flags Lists, and two List<Int>
        // owners from the loop. Counter tracks every identity, not just totals.
        let output = run_counted_allocations(&llvm, 7);
        assert_success(&output, b"zero\ntrue\nfalse\nincoming\ndone\n");
    }
}

#[test]
fn original_nested_opaque_verifier_rejects_permuting_the_real_flag_successors() {
    use crate::ssa::{
        model::PlaceAccess,
        verify::{
            VerifyErrorKind, VerifyLocation, scoped_owning_callable::verify_scopes,
            verify_dominance, verify_function_structure,
        },
    };
    let unit = analyze();
    let (mut program, entry, id) = lower(&unit);
    let module = program.module_mut(entry.module()).unwrap();
    let worker = module.function(id).unwrap();
    let [selection] = worker
        .blocks
        .iter()
        .filter(|block| {
            let Some(TerminatorKind::Conditional { condition, .. }) =
                block.terminator.as_ref().map(|t| &t.kind)
            else {
                return false;
            };
            block.instructions.iter().any(|id| {
                worker.instruction(*id).is_some_and(|i| {
                    i.results.as_slice() == [EntityId::Value(*condition)]
                        && matches!(
                            i.operation,
                            Operation::Read {
                                source: PlaceAccess::Loan(_)
                            }
                        )
                })
            })
        })
        .map(|block| block.id)
        .collect::<Vec<_>>()[..]
    else {
        panic!("the real selected Bool read");
    };
    let worker = module.function_mut(id).unwrap();
    let term = worker.blocks[selection.index()]
        .terminator
        .as_mut()
        .unwrap();
    let TerminatorKind::Conditional {
        when_true,
        when_false,
        ..
    } = &mut term.kind
    else {
        unreachable!()
    };
    std::mem::swap(when_true, when_false);
    let worker = module.function(id).unwrap();
    let mut structural = Vec::new();
    verify_function_structure(module, worker, &mut structural);
    verify_dominance(worker, &mut structural);
    assert!(
        structural.is_empty(),
        "typed CFG still well-formed: {structural:?}"
    );
    let mut scoped = Vec::new();
    verify_scopes(module, &mut scoped);
    let [error] = scoped.as_slice() else {
        panic!("one actual scope error: {scoped:?}");
    };
    assert_eq!(error.location, VerifyLocation::Function(id));
    assert_eq!(
        error.kind,
        VerifyErrorKind::OperationContract {
            reason: "scoped owning callable cannot escape its sealed pack or direct worker",
        }
    );
}
