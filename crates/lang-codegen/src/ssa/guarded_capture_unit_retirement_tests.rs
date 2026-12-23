//! Same original sources, now through strict Unit's intentionally different behavior.
#[path = "guarded_capture_unit_retirement_tests/callable_slots.rs"]
mod callable_slots;
#[path = "guarded_capture_unit_retirement_tests/callback_prefix.rs"]
mod callback_prefix;
#[path = "guarded_capture_unit_retirement_tests/cb01_diagnostic.rs"]
mod cb01_diagnostic;
#[path = "guarded_capture_unit_retirement_tests/cb01_retained.rs"]
mod cb01_retained;
#[path = "guarded_capture_unit_retirement_tests/computed_callee.rs"]
mod computed_callee;
#[path = "guarded_capture_unit_retirement_tests/conditional_alias.rs"]
mod conditional_alias;
#[path = "guarded_capture_unit_retirement_tests/conditional_reselect.rs"]
mod conditional_reselect;
#[path = "guarded_capture_unit_retirement_tests/enclosing_list_loop.rs"]
mod enclosing_list_loop;
#[path = "guarded_capture_unit_retirement_tests/held_owner.rs"]
mod held_owner;
#[path = "guarded_capture_unit_retirement_tests/invariant_action.rs"]
mod invariant_action;
#[path = "guarded_capture_unit_retirement_tests/leaf_phi.rs"]
mod leaf_phi;
#[path = "guarded_capture_unit_retirement_tests/loop_origin.rs"]
mod loop_origin;
#[path = "guarded_capture_unit_retirement_tests/mixed_callable_sister.rs"]
mod mixed_callable_sister;
#[path = "guarded_capture_unit_retirement_tests/mutable_iteration.rs"]
mod mutable_iteration;
#[path = "guarded_capture_unit_retirement_tests/named_callable.rs"]
mod named_callable;
#[path = "guarded_capture_unit_retirement_tests/nested.rs"]
mod nested;
#[path = "guarded_capture_unit_retirement_tests/nested_opaque_adapter.rs"]
mod nested_opaque_adapter;
#[path = "guarded_capture_unit_retirement_tests/opaque_rhs_acceptance.rs"]
mod opaque_rhs_acceptance;
#[path = "guarded_capture_unit_retirement_tests/opaque_rhs_verifier_negative.rs"]
mod opaque_rhs_verifier_negative;
#[path = "guarded_capture_unit_retirement_tests/opaque_swap.rs"]
mod opaque_swap;

use crate::{
    native_tests::boxed_enum_tests::unit_source::UnitSource,
    ssa::model::{ClosureCaptureOperand, EntityId, Operation},
};
use lang_frontend::{
    diagnostic::{DiagnosticDetail, Severity},
    name_resolution::SymbolKind,
    ownership_checking::{ClosureCaptureEffect, ClosureCaptureMode, UnitDropPoint, UnitDropTarget},
};

#[test]
fn conditional_owned_capture_lowers_to_a_real_thunk_and_owned_cleanup() {
    let text = "fun run(flag: Boolean) { val text = \"x\"\nif (flag) { val action: move () -> Unit = move { println(text) }\nval used = action() } }";
    let unit = UnitSource::analyze("lowering.ko", text).expect("original strict Unit source");
    unit.assert_frontend_clean();
    let source = unit.parsed().source_id();
    assert_eq!(unit.sources().source_text(source), Ok(text));
    let [capture] = unit.ownership().captures() else {
        panic!("one actual closure capture");
    };
    assert_eq!(capture.mode(), ClosureCaptureMode::Owned);
    assert_eq!(capture.effect(), ClosureCaptureEffect::Move);
    assert_eq!(capture.reference_span().source_id(), source);
    assert_eq!(
        (
            capture.reference_span().start(),
            capture.reference_span().end()
        ),
        (97, 101)
    );
    assert_eq!(unit.sources().slice(capture.reference_span()), Ok("text"));
    let drops = unit.ownership().drops();
    let [captured, callback_cleanup, untaken] = drops else {
        panic!("actual owned capture and branch-specific cleanup: {drops:?}");
    };
    assert_eq!(
        captured.target(),
        UnitDropTarget::Captured {
            closure: capture.lambda(),
            source: capture.source()
        }
    );
    assert_eq!(captured.value_origin(), capture.reference_span());
    assert_eq!(callback_cleanup.point(), captured.point());
    assert!(matches!(captured.point(), UnitDropPoint::CallReturn(_)));
    assert!(matches!(
        callback_cleanup.target(),
        UnitDropTarget::Named(_)
    ));
    let lang_frontend::ownership_checking::UnitClosureCaptureSource::Symbol(owner) =
        capture.source()
    else {
        panic!("actual source String binding");
    };
    assert_eq!(untaken.target(), UnitDropTarget::Named(owner));
    assert!(matches!(
        untaken.point(),
        UnitDropPoint::BranchExit { branch: 1, .. }
    ));
    assert_eq!(
        (untaken.value_origin().start(), untaken.value_origin().end()),
        (29, 33)
    );

    let declaration = unit.declaration("run", SymbolKind::Function);
    let ((program, entry), routes) = {
        let (output, routes) =
            crate::ssa::refine::observe_routing(|| unit.lower_entry(declaration));
        (
            output.expect("Unit supports the original conditional capture"),
            routes,
        )
    };
    crate::ssa::verify::verify_program(&program).unwrap();
    let module = program.module(entry.module()).unwrap();
    let function = module.function(entry).unwrap();
    assert!(routes.contains(&function.name));
    let formations: Vec<_> = function
        .instructions
        .iter()
        .filter(|i| matches!(i.operation, Operation::ClosureConstruct { .. }))
        .collect();
    let [formation] = formations.as_slice() else {
        panic!("one actual formation")
    };
    let Operation::ClosureConstruct {
        thunk, captures, ..
    } = &formation.operation
    else {
        unreachable!()
    };
    let [ClosureCaptureOperand::Owned(captured)] = captures.as_slice() else {
        panic!("moves one real source")
    };
    let [EntityId::Value(callback)] = formation.results.as_slice() else {
        panic!("owned closure result")
    };
    let thunk = module
        .function(*thunk)
        .expect("real emitted thunk identity");
    assert!(routes.contains(&thunk.name));
    assert!(
        thunk
            .instructions
            .iter()
            .any(|i| matches!(i.operation, Operation::PrintString { .. }))
    );
    let release: Vec<_> = function
        .instructions
        .iter()
        .filter(|i| matches!(i.operation, Operation::Drop { owner } if owner==*callback))
        .collect();
    let [release] = release.as_slice() else {
        panic!("formed owner released once")
    };
    assert_eq!(release.block, formation.block);
    assert!(release.id.index() > formation.id.index());
    assert!(!function.instructions.iter().any(
        |i| matches!(i.operation, Operation::Drop { owner } if owner==*captured)
            && i.block == formation.block
    ));
    crate::llvm::render_verified_program(&program).unwrap();
}

