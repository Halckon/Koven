use super::{ORIGINAL, Operation, SymbolKind, UnitSource};
use crate::native_tests::boxed_enum_tests::{assert_success, run_counted_allocations_in_order};

#[test]
fn each_selected_alias_is_formed_once_for_ordinary_provider_and_terminal_call() {
    let source = ORIGINAL
        .replace("flag: Boolean)", "flag: Boolean, flags: List<Boolean>)")
        .replace(
            "val used = chosen()",
            "for (_ in flags) { val invoked = chosen() }\nval used = chosen()",
        );
    check_retained_provider(&source, true);
}

const ORIGINAL_INVARIANT: &str = "fun read(xs: List<Int>) {}\nfun run(own xs: List<Int>, own ys: List<Int>, flag: Boolean, flags: List<Boolean>) {
            var f: () -> Unit = if (flag) ({ read(xs) }) else ({ read(ys) })
            for (_ in flags) { val invoked = f() }
            val used = f()
        }";

#[test]
fn exact_original_invariant_callable_reuses_same_named_binding_through_provider() {
    check_retained_provider(ORIGINAL_INVARIANT, false);
}

fn check_retained_provider(source: &str, has_alias: bool) {
    let visible = source.replace(
        "fun read(xs: List<Int>) {}",
        "fun read(xs: List<Int>) { if (xs[0] == 7) { println(\"left\") } else { println(\"right\") } }",
    );
    let executable = format!(
        "{visible}\nfun entry(): Unit {{ run(listOf(7), listOf(9), true, listOf<Boolean>()); run(listOf(7), listOf(9), false, listOf(true)); run(listOf(7), listOf(9), true, listOf(true, false, true)) }}"
    );
    for rooted in [false, true] {
        let analyze = |text| {
            if rooted {
                UnitSource::analyze_rooted("retained-alias-for.ko", text)
            } else {
                UnitSource::analyze("retained-alias-for.ko", text)
            }
            .unwrap()
        };
        let unit = analyze(source);
        unit.assert_frontend_clean();
        use lang_frontend::{
            ownership_checking::{
                UnitDropPoint, UnitIterationCleanupAction as Action, UnitIterationExitKind as Exit,
                UnitIterationSourceAccess, UnitLoanTarget, UnitLoweringFacts,
            },
            parser::Statement,
            type_checking::UnitStatementId,
        };
        let source_unit = unit.names().names().index().source_units()[0].id();
        let ast = unit.parsed().ast();
        let mut providers = ast.statements().iter().filter_map(|(id, node)| {
            matches!(node.payload(), Statement::For { .. })
                .then_some(UnitStatementId::new(source_unit, id))
        });
        let provider = providers.next().expect("source has one ordinary provider");
        assert!(providers.next().is_none());
        let plan = unit
            .ownership()
            .iteration(provider)
            .expect("ordinary provider plan");
        assert_eq!(plan.source_access(), UnitIterationSourceAccess::Shared);
        assert!(matches!(plan.source(), Some(UnitLoanTarget::Place(place)) if place.is_root()));
        assert!(plan.bindings().is_empty());
        assert_eq!(plan.exits().len(), 2);
        assert!(plan.exits().iter().any(|exit| {
            exit.kind() == Exit::Fallthrough && exit.actions() == [Action::EndElement(provider)]
        }));
        assert!(plan.exits().iter().any(|exit| {
            exit.kind() == Exit::Exhaustion
                && exit.point() == UnitDropPoint::LoopExit(provider)
                && exit.actions()
                    == [
                        Action::FinishProvider(provider),
                        Action::EndSource(provider),
                    ]
        }));
        let receipts = ast
            .statements()
            .iter()
            .filter_map(|(id, _)| {
                unit.ownership()
                    .conditional_alias_cleanup(UnitStatementId::new(source_unit, id))
            })
            .collect::<Vec<_>>();
        assert_eq!(
            receipts.len(),
            1,
            "expected sealed receipt in rooted={rooted}"
        );
        assert_eq!(
            receipts[0].prefix().map(|(statement, _)| statement),
            Some(provider)
        );
        assert_eq!(receipts[0].alias_statement().is_some(), has_alias);
        let (initial, chosen) = receipts[0].bindings();
        assert_eq!(initial != chosen, has_alias);
        let (program, entry) = unit
            .lower_entry(unit.declaration("run", SymbolKind::Function))
            .expect("ordinary Refine must consume the retained provider prefix");
        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program(&program).unwrap();
        let function = program
            .module(entry.module())
            .unwrap()
            .function(entry)
            .unwrap();
        let count = |predicate: fn(&Operation) -> bool| {
            function
                .instructions
                .iter()
                .filter(|inst| predicate(&inst.operation))
                .count()
        };
        assert_eq!(
            count(|op| matches!(op, Operation::ClosureConstruct { .. })),
            2
        );
        assert_eq!(
            count(|op| matches!(op, Operation::CallableInvoke { .. })),
            4
        );
        assert_eq!(
            count(|op| matches!(op, Operation::ContainerLength { .. })),
            2
        );
        let llvm = analyze(&executable).lower_to_llvm();
        assert_success(
            &run_counted_allocations_in_order(&llvm, &[1, 0, 2, 3, 4, 6, 5, 7]),
            b"left\nright\nright\nleft\nleft\nleft\nleft\n",
        );
        let callee = if has_alias { "chosen" } else { "f" };
        let extra = source.replace(
            &format!("{{ val invoked = {callee}() }}"),
            &format!("{{ val invoked = {callee}(); val extra = {callee}() }}"),
        );
        assert_ne!(source, extra);
        let unit = analyze(&extra);
        unit.assert_frontend_clean();
        assert!(
            unit.lower_entry(unit.declaration("run", SymbolKind::Function))
                .is_err()
        );
    }
}