#[test]
fn loop_carried_capture_reports_both_source_lifetimes_before_lowering() {
    let text = "fun read(xs: List<Int>) {}\nfun run(flags: List<Boolean>) {
            var f: () -> Unit = {}
            var g: () -> Unit = {}
            for (_ in flags) {
                val xs = listOf(1)
                block { f = ({ read(xs) }) }
                block { g = ({ read(xs) }) }
                break
            }
            val first = f()
            val second = g()
        }";
    let Err(rejected) = UnitSource::analyze("lowering.ko", text) else {
        panic!("the original two escaping loan captures are rejected in Unit ownership");
    };
    use crate::native_tests::boxed_enum_tests::unit_source::SourceRejectionKind;
    assert!(matches!(rejected.kind, SourceRejectionKind::Diagnostics));
    assert_eq!(
        rejected.report.stages,
        [("parse", 0), ("names", 0), ("types", 0), ("ownership", 2)]
    );
    assert_eq!(rejected.report.diagnostics.len(), 2);
    for ((stage, diagnostic), offset) in rejected.report.diagnostics.iter().zip([231, 276]) {
        assert_eq!(*stage, "ownership");
        assert_eq!(diagnostic.severity(), Severity::Error);
        assert_eq!(diagnostic.code().to_string(), "L0135");
        assert_eq!(
            diagnostic.message(),
            "captured binding does not live as long as the closure that borrows it"
        );
        let span = diagnostic.primary_span();
        assert_eq!((span.start(), span.end()), (offset, offset + 2));
        assert_eq!(
            rejected.sources.source_name(span.source_id()),
            Ok("lowering.ko")
        );
        assert_eq!(rejected.sources.source_text(span.source_id()), Ok(text));
        assert_eq!(rejected.sources.slice(span), Ok("xs"));
        let [DiagnosticDetail::Label(binding)] = diagnostic.details() else {
            panic!("one exact source binding label");
        };
        assert_eq!(
            binding.message(),
            "declared in a scope that ends while the closure is still held outside it"
        );
        let label = binding.span();
        assert_eq!(label.source_id(), span.source_id());
        assert_eq!((label.start(), label.end()), (180, 182));
        assert_eq!(rejected.sources.slice(label), Ok("xs"));
    }
}

#[test]
fn guarded_owner_choice_remains_a_source_qualified_unit_lowering_boundary() {
    use crate::ssa::LoweringErrorKind;
    use lang_frontend::ownership_checking::UnitClosureCaptureSource;

    let text = "fun read(xs: List<Int>) {}\nfun run(own xs: List<Int>, own ys: List<Int>, flag: Boolean) { val f: () -> Unit = if (flag) ({ read(xs) }) else ({ read(ys) })\nval used = f() }";
    let unit = UnitSource::analyze("lowering.ko", text).expect("original strict Unit source");
    unit.assert_frontend_clean();
    let source = unit.parsed().source_id();
    assert_eq!(unit.sources().source_text(source), Ok(text));
    let captures = unit.ownership().captures();
    let [left, right] = captures else {
        panic!("two actual original branch captures");
    };
    assert_ne!(left.lambda(), right.lambda());
    assert_ne!(left.source(), right.source());
    for (fact, name) in [(left, "xs"), (right, "ys")] {
        assert_eq!(fact.mode(), ClosureCaptureMode::Shared);
        assert_eq!(fact.effect(), ClosureCaptureEffect::Borrow);
        let UnitClosureCaptureSource::Symbol(symbol) = fact.source() else {
            panic!("the real enclosing parameter, not an inferred temporary");
        };
        let context = &unit.names().names().source_units()[symbol.source_unit().index()];
        let declaration = context
            .resolution()
            .symbols()
            .get(symbol.symbol().index())
            .unwrap();
        assert_eq!(declaration.kind(), SymbolKind::ValueParameter);
        assert_eq!(declaration.name(), name);
        assert_eq!(fact.reference_span().source_id(), source);
        assert_eq!(unit.sources().slice(fact.reference_span()), Ok(name));
    }

    let entry = unit.declaration("run", SymbolKind::Function);
    let Err(error) = unit.lower_entry(entry) else {
        panic!("the exact guarded selector cannot publish a partial ordinary Unit program");
    };
    assert_eq!(error.kind, LoweringErrorKind::UnsupportedNode);
    let span = error.span.expect("source-qualified whole selector");
    assert_eq!(span.source_id(), source);
    assert_eq!((span.start(), span.end()), (110, 154));
    assert_eq!(
        unit.sources().slice(span),
        Ok("if (flag) ({ read(xs) }) else ({ read(ys) })")
    );
    // This checks the ordinary compiler boundary, not the Single-only SaveOwnerSnapshot encoding.
}

#[test]
fn shared_callback_releases_on_both_if_edges_before_owner_consume() {
    use crate::ssa::{model::TerminatorKind, render::render_program};
    let text = "fun read(xs: List<Int>) {}\nfun consume(own xs: List<Int>) {}\nfun run(own xs: List<Int>, flag: Boolean) { val f = { read(xs) }\nif (flag) { val ignored = f() }\nval consumed = consume(xs) }";
    let unit = UnitSource::analyze("shared-branch.ko", text).expect("valid ordinary source");
    unit.assert_frontend_clean();
    let (program, entry) = unit
        .lower_entry(unit.declaration("run", SymbolKind::Function))
        .expect("original ordinary Unit source lowers");
    crate::ssa::verify::verify_program(&program).unwrap();
    let module = program.module(entry.module()).unwrap();
    let function = module.function(entry).unwrap();
    let formations = function
        .instructions
        .iter()
        .filter(|i| matches!(i.operation, Operation::ClosureConstruct { .. }))
        .collect::<Vec<_>>();
    let [formation] = formations.as_slice() else {
        panic!("one shared closure");
    };
    let [EntityId::Value(callback)] = formation.results.as_slice() else {
        panic!("actual callback owner");
    };
    let branch = function.block(formation.block).unwrap();
    let TerminatorKind::Conditional {
        when_true,
        when_false,
        ..
    } = &branch.terminator.as_ref().unwrap().kind
    else {
        panic!(
            "both source edges start after formation: {}",
            render_program(&program)
        );
    };
    let mut successors = Vec::new();
    for (edge, invoke) in [(when_true, true), (when_false, false)] {
        let body = function.block(edge.target).unwrap();
        let value = edge
            .arguments
            .iter()
            .position(|id| *id == EntityId::Value(*callback))
            .map_or(EntityId::Value(*callback), |i| body.parameters[i]);
        let EntityId::Value(value) = value else {
            panic!("same closure owner");
        };
        let mut invoked = None;
        let mut released = None;
        for (position, id) in body.instructions.iter().enumerate() {
            match function.instructions[id.index()].operation {
                Operation::CallableInvoke { .. } | Operation::CallableInvokeView { .. } => {
                    assert!(invoked.replace(position).is_none());
                }
                Operation::Drop { owner } if owner == value => {
                    assert!(released.replace(position).is_none());
                }
                _ => {}
            }
        }
        let released =
            released.unwrap_or_else(|| panic!("one drop per edge: {}", render_program(&program)));
        assert_eq!(invoked.is_some(), invoke);
        assert!(invoked.is_none_or(|position| position < released));
        let TerminatorKind::Branch(next) = &body.terminator.as_ref().unwrap().kind else {
            panic!("both source edges must rejoin");
        };
        successors.push(next.target);
    }
    assert_eq!(successors[0], successors[1]);
    let join = function.block(successors[0]).unwrap();
    let consume = unit.declaration_span(unit.declaration("consume", SymbolKind::Function));
    assert!(join.instructions.iter().any(|id| {
        matches!(&function.instructions[id.index()].operation, Operation::DirectCall { callee, arguments, .. }
            if module.function(*callee).is_some_and(|f| f.origin == crate::ssa::model::Origin::Source(consume))
                && matches!(arguments.as_slice(), [EntityId::Value(_)]))
    }), "the source owner transfers only after both closure drops: {}", render_program(&program));
    crate::llvm::render_verified_program(&program).unwrap();
}