#[test]
fn original_invariant_header_preserves_both_guarded_capture_roots() {
    for rooted in [false, true] {
        let unit = if rooted {
            UnitSource::analyze_rooted("invariant-header.ko", ORIGINAL_INVARIANT)
        } else {
            UnitSource::analyze("invariant-header.ko", ORIGINAL_INVARIANT)
        }
        .unwrap();
        unit.assert_frontend_clean();
        let (program, entry) = unit
            .lower_entry(unit.declaration("run", SymbolKind::Function))
            .unwrap();
        crate::ssa::verify::verify_program(&program).unwrap();
        check_original_choice_transport(
            program
                .module(entry.module())
                .unwrap()
                .function(entry)
                .unwrap(),
        );
    }
}

/// Trace physical ownership through the actual selector and each provider CFG,
/// not through the legacy abstract phi labels.
fn check_original_choice_transport(run: &crate::ssa::model::Function) {
    use crate::ssa::model::{ClosureCaptureOperand, Edge, EntityId, PlaceAccess, TerminatorKind};
    let entry = &run.blocks[0];
    let [left, right, EntityId::Loan(flag), EntityId::Loan(_)] = entry.parameters.as_slice() else {
        panic!("original xs/ys/flag/flags parameters");
    };
    let term = |block| &run.block(block).unwrap().terminator.as_ref().unwrap().kind;
    let ops = |block| {
        run.block(block)
            .unwrap()
            .instructions
            .iter()
            .map(|id| run.instruction(*id).unwrap())
            .collect::<Vec<_>>()
    };
    let forwarded = |edge: &Edge, value: EntityId| {
        // Refine may keep this defining entity as a dominating SSA value
        // instead of introducing a new block parameter. Each use below still
        // has to match the traced entity in the verified CFG.
        edge.arguments
            .iter()
            .position(|arg| *arg == value)
            .map_or(value, |pos| run.block(edge.target).unwrap().parameters[pos])
    };
    let val = |id| {
        let EntityId::Value(id) = id else {
            panic!("actual owned value")
        };
        id
    };
    let TerminatorKind::Conditional {
        condition,
        when_true,
        when_false,
    } = term(entry.id)
    else {
        panic!("one original if selector");
    };
    assert_eq!(
        ops(entry.id)
            .iter()
            .filter(|inst| {
                inst.operation
                    == Operation::Read {
                        source: PlaceAccess::Loan(*flag),
                    }
                    && inst.results == [EntityId::Value(*condition)]
            })
            .count(),
        1
    );
    assert_ne!(when_true.target, when_false.target);
    let mut physical = Vec::new();
    for (index, arm) in [when_true, when_false].into_iter().enumerate() {
        let selected = forwarded(arm, [*left, *right][index]);
        let unused = forwarded(arm, [*left, *right][1 - index]);
        let arm_ops = ops(arm.target);
        let place = arm_ops
            .iter()
            .find(|inst| {
                inst.operation
                    == Operation::RootPlace {
                        owner: val(selected),
                    }
            })
            .unwrap()
            .results[0];
        let loan = arm_ops.iter().find(|inst| matches!(inst.operation, Operation::BorrowBegin { place: actual, .. } if EntityId::Place(actual) == place)).unwrap().results[0];
        let mut forms = arm_ops
            .iter()
            .copied()
            .filter(|inst| matches!(inst.operation, Operation::ClosureConstruct { .. }));
        let formation = forms.next().expect("actual concrete closure");
        assert!(forms.next().is_none());
        let Operation::ClosureConstruct {
            closure,
            thunk,
            captures,
        } = &formation.operation
        else {
            unreachable!()
        };
        let EntityId::Loan(loan) = loan else {
            panic!("actual backing loan")
        };
        assert_eq!(captures, &[ClosureCaptureOperand::Shared(loan)]);
        physical.push((*closure, *thunk));
        let environment = formation.results[0];
        assert_eq!(
            arm_ops
                .iter()
                .filter(|inst| inst.operation == Operation::Drop { owner: val(unused) })
                .count(),
            1
        );
        assert!(!arm_ops.iter().any(|inst| matches!(inst.operation, Operation::Drop { owner } if owner == val(selected) || owner == val(environment))));

        let TerminatorKind::Branch(loop_in) = term(arm.target) else {
            panic!("ordinary loop entry")
        };
        let header_env = forwarded(loop_in, environment);
        let header_root = forwarded(loop_in, selected);
        let TerminatorKind::Conditional {
            when_true: body, ..
        } = term(loop_in.target)
        else {
            panic!("ordinary provider length check")
        };
        let body_env = forwarded(body, header_env);
        let body_root = forwarded(body, header_root);
        let body_ops = ops(body.target);
        assert_eq!(
            body_ops
                .iter()
                .filter(|inst| inst.operation
                    == Operation::CallableInvoke {
                        callable: val(body_env),
                        arguments: vec![]
                    })
                .count(),
            1
        );
        assert!(!body_ops.iter().any(|inst| matches!(
            inst.operation,
            Operation::ClosureConstruct { .. } | Operation::Drop { .. }
        )));
        let TerminatorKind::Branch(back) = term(body.target) else {
            panic!("ordinary loop backedge")
        };
        assert_eq!(back.target, loop_in.target);
        assert_eq!(forwarded(back, body_env), header_env);
        assert_eq!(forwarded(back, body_root), header_root);
    }
    assert_ne!(physical[0].0, physical[1].0);
    assert_ne!(physical[0].1, physical[1].1);
}