#[test]
fn capture_free_loop_reset_invokes_the_actual_selected_callable() {
    use crate::ssa::{
        unit_lower::lower_scalar_unit_with_entry,
        unit_lower_test_support::{analyze, parsed},
    };
    use lang_frontend::{
        name_resolution::SourceUnitInput, source::SourceMap, type_checking::standard_environments,
    };

    // The recursive counterpart now stops at the Unit ownership gate. This
    // neighbor still carries a valid callable through the ordinary backend.
    let text = "fun run(flags: List<Int>) { var f: move () -> Unit = move {}\nfor (_ in flags) { f = move {} }\nval used = f() }";
    let mut sources = SourceMap::new();
    let (source, parsed) = parsed(&mut sources, "iteration.ko", text);
    let (environment, types) = standard_environments();
    for input in [
        SourceUnitInput::new("root", "iteration.ko", source, &parsed),
        SourceUnitInput::memory_document(source, &parsed),
    ] {
        let inputs = [input];
        let (names, typed, owned) = analyze(&sources, &inputs, &environment, &types);
        let entry = names
            .names()
            .index()
            .declarations()
            .iter()
            .find(|decl| decl.name() == "run")
            .expect("entry")
            .id();
        let (program, entry) =
            lower_scalar_unit_with_entry(&sources, &inputs, &names, &types, &typed, &owned, entry)
                .expect("capture-free replacement must still lower");
        crate::ssa::verify::verify_program(&program).unwrap();
        let caller = program
            .module(entry.module())
            .unwrap()
            .function(entry)
            .unwrap();
        let calls = caller
            .instructions
            .iter()
            .filter(|instruction| matches!(instruction.operation, Operation::CallableInvoke { .. }))
            .collect::<Vec<_>>();
        let [call] = calls.as_slice() else {
            panic!("the source calls the loop result once")
        };
        assert_eq!(sources.slice(call.origin.span()), Ok("f()"));
        crate::llvm::render_verified_program(&program).unwrap();
    }
}

#[test]
fn moved_parameter_remains_the_backing_owner_of_the_shared_capture() {
    let text = "fun read(xs: List<Int>) {}\nfun run(own xs: List<Int>) {
            val ys = xs
            val f: () -> Unit = { read(ys) }
            val used = f()
        }";
    let unit = UnitSource::analyze("iteration.ko", text).expect("original Unit source");
    unit.assert_frontend_clean();
    let declaration = unit.declaration("run", SymbolKind::Function);
    let (program, entry) = unit
        .lower_entry(declaration)
        .expect("ordinary Unit lowering");
    let function = program
        .module(entry.module())
        .unwrap()
        .function(entry)
        .unwrap();
    let [EntityId::Value(parameter)] = function.blocks[0].parameters.as_slice() else {
        panic!("run takes one owned List parameter");
    };
    let operation_defining = |entity| {
        &function
            .instructions
            .iter()
            .find(|item| item.results == [entity])
            .expect("real SSA definition")
            .operation
    };
    let formations = function
        .instructions
        .iter()
        .filter(|item| matches!(item.operation, Operation::ClosureConstruct { .. }))
        .collect::<Vec<_>>();
    let [formation] = formations.as_slice() else {
        panic!("one shared environment");
    };
    let Operation::ClosureConstruct { captures, .. } = &formation.operation else {
        unreachable!()
    };
    let [ClosureCaptureOperand::Shared(capture)] = captures.as_slice() else {
        panic!("the environment borrows the binding");
    };
    let Operation::BorrowBegin { place, .. } = operation_defining(EntityId::Loan(*capture)) else {
        panic!("the capture must use a real loan");
    };
    assert!(matches!(
        operation_defining(EntityId::Place(*place)),
        Operation::RootPlace { owner } if owner == parameter
    ));
    let [EntityId::Value(environment)] = formation.results.as_slice() else {
        panic!("one environment owner");
    };
    let drop_at = |owner| {
        let drops = function.instructions.iter().filter(|item| {
            matches!(item.operation, Operation::Drop { owner: dropped } if dropped == owner)
        }).collect::<Vec<_>>();
        let [drop] = drops.as_slice() else {
            panic!("each actual owner must be dropped once");
        };
        assert_eq!(drop.block, formation.block);
        function
            .block(drop.block)
            .unwrap()
            .instructions
            .iter()
            .position(|id| *id == drop.id)
            .unwrap()
    };
    assert!(drop_at(*environment) < drop_at(*parameter));
    crate::ssa::verify::verify_program(&program).unwrap();
    crate::llvm::render_verified_program(&program).unwrap();
}

#[test]
fn pending_callback_keeps_capture_until_early_or_normal_environment_drop() {
    let source = "fun read(xs: List<Int>) {}\nfun invoke(f: () -> Unit, n: Int) { val used = f() }\nfun run(early: Boolean) { for (_ in listOf(0)) { val xs = listOf(1)\nval used = invoke(({ read(xs) }), if (early) return else 0) } }";

    assert_pending_callback_paths(source, "loop-capture-return.ko");
}

#[test]
fn direct_pending_callback_keeps_capture_without_a_provider() {
    let source = "fun read(xs: List<Int>) {}\nfun invoke(f: () -> Unit, n: Int) { val used = f() }\nfun run(early: Boolean) { val xs = listOf(1)\nval used = invoke(({ read(xs) }), if (early) return else 0) }";
    assert_pending_callback_paths(source, "direct-capture-return.ko");
}

fn assert_pending_callback_paths(text: &str, path: &str) {
    use crate::ssa::model::TerminatorKind;
    const READ: &str = "fun read(xs: List<Int>) {}";
    let unit = UnitSource::analyze(path, text).expect("strict Unit");
    let entry = unit.declaration("run", SymbolKind::Function);
    let (output, routes) = crate::ssa::refine::observe_routing(|| unit.lower_entry(entry));
    let (program, entry) =
        output.expect("ordinary source lowers, including both continuation edges");
    let module = program.module(entry.module()).unwrap();
    let function = module.function(entry).unwrap();
    assert!(routes.contains(&function.name));
    let find = |entity| {
        function
            .instructions
            .iter()
            .find(|instruction| instruction.results.contains(&entity))
            .unwrap()
    };
    let formation = function
        .instructions
        .iter()
        .find(|instruction| matches!(instruction.operation, Operation::ClosureConstruct { .. }))
        .unwrap();
    let Operation::ClosureConstruct { captures, .. } = &formation.operation else {
        unreachable!()
    };
    let [ClosureCaptureOperand::Shared(capture)] = captures.as_slice() else {
        panic!("the literal borrows its actual backing object");
    };
    let [environment] = formation.results.as_slice() else {
        panic!("one owner")
    };
    let Operation::BorrowBegin { place, .. } = find(EntityId::Loan(*capture)).operation else {
        panic!("a real backing-object loan");
    };
    let Operation::RootPlace { owner: source } = find(EntityId::Place(place)).operation else {
        panic!("capture refers to the original List owner");
    };
    let view = function
        .instructions
        .iter()
        .find(|instruction| matches!(instruction.operation, Operation::CallableViewOf { .. }))
        .unwrap();
    let Operation::CallableViewOf {
        source: argument_loan,
    } = view.operation
    else {
        unreachable!()
    };
    let [argument_view] = view.results.as_slice() else {
        panic!("one lent view")
    };
    let TerminatorKind::Conditional {
        when_true: early,
        when_false: normal,
        ..
    } = &function
        .block(formation.block)
        .unwrap()
        .terminator
        .as_ref()
        .unwrap()
        .kind
    else {
        panic!("the two argument continuations start after the callback is formed");
    };
    for (edge, calls) in [(early, false), (normal, true)] {
        let block = function.block(edge.target).unwrap();
        let at = |entity| {
            edge.arguments
                .iter()
                .position(|input| *input == entity)
                .map(|index| block.parameters[index])
        };
        let env = at(*environment).expect("same actual environment");
        let backing = at(EntityId::Value(source)).expect("same actual backing object");
        let view = at(*argument_view).expect("same lent view");
        let argument_loan = at(EntityId::Loan(argument_loan)).expect("same parent argument loan");
        let actions = block
            .instructions
            .iter()
            .map(|id| &function.instruction(*id).unwrap().operation)
            .collect::<Vec<_>>();
        let pos = |matches: &dyn Fn(&Operation) -> bool| {
            let positions = actions
                .iter()
                .enumerate()
                .filter(|(_, op)| matches(op))
                .map(|(index, _)| index)
                .collect::<Vec<_>>();
            let [position] = positions.as_slice() else {
                panic!("one action: {actions:?}")
            };
            *position
        };
        let view_end =
            pos(&|op| matches!(op, Operation::BorrowEnd { loan } if EntityId::Loan(*loan) == view));
        let argument_end = pos(
            &|op| matches!(op, Operation::BorrowEnd { loan } if EntityId::Loan(*loan) == argument_loan),
        );
        let env_drop =
            pos(&|op| matches!(op, Operation::Drop { owner } if EntityId::Value(*owner) == env));
        let source_drop = pos(
            &|op| matches!(op, Operation::Drop { owner } if EntityId::Value(*owner) == backing),
        );
        assert!(view_end < argument_end && argument_end < env_drop && env_drop < source_drop);
        let dispatches = actions
            .iter()
            .enumerate()
            .filter_map(|(index, op)| {
                matches!(op, Operation::DirectCall { arguments, .. } if arguments.contains(&view))
                    .then_some(index)
            })
            .collect::<Vec<_>>();
        if calls {
            let [dispatch] = dispatches.as_slice() else {
                panic!("normal path calls exactly once")
            };
            assert!(*dispatch < view_end);
        } else {
            assert!(dispatches.is_empty(), "the abandoned call must not run");
        }
        let capture = at(EntityId::Loan(*capture)).unwrap_or(EntityId::Loan(*capture));
        assert!(actions.iter().all(|op| !matches!(op, Operation::BorrowEnd { loan } if EntityId::Loan(*loan) == capture)),
            "the environment Drop ends its capture, never a separate BorrowEnd");
    }
    crate::ssa::verify::verify_program(&program).unwrap();
    let native = text.replace(
        READ,
        "fun read(xs: List<Int>) { if (xs.size == 1) { println(\"callback\") } }",
    ) + "\nfun main(): Unit { run(true); println(\"after early\"); run(false); println(\"after normal\") }";
    let output = crate::native_tests::emit_link_and_run(path, &native, "main");
    crate::native_tests::boxed_enum_tests::assert_success(
        &output,
        b"after early\ncallback\nafter normal\n",
    );
}