#[test]
fn exact_same_iteration_closure_borrows_noncopyable_outer_list_element() {
    const SOURCE: &str = "fun read(xs: List<Int>) {}
fun run(xs: List<List<Int>>) {
    for (n in xs) {
        val g: () -> Unit = { read(n) }
        val used = g()
    }
}";
    check_same_iteration_element_capture(SOURCE, false);
}

#[test]
fn exact_same_iteration_thin_rebind_borrows_the_real_outer_list_element() {
    const SOURCE: &str = "fun read(xs: List<Int>) {}
fun run(xs: List<List<Int>>) {
    for (n in xs) {
        var f: () -> Unit = {}
        f = ({ read(n) })
        val used = f()
    }
}";
    check_same_iteration_element_capture(SOURCE, true);
}

fn check_same_iteration_element_capture(source: &str, rebind: bool) {
    use crate::ssa::model::{ClosureCaptureOperand, EntityId};
    use lang_frontend::{
        ownership_checking::{
            UnitDropTarget, UnitIterationCleanupAction as Action, UnitIterationExitKind,
        },
        type_checking::UnitSequentialIterationBinding,
    };
    let mut rejected = Vec::new();
    let mut lowered = Vec::new();
    for rooted in [false, true] {
        let unit = if rooted {
            UnitSource::analyze_rooted("borrowed-list-element-closure.ko", source)
        } else {
            UnitSource::analyze("borrowed-list-element-closure.ko", source)
        }
        .unwrap();
        unit.assert_frontend_clean();
        let (program, entry) = match unit.lower_entry(unit.declaration("run", SymbolKind::Function))
        {
            Ok(lowered) => lowered,
            Err(error) => {
                rejected.push(format!(
                    "rooted={rooted}: {error:?}, source={:?}; real plans={:?}",
                    error.span.and_then(|span| unit.sources().slice(span).ok()),
                    unit.ownership().iterations()
                ));
                continue;
            }
        };
        lowered.push((unit, program, entry));
    }
    assert!(rejected.is_empty(), "{rejected:#?}");
    for (unit, program, entry) in lowered {
        let [plan] = unit.ownership().iterations() else {
            panic!("one ordinary provider")
        };
        let provider = plan.descriptor().statement();
        let UnitSequentialIterationBinding::Name(n) = plan.descriptor().binding() else {
            panic!("real named n");
        };
        let fallthrough = plan
            .exits()
            .iter()
            .find(|exit| exit.kind() == UnitIterationExitKind::Fallthrough)
            .unwrap();
        let actions = fallthrough.actions();
        let binding_end = actions
            .iter()
            .position(|action| {
                *action
                    == Action::EndBinding {
                        statement: provider,
                        symbol: *n,
                    }
            })
            .expect("real named element binding end");
        let element_end = actions
            .iter()
            .position(|action| *action == Action::EndElement(provider))
            .expect("real element access end");
        assert!(binding_end < element_end);
        assert!(!unit.ownership().drops().iter().any(|fact|
            matches!(fact.target(), UnitDropTarget::Named(symbol) if symbol == *n)
            || matches!(fact.target(), UnitDropTarget::Captured {
                source: lang_frontend::ownership_checking::UnitClosureCaptureSource::Symbol(symbol), ..
            } if symbol == *n)
        ));
        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program(&program).unwrap();
        let run = program
            .module(entry.module())
            .unwrap()
            .function(entry)
            .unwrap();
        let formed = run
            .instructions
            .iter()
            .find(|inst| matches!(inst.operation, Operation::ClosureConstruct { .. }))
            .unwrap();
        let Operation::ClosureConstruct { captures, .. } = &formed.operation else {
            unreachable!()
        };
        let [ClosureCaptureOperand::Shared(capture)] = captures.as_slice() else {
            panic!("one actual borrowed slot, never own/copy n")
        };
        // Inspect authentic dataflow links; the ordinary body need not retain one block.
        let ops = &run.instructions;
        let index = |predicate: &dyn Fn(&crate::ssa::model::Instruction) -> bool| {
            ops.iter()
                .position(|inst| predicate(inst))
                .expect("actual operation in same iteration")
        };
        let place = ops
            [index(&|inst| matches!(inst.operation, Operation::ContainerElementPlace { .. }))]
        .results[0];
        let EntityId::Loan(element) = ops[index(&|inst| matches!(inst.operation, Operation::BorrowBegin { place: borrowed, .. } if EntityId::Place(borrowed) == place))].results[0] else { panic!("current element loan") };
        let borrow = index(&|inst| {
            inst.operation == Operation::SharedReborrow { source: element }
                && inst.results == [EntityId::Loan(*capture)]
        });
        let owner = formed.results[0];
        let form = index(&|inst| inst.results == [owner]);
        let invoke = index(
            &|inst| matches!(inst.operation, Operation::CallableInvoke { callable, .. } if EntityId::Value(callable) == owner),
        );
        let drop = index(
            &|inst| matches!(inst.operation, Operation::Drop { owner: dropped } if EntityId::Value(dropped) == owner),
        );
        let end = index(&|inst| inst.operation == Operation::BorrowEnd { loan: element });
        let mut order = vec![(borrow, form), (form, invoke), (invoke, drop), (drop, end)];
        if rebind {
            let thin = index(&|inst| matches!(inst.operation, Operation::FunctionAddress { .. }));
            let thin_owner = ops[thin].results[0];
            let retire = index(
                &|inst| matches!(inst.operation, Operation::Drop { owner } if EntityId::Value(owner) == thin_owner),
            );
            assert_ne!(thin_owner, owner);
            order.extend([(thin, retire), (retire, borrow)]);
        }
        for (previous, next) in order {
            if ops[previous].block == ops[next].block {
                assert!(previous < next);
            } else {
                let mut block = ops[previous].block;
                let mut seen = std::collections::BTreeSet::new();
                while block != ops[next].block {
                    assert!(seen.insert(block));
                    let crate::ssa::model::TerminatorKind::Branch(edge) =
                        &run.block(block).unwrap().terminator.as_ref().unwrap().kind
                    else {
                        panic!("same iteration needs an unconditional continuation")
                    };
                    block = edge.target;
                }
            }
        }
        assert_eq!(
            run.instructions
                .iter()
                .filter(|inst| matches!(inst.operation, Operation::Drop { .. }))
                .count(),
            1 + usize::from(rebind)
        );
    }
}