const OWNED_POINTER_CAPTURE: &str = "fun entry(): Unit {
    val child: move () -> Unit = move { println(\"child\") }
    val parent: move () -> Unit = move { child() }
    val used = parent()
}";

#[test]
fn owned_pointer_capture_invokes_the_environment_slot() {
    use crate::ssa::model::EntityType;
    let text = OWNED_POINTER_CAPTURE;
    let unit = UnitSource::analyze("owned-pointer-capture.ko", text).unwrap();
    unit.assert_frontend_clean();
    let (program, entry) = unit
        .lower_entry(unit.declaration("entry", SymbolKind::Function))
        .expect("one immutable capture-free callable is stored and invoked by its parent");
    let module = program.module(entry.module()).unwrap();
    let entry_function = module.function(entry).unwrap();
    let formations = entry_function
        .instructions
        .iter()
        .filter_map(|item| match &item.operation {
            Operation::ClosureConstruct {
                thunk, captures, ..
            } => Some((*thunk, captures)),
            _ => None,
        })
        .collect::<Vec<_>>();
    let [(thunk, captures)] = formations.as_slice() else {
        panic!("only the parent has an environment");
    };
    let [ClosureCaptureOperand::Owned(pointer)] = captures.as_slice() else {
        panic!("the actual child pointer moves into one environment field");
    };
    assert!(entry_function.instructions.iter().any(|item| {
        matches!(item.operation, Operation::FunctionAddress { .. })
            && item.results == [EntityId::Value(*pointer)]
    }));
    let EntityType::Value(pointer_type) =
        entry_function.entity(EntityId::Value(*pointer)).unwrap().ty
    else {
        panic!("an owned function pointer");
    };
    let thunk = module.function(*thunk).unwrap();
    let project = thunk
        .instructions
        .iter()
        .find(|item| matches!(item.operation, Operation::SharedFieldLoan { field: 0, .. }))
        .unwrap();
    let [EntityId::Loan(storage)] = project.results.as_slice() else {
        panic!("borrow of the actual environment slot");
    };
    assert!(matches!(
        thunk.entity(EntityId::Loan(*storage)).unwrap().ty,
        EntityType::Loan { target, .. } if target == pointer_type
    ));
    let opened = thunk.instructions.iter().find(|item| {
        matches!(item.operation, Operation::CallableViewOf { source } if source == *storage)
    }).unwrap();
    let [EntityId::Loan(view)] = opened.results.as_slice() else {
        panic!("separate view of the stored pointer");
    };
    assert!(thunk.instructions.iter().any(|item| {
        matches!(&item.operation, Operation::CallableInvokeView { view: used, arguments } if used == view && arguments.is_empty())
    }));
    crate::ssa::verify::verify_program(&program).unwrap();
    assert!(
        module
            .functions
            .iter()
            .flat_map(|function| &function.instructions)
            .all(|item| { !matches!(item.operation, Operation::HeapAllocate { .. }) }),
        "a concrete environment needs no heap allocation"
    );
    let output = crate::native_tests::emit_link_and_run("owned-pointer-capture.ko", text, "entry");
    crate::native_tests::boxed_enum_tests::assert_success(&output, b"child\n");
}

#[test]
fn owned_pointer_capture_does_not_guess_storage_from_the_function_type() {
    for (case, text) in [
        (
            "mutable pointer slot",
            OWNED_POINTER_CAPTURE.replace("val child:", "var child:"),
        ),
        (
            "child has an environment",
            OWNED_POINTER_CAPTURE.replace(
                "    val child: move () -> Unit = move { println(\"child\") }",
                "    val text = \"child\"\n    val child: move () -> Unit = move { println(text) }",
            ),
        ),
    ] {
        let unit = UnitSource::analyze("owned-pointer-boundary.ko", &text).unwrap();
        unit.assert_frontend_clean();
        let error = unit
            .lower_entry(unit.declaration("entry", SymbolKind::Function))
            .err()
            .expect(case);
        assert_eq!(
            error.kind,
            crate::ssa::LoweringErrorKind::UnsupportedNode,
            "{case}"
        );
        assert_eq!(
            error.span.and_then(|span| unit.sources().slice(span).ok()),
            Some("child"),
            "{case}: the parent must not treat a mutable or non-pointer capture as thin"
        );
    }
}

#[test]
fn unit_owned_captures_keep_both_versions_of_a_replaced_source() {
    use crate::ssa::model::Origin;
    use lang_frontend::ownership_checking::UnitClosureCaptureSource;

    // This is the original Single owner-identity acceptance source.
    let text = "fun read(xs: List<Int>) {}\nfun run() {
            var xs = listOf(1)
            val f: move () -> Unit = move { read(xs) }
            xs = listOf(2)
            val g: move () -> Unit = move { read(xs) }
            val first = f()
            val second = g()
        }";
    let unit = UnitSource::analyze("lowering.ko", text).unwrap();
    unit.assert_frontend_clean();
    let [first, second] = unit.ownership().captures() else {
        panic!("exactly two real capture formations");
    };
    assert_eq!(first.source(), second.source());
    assert!(matches!(
        first.source(),
        UnitClosureCaptureSource::Symbol(_)
    ));
    assert_ne!(first.lambda(), second.lambda());
    for (capture, expected_call) in [(first, "f()"), (second, "g()")] {
        assert_eq!(capture.mode(), ClosureCaptureMode::Owned);
        assert_eq!(capture.effect(), ClosureCaptureEffect::Move);
        assert_eq!(unit.sources().slice(capture.reference_span()), Ok("xs"));
        let target = UnitDropTarget::Captured {
            closure: capture.lambda(),
            source: capture.source(),
        };
        let drops = unit
            .ownership()
            .drops()
            .iter()
            .filter(|fact| fact.target() == target)
            .collect::<Vec<_>>();
        let [drop] = drops.as_slice() else {
            panic!("exactly one cleanup per captured owner");
        };
        let UnitDropPoint::CallReturn(call) = drop.point() else {
            panic!("the capture is released after its call");
        };
        let node = unit
            .parsed()
            .ast()
            .expressions()
            .get(call.expression())
            .unwrap();
        assert_eq!(unit.sources().slice(node.span()), Ok(expected_call));
    }

    let (program, entry) = unit
        .lower_entry(unit.declaration("run", SymbolKind::Function))
        .expect("ordinary Unit must lower both source versions");
    crate::ssa::verify::verify_program(&program).unwrap();
    crate::llvm::render_verified_program(&program).unwrap();
    let run = program
        .module(entry.module())
        .unwrap()
        .function(entry)
        .unwrap();
    let captured_lists = run
        .instructions
        .iter()
        .filter_map(|instruction| match &instruction.operation {
            Operation::ClosureConstruct { captures, .. } => match captures.as_slice() {
                [ClosureCaptureOperand::Owned(value)] => Some(*value),
                _ => panic!("each closure owns exactly its evaluated list"),
            },
            _ => None,
        })
        .map(|value| {
            let definition = run
                .instructions
                .iter()
                .find(|instruction| instruction.results == [EntityId::Value(value)])
                .unwrap();
            assert!(matches!(
                definition.operation,
                Operation::ContainerConstruct { .. }
            ));
            let Origin::Source(span) = definition.origin else {
                panic!("stored value must come from the authenticated source");
            };
            unit.sources().slice(span).unwrap()
        })
        .collect::<Vec<_>>();
    assert_eq!(captured_lists, ["listOf(1)", "listOf(2)"]);
}

#[test]
fn unit_shared_capture_uses_the_owner_from_each_replacement_arm() {
    use lang_frontend::ownership_checking::UnitClosureCaptureSource;

    let text = "fun read(xs: List<Int>) {}\nfun run(flag: Boolean) {
            var xs = listOf(1)
            if (flag) { xs = listOf(2) } else { xs = listOf(3) }
            val f: () -> Unit = { read(xs) }
            val used = f()
        }";
    let unit = UnitSource::analyze("branch-capture.ko", text).unwrap();
    unit.assert_frontend_clean();
    let [capture] = unit.ownership().captures() else {
        panic!("the two owner paths join at a single shared capture");
    };
    let UnitClosureCaptureSource::Symbol(source) = capture.source() else {
        panic!("capture must borrow the actual replaced local");
    };
    assert_eq!(capture.mode(), ClosureCaptureMode::Shared);
    assert_eq!(unit.sources().slice(capture.reference_span()), Ok("xs"));
    let drops = unit
        .ownership()
        .drops()
        .iter()
        .filter(|fact| {
            fact.target() == UnitDropTarget::Named(source)
                && matches!(fact.point(), UnitDropPoint::CallReturn(_))
        })
        .collect::<Vec<_>>();
    assert!(
        !drops.is_empty(),
        "selected owner must remain alive until f() finishes"
    );
    for fact in drops {
        let UnitDropPoint::CallReturn(call) = fact.point() else {
            unreachable!();
        };
        let call = unit
            .parsed()
            .ast()
            .expressions()
            .get(call.expression())
            .unwrap();
        assert_eq!(unit.sources().slice(call.span()), Ok("f()"));
    }

    let (program, _) = unit
        .lower_entry(unit.declaration("run", SymbolKind::Function))
        .expect("lower the original branch replacement source");
    crate::ssa::verify::verify_program(&program).unwrap();
    crate::llvm::render_verified_program(&program).unwrap();

    // Preserve the two original branch shapes, changing only their lengths
    // and observing which backing owner the closure actually reads.
    let visible = text
        .replace("listOf(2)", "listOf(2, 2)")
        .replace("listOf(3)", "listOf(3, 3, 3)")
        .replace(
            "fun read(xs: List<Int>) {}",
            "fun read(xs: List<Int>) { if (xs.size == 2) { println(\"left\") } else { if (xs.size == 3) { println(\"right\") } else { println(\"initial\") } } }",
        );
    let executable = format!("{visible}\nfun entry(): Unit {{ run(true); run(false) }}");
    let llvm =
        crate::native_tests::boxed_enum_tests::lower_to_llvm("branch-capture.ko", &executable);
    // In each run the initial allocation is released by the replacement;
    // the selected allocation survives the closure call and is released once.
    let output = crate::native_tests::boxed_enum_tests::run_counted_allocations_in_order(
        &llvm,
        &[0, 1, 2, 3],
    );
    crate::native_tests::boxed_enum_tests::assert_success(&output, b"left\nright\n");
}