#[test]
fn exact_wrapper_borrows_a_single_concrete_local_callable() {
    use crate::ssa::model::{ClosureCaptureOperand, EntityId};
    const SOURCE: &str = "fun read(xs: List<Int>) { if (xs[0] == 7) { println(\"borrowed\") } }
fun run(own xs: List<Int>) {
    val previous: () -> Unit = { read(xs) }
    val g: () -> Unit = { val observed = previous() }
    val used = g()
}";
    let mut rejects = Vec::new();
    for rooted in [false, true] {
        let analyze = |text| {
            if rooted {
                UnitSource::analyze_rooted("known-lexical-wrapper.ko", text)
            } else {
                UnitSource::analyze("known-lexical-wrapper.ko", text)
            }
            .unwrap()
        };
        let unit = analyze(SOURCE);
        unit.assert_frontend_clean();
        let (program, entry) = match unit.lower_entry(unit.declaration("run", SymbolKind::Function))
        {
            Ok(result) => result,
            Err(error) => {
                rejects.push(format!(
                    "rooted={rooted}: {error:?}; at {:?}; owned drops={:?}",
                    error.span.and_then(|span| unit.sources().slice(span).ok()),
                    unit.ownership().drops()
                ));
                continue;
            }
        };
        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program(&program).unwrap();
        let module = program.module(entry.module()).unwrap();
        let run = module.function(entry).unwrap();
        let [root] = run.blocks[0].parameters.as_slice() else {
            panic!("original xs owner")
        };
        let forms = run
            .instructions
            .iter()
            .filter(|inst| matches!(inst.operation, Operation::ClosureConstruct { .. }))
            .collect::<Vec<_>>();
        let [previous, wrapper] = forms.as_slice() else {
            panic!("separate physical closure values")
        };
        let Operation::ClosureConstruct {
            captures, thunk, ..
        } = &wrapper.operation
        else {
            unreachable!()
        };
        let [ClosureCaptureOperand::Shared(loan)] = captures.as_slice() else {
            panic!("wrapper borrows but never copies the previous closure")
        };
        let parent = run
            .instructions
            .iter()
            .find_map(|inst| match inst.operation {
                Operation::CallableViewOf { source } if inst.results == [EntityId::Loan(*loan)] => {
                    Some(source)
                }
                _ => None,
            })
            .expect("wrapper captures an authenticated view");
        let place = run
            .instructions
            .iter()
            .find_map(|inst| match inst.operation {
                Operation::BorrowBegin { place, .. }
                    if inst.results == [EntityId::Loan(parent)] =>
                {
                    Some(place)
                }
                _ => None,
            })
            .expect("real shared reference to previous");
        assert!(run.instructions.iter().any(|inst| inst.results == [EntityId::Place(place)]
            && matches!(inst.operation, Operation::RootPlace { owner } if previous.results == [EntityId::Value(owner)])));
        let thunk = module.function(*thunk).unwrap();
        assert!(
            thunk
                .instructions
                .iter()
                .any(|inst| matches!(inst.operation, Operation::SharedReferenceFollow { .. }))
        );
        assert!(
            thunk
                .instructions
                .iter()
                .any(|inst| matches!(inst.operation, Operation::CallableInvokeView { .. }))
        );
        let releases = run
            .instructions
            .iter()
            .filter_map(|inst| match inst.operation {
                Operation::Drop { owner } => Some(EntityId::Value(owner)),
                Operation::BorrowEnd { loan } if loan == parent => Some(EntityId::Loan(loan)),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(
            releases,
            [
                wrapper.results[0],
                EntityId::Loan(parent),
                previous.results[0],
                *root
            ]
        );
        let mutable = SOURCE.replace("val previous:", "var previous:");
        let unit = analyze(&mutable);
        unit.assert_frontend_clean();
        assert!(
            unit.lower_entry(unit.declaration("run", SymbolKind::Function))
                .is_err()
        );
        let visible = format!("{SOURCE}\nfun entry(): Unit {{ run(listOf(7)) }}");
        let llvm = analyze(&visible).lower_to_llvm();
        assert_success(
            &run_counted_allocations_in_order(&llvm, &[0]),
            b"borrowed\n",
        );
    }
    assert!(rejects.is_empty(), "{rejects:#?}");
}

#[test]
fn one_previous_concrete_origin_has_guarded_wrapper_or_move_cleanup() {
    use crate::ssa::model::{ClosureCaptureOperand, EntityId, TerminatorKind};
    use lang_frontend::{ownership_checking::UnitLoweringFacts, type_checking::UnitStatementId};
    const SOURCE: &str = "fun read(xs: List<Int>) { if (xs[0] == 7) { println(\"captured\") } }
fun run(own xs: List<Int>, pick: Boolean) {
    val previous: () -> Unit = { read(xs) }
    val f: () -> Unit = if (pick) {
        val g: () -> Unit = { val observed = previous() }
        g
    } else previous
    val used = f()
}";
    for rooted in [false, true] {
        let analyze = |source| {
            if rooted {
                UnitSource::analyze_rooted("previous-single-pick.ko", source)
            } else {
                UnitSource::analyze("previous-single-pick.ko", source)
            }
            .unwrap()
        };
        let unit = analyze(SOURCE);
        unit.assert_frontend_clean();
        let sid = unit.names().names().index().source_units()[0].id();
        let receipts = |unit: &UnitSource| {
            unit.parsed()
                .ast()
                .statements()
                .iter()
                .filter(|(id, _)| {
                    unit.ownership()
                        .previous_pick_cleanup(UnitStatementId::new(sid, *id))
                        .is_some()
                })
                .count()
        };
        assert_eq!(
            receipts(&unit),
            1,
            "one authoritative guarded transaction in rooted={rooted}"
        );
        let (program, entry) = unit
            .lower_entry(unit.declaration("run", SymbolKind::Function))
            .unwrap();
        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program(&program).unwrap();
        let run = program
            .module(entry.module())
            .unwrap()
            .function(entry)
            .unwrap();
        let start = &run.blocks[0];
        let [backing, EntityId::Loan(_)] = start.parameters.as_slice() else {
            panic!("one owned List and original pick")
        };
        let earlier = run
            .instructions
            .iter()
            .find(|inst| {
                inst.block == start.id
                    && matches!(inst.operation, Operation::ClosureConstruct { .. })
            })
            .unwrap()
            .results[0];
        assert!(run.instructions.iter().all(|inst| inst.block != start.id
            || !matches!(
                inst.operation,
                Operation::CallableViewOf { .. } | Operation::Drop { .. }
            )));
        let TerminatorKind::Conditional {
            when_true,
            when_false,
            ..
        } = &start.terminator.as_ref().unwrap().kind
        else {
            panic!("actual pick selector");
        };
        for (i, edge) in [when_true, when_false].into_iter().enumerate() {
            let block = run.block(edge.target).unwrap();
            let carry = |value| {
                edge.arguments
                    .iter()
                    .position(|actual| *actual == value)
                    .map_or(value, |index| block.parameters[index])
            };
            let prior = carry(earlier);
            let root = carry(*backing);
            let ops = block
                .instructions
                .iter()
                .map(|id| run.instruction(*id).unwrap())
                .collect::<Vec<_>>();
            let mut view_parent = None;
            let mut called = prior;
            let mut releases = Vec::new();
            let mut invokes = Vec::new();
            for inst in ops {
                match &inst.operation {
                    Operation::CallableViewOf { source } => {
                        assert_eq!(i, 0, "false arm never reborrows previous");
                        view_parent = Some(*source);
                    }
                    Operation::ClosureConstruct { captures, .. } => {
                        assert_eq!(i, 0);
                        assert!(matches!(
                            captures.as_slice(),
                            [ClosureCaptureOperand::Shared(_)]
                        ));
                        called = inst.results[0];
                    }
                    Operation::CallableInvoke { callable, .. } => {
                        invokes.push(EntityId::Value(*callable))
                    }
                    Operation::Drop { owner } => releases.push(EntityId::Value(*owner)),
                    Operation::BorrowEnd { loan } => releases.push(EntityId::Loan(*loan)),
                    _ => {}
                }
            }
            assert_eq!(invokes, [called]);
            if i == 0 {
                assert_ne!(called, prior);
                assert_eq!(
                    releases,
                    [called, EntityId::Loan(view_parent.unwrap()), prior, root]
                );
            } else {
                assert_eq!(releases, [prior, root]);
            }
        }
        let visible = format!(
            "{SOURCE}\nfun entry(): Unit {{ run(listOf(7), true); run(listOf(7), false) }}"
        );
        let llvm = analyze(&visible).lower_to_llvm();
        assert_success(
            &run_counted_allocations_in_order(&llvm, &[0, 1]),
            b"captured\ncaptured\n",
        );
        let changed = SOURCE.replace("val previous:", "var previous:");
        assert_eq!(receipts(&analyze(&changed)), 0);
    }
}