#[test]
fn unit_transferred_closure_keeps_the_owner_selected_at_formation() {
    const TEXT: &str = "fun read(xs: List<Int>) {}\nfun run(flag: Boolean) {
            var xs = listOf(0)
            if (flag) { xs = listOf(1) } else { xs = listOf(2) }
            val f: move () -> Unit = move { read(xs) }
            val g = f
            val used = g()
        }";
    let unit = UnitSource::analyze("transport-capture.ko", TEXT).unwrap();
    unit.assert_frontend_clean();
    let [capture] = unit.ownership().captures() else {
        panic!("both source paths form the same single capture");
    };
    assert_eq!(capture.mode(), ClosureCaptureMode::Owned);
    assert_eq!(capture.effect(), ClosureCaptureEffect::Move);
    assert_eq!(unit.sources().slice(capture.reference_span()), Ok("xs"));
    let target = UnitDropTarget::Captured {
        closure: capture.lambda(),
        source: capture.source(),
    };
    let drops = unit
        .ownership()
        .drops()
        .iter()
        .filter(|fact| fact.target() == target)
        .collect::<Vec<_>>();
    let [drop] = drops.as_slice() else {
        panic!("one cleanup after the moved environment is used: {drops:?}");
    };
    let UnitDropPoint::CallReturn(call) = drop.point() else {
        panic!("captured owner must survive formation and transfer");
    };
    let called = unit
        .parsed()
        .ast()
        .expressions()
        .get(call.expression())
        .unwrap();
    assert_eq!(unit.sources().slice(called.span()), Ok("g()"));

    let (program, entry) = unit
        .lower_entry(unit.declaration("run", SymbolKind::Function))
        .expect("lower the original owned-environment transfer in Unit");
    let run = program
        .module(entry.module())
        .unwrap()
        .function(entry)
        .unwrap();
    let formations = run
        .instructions
        .iter()
        .filter_map(|inst| match &inst.operation {
            Operation::ClosureConstruct { captures, .. } => Some(captures),
            _ => None,
        })
        .collect::<Vec<_>>();
    let [captures] = formations.as_slice() else {
        panic!("g must transfer the original environment, not construct another");
    };
    assert!(matches!(
        captures.as_slice(),
        [ClosureCaptureOperand::Owned(_)]
    ));
    crate::ssa::verify::verify_program(&program).unwrap();
    crate::llvm::render_verified_program(&program).unwrap();

    let visible = TEXT
        .replace("listOf(1)", "listOf(1, 1)")
        .replace("listOf(2)", "listOf(2, 2, 2)")
        .replace(
            "fun read(xs: List<Int>) {}",
            "fun read(xs: List<Int>) { if (xs.size == 2) { println(\"left\") } else { if (xs.size == 3) { println(\"right\") } else { println(\"initial\") } } }",
        );
    let executable = format!("{visible}\nfun entry(): Unit {{ run(true); run(false) }}");
    let llvm =
        crate::native_tests::boxed_enum_tests::lower_to_llvm("transport-capture.ko", &executable);
    let output = crate::native_tests::boxed_enum_tests::run_counted_allocations_in_order(
        &llvm,
        &[0, 1, 2, 3],
    );
    crate::native_tests::boxed_enum_tests::assert_success(&output, b"left\nright\n");
}

// Some Unit bodies now materialize the val-bound no-payload result. Keep the
// same ordered ownership/call witness, ignoring only a literal Unit value.
fn is_unit_literal(instruction: &crate::ssa::model::Instruction) -> bool {
    matches!(
        instruction.operation,
        Operation::Constant(crate::ssa::model::ScalarConstant::Unit)
    )
}
