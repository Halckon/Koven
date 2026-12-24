pub(super) fn check_read_then_clear_frontend_facts(source: &str) {
    use crate::native_tests::boxed_enum_tests::unit_source::UnitSource;
    use lang_frontend::{
        ownership_checking::{
            LoanKind, UnitDropPoint, UnitDropTarget, UnitLoanTarget, UnitNullableWhenUseKind,
        },
        type_checking::UnitExpressionId,
    };
    let unit = UnitSource::analyze("nullable-read-then-clear.ko", source).unwrap();
    let (typed, owned) = (unit.types(), unit.ownership());
    let [plan] = owned.nullable_whens() else {
        panic!("one source When")
    };
    let descriptor = plan.descriptor();
    let root = descriptor.stable_symbol().unwrap();
    let span = |id: UnitExpressionId| {
        unit.parsed()
            .ast()
            .expressions()
            .get(id.expression())
            .unwrap()
            .span()
    };
    let text = |id| unit.sources().slice(span(id)).unwrap();
    let expression = |start, spelling| {
        let mut ids = unit
            .parsed()
            .ast()
            .expressions()
            .iter()
            .filter(|(_, node)| {
                node.span().start() == start
                    && unit.sources().slice(node.span()).unwrap() == spelling
            });
        let (id, _) = ids.next().expect("exact source expression");
        assert!(ids.next().is_none());
        UnitExpressionId::new(descriptor.expression().source_unit(), id)
    };

    let [observed] = plan.uses() else {
        panic!("one old-payload observe contract: {:?}", plan.uses())
    };
    assert_eq!(observed.kind(), UnitNullableWhenUseKind::Observe);
    assert_eq!(text(observed.call()), "observe(x)");
    assert_eq!(text(observed.argument()), "x");
    let loan = observed.loan().unwrap();
    assert_eq!(loan.kind(), LoanKind::Shared);
    assert!(
        matches!(loan.target(), UnitLoanTarget::Place(place) if place.is_root() && place.root() == root)
    );
    let returned = UnitDropPoint::CallReturn(observed.call());
    let ends = owned
        .direct_call_loan_ends()
        .iter()
        .filter(|end| end.loan() == loan)
        .collect::<Vec<_>>();
    let [end] = ends.as_slice() else {
        panic!("one real end of the exact observation loan: {ends:?}")
    };
    assert_eq!(end.point(), returned);

    let assignment = typed
        .assignment(expression(source.find("x = null").unwrap(), "x = null"))
        .unwrap();
    assert!(assignment.falls_through());
    assert_eq!(assignment.target_type(), descriptor.nullable_type());
    assert_eq!(text(assignment.value()), "null");
    let read = observed.witness();
    let write = typed
        .nullable_when_use(assignment.target())
        .expect("typed write identity");
    assert_ne!(read.reference(), write.reference());
    assert_eq!(write.reference(), assignment.target());
    assert_eq!(write.control(), read.control());
    assert_eq!(write.subject(), read.subject());
    assert_eq!(write.entry_index(), read.entry_index());
    assert_eq!(write.body(), read.body());
    assert_eq!(write.symbol(), root);
    assert_eq!(write.source_generation(), read.source_generation());
    assert_eq!(
        Some(write.source_generation()),
        descriptor.source_generation()
    );
    assert!(span(observed.call()).end() < span(assignment.expression()).start());

    // The planner publishes the old value's origin and per-path retirement points,
    // not a generation on the drop. At call return its index must follow the
    // matching loan end in the loop-free ordinary drop projection.
    let first_old_origin = source.find("var x").unwrap() + "var ".len();
    let old = |drop: &&lang_frontend::ownership_checking::UnitDropFact| {
        drop.target() == UnitDropTarget::Named(root)
            && drop.value_origin().start() == first_old_origin
            && unit.sources().slice(drop.value_origin()).unwrap() == "x"
    };
    let old_drops = owned.drops().iter().filter(old).collect::<Vec<_>>();
    assert_eq!(
        old_drops.len(),
        2,
        "only the two actual original-When paths: {old_drops:?}"
    );
    assert!(old_drops.iter().any(|drop| drop.point()
        == UnitDropPoint::BranchExit {
            control: descriptor.expression(),
            branch: 0,
        }));
    let at_return = owned
        .drops()
        .iter()
        .filter(|drop| drop.point() == returned)
        .collect::<Vec<_>>();
    let old_at_return = at_return
        .iter()
        .position(old)
        .expect("old owner has a real CallReturn drop");
    assert!(
        end.preceding_drops() <= old_at_return,
        "observe loan must end before the old owner is released"
    );

    let fresh_call = source.rfind("observe(x)").unwrap();
    assert!(span(assignment.expression()).end() < fresh_call);
    let fresh = expression(fresh_call + "observe(".len(), "x");
    assert_eq!(typed.expression_type(fresh), Some(descriptor.inner_type()));
    assert!(typed.nullable_when_use(fresh).is_none());
    assert!(owned.nullable_when_use(fresh).is_none());
}

#[test]
fn mixed_nullable_read_then_clear_refines_with_actual_observation_retirement() {
    use super::{MIXED_NULLABLE_REPLACEMENT_SOURCE, assert_mixed_container_operations};
    use crate::native_tests::boxed_enum_tests::unit_source::UnitSource;
    use lang_frontend::name_resolution::SymbolKind;
    let source = MIXED_NULLABLE_REPLACEMENT_SOURCE.replace(
        "            x = replacement\n            if (((x) != null)) { observe((x)) }",
        "            observe(x)\n            x = null",
    );
    assert_ne!(source, MIXED_NULLABLE_REPLACEMENT_SOURCE);
    for rooted in [false, true] {
        let unit = if rooted {
            UnitSource::analyze_rooted("mixed-read-before-clear.ko", &source)
        } else {
            UnitSource::analyze("mixed-read-before-clear.ko", &source)
        }
        .unwrap();
        let main = unit.declaration("main", SymbolKind::Function);
        let (result, routes) = crate::ssa::refine::observe_routing(|| unit.lower_entry(main));
        let (program, entry) = result.expect("ordinary mixed read-before-clear lowers");
        let [module] = program.modules.as_slice() else {
            panic!("single mixed-source module")
        };
        let function = module
            .functions
            .iter()
            .find(|f| f.name.contains(".f.d"))
            .unwrap();
        let observer = module
            .functions
            .iter()
            .find(|f| f.name.contains(".observe.d"))
            .unwrap();
        assert!(routes.contains(&function.name), "{routes:?}");
        assert_mixed_container_operations(function);
        verify_real_observe_then_clear(function, observer.id);
        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    }
    let output =
        crate::native_tests::emit_link_and_run("mixed-read-before-clear.ko", &source, "main");
    crate::native_tests::boxed_enum_tests::assert_success(
        &output,
        b"map-empty\nlist-two\nnode\nmap-empty\nlist-two\nnode\nmap-empty\nlist-two\n",
    );
}

fn verify_real_observe_then_clear(
    function: &crate::ssa::model::Function,
    observer: crate::ssa::model::FunctionId,
) {
    use crate::ssa::model::{EntityId, Operation, TerminatorKind};
    let [call] = function
        .instructions
        .iter()
        .filter(
            |i| matches!(i.operation, Operation::DirectCall { callee, .. } if callee == observer),
        )
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual observation call on non-null arm")
    };
    let Operation::DirectCall { arguments, .. } = &call.operation else {
        unreachable!()
    };
    let [EntityId::Loan(loan)] = arguments.as_slice() else {
        panic!("actual argument loan")
    };
    let block = function.block(call.block).unwrap();
    let origin = |entity| block.parameters.iter().position(|p| *p == entity);
    let actual = function
        .blocks
        .iter()
        .find_map(|b| {
            let TerminatorKind::NullableBranch {
                owner,
                when_non_null,
                view,
                ..
            } = &b.terminator.as_ref()?.kind
            else {
                return None;
            };
            (when_non_null.target == block.id
                && (*loan == *view
                    || origin(EntityId::Loan(*loan))
                        .is_some_and(|at| when_non_null.arguments[at] == EntityId::Loan(*view))))
            .then_some((*owner, when_non_null))
        })
        .expect("same nullable branch provides the view loan");
    let same_owner = |owner| {
        owner == actual.0
            || origin(EntityId::Value(owner))
                .is_some_and(|at| actual.1.arguments[at] == EntityId::Value(actual.0))
    };
    let effects = block
        .instructions
        .iter()
        .map(|&id| function.instruction(id).unwrap())
        .collect::<Vec<_>>();
    let call_at = effects.iter().position(|i| i.id == call.id).unwrap();
    let close_at = effects
        .iter()
        .position(|i| i.operation == Operation::BorrowEnd { loan: *loan })
        .unwrap();
    let drop_at = effects
        .iter()
        .position(|i| matches!(i.operation, Operation::Drop { owner } if same_owner(owner)))
        .unwrap();
    let clear_at = effects
        .iter()
        .position(|i| matches!(i.operation, Operation::NullableNull { .. }))
        .unwrap();
    assert!(call_at < close_at && close_at < drop_at && drop_at < clear_at);
}

const FRESH_GUARD_SOURCE: &str = r#"
class Node {}
fun observe(value: Node): Unit { println("unexpected node") }
fun f(own input: Node?): Unit {
    var x = input
    when (x) {
        null -> { println("skip") }
        else -> {
            observe(x)
            x = null
            if (x != null) { observe(x) }
            println("clear")
        }
    }
}
fun main(): Unit { f(Node()); f(null) }
"#;

#[test]
fn ordinary_longer_read_then_clear_preserves_real_fresh_guard_and_old_owner() {
    verify_read_then_clear_fresh_guard(FRESH_GUARD_SOURCE, b"unexpected node\nclear\nskip\n");
    let extra = FRESH_GUARD_SOURCE.replace(
        "            println(\"clear\")",
        "            println(\"extra\")\n            println(\"clear\")",
    );
    assert_ne!(extra, FRESH_GUARD_SOURCE);
    verify_read_then_clear_fresh_guard(&extra, b"unexpected node\nextra\nclear\nskip\n");
}

#[test]
fn ordinary_static_output_after_clear_does_not_restore_the_old_view() {
    let before_guard = FRESH_GUARD_SOURCE.replace(
        "            if (x != null)",
        "            println(\"between\")\n            if (x != null)",
    );
    assert_ne!(before_guard, FRESH_GUARD_SOURCE);
    verify_read_then_clear_fresh_guard_impl(
        &before_guard,
        b"unexpected node\nbetween\nclear\nskip\n",
        Some((r#"println("between")"#, false)),
    );

    let direct = format!(
        "fun checkpoint(): Unit {{ println(\"between\") }}\n{}",
        before_guard.replace(r#"println("between")"#, "checkpoint()"),
    );
    verify_read_then_clear_fresh_guard_impl(
        &direct,
        b"unexpected node\nbetween\nclear\nskip\n",
        Some(("checkpoint()", false)),
    );

    let arbitrary = format!(
        "fun hidden(): Unit {{ println(\"between\") }}\nfun checkpoint(): Unit {{ hidden() }}\n{}",
        before_guard.replace(r#"println("between")"#, "checkpoint()"),
    );
    verify_read_then_clear_fresh_guard_impl(
        &arbitrary,
        b"unexpected node\nbetween\nclear\nskip\n",
        Some(("checkpoint()", true)),
    );

    // A deeper chain is legal but falls outside the bounded body proof.
    let deeper = arbitrary.replace(
        r#"fun hidden(): Unit { println("between") }"#,
        r#"fun leaf(): Unit { println("between") }
fun hidden(): Unit { leaf() }"#,
    );
    assert_ne!(arbitrary, deeper);
    let (result, routes) = super::super::routing::routes_from_entry(&deeper, "main");
    let program =
        result.expect("unproved deeper caller effect remains a legal Compatibility control");
    let caller = program.modules[0]
        .functions
        .iter()
        .find(|f| f.name.contains(".f.d"))
        .unwrap();
    assert!(
        !routes.contains(&caller.name),
        "ordinary call has no certified intervening-effect contract"
    );
    crate::ssa::verify::verify_program(&program).unwrap();
    crate::llvm::render_verified_program(&program).unwrap();
}

#[test]
fn ordinary_grouped_fresh_null_guard_observes_only_the_replaced_wrapper() {
    let grouped = FRESH_GUARD_SOURCE.replace("if (x != null)", "if ((x != null))");
    assert_ne!(grouped, FRESH_GUARD_SOURCE);
    verify_read_then_clear_fresh_guard(&grouped, b"unexpected node\nclear\nskip\n");
}

fn verify_read_then_clear_fresh_guard(source: &str, expected_stdout: &[u8]) {
    verify_read_then_clear_fresh_guard_impl(source, expected_stdout, None);
}

fn verify_read_then_clear_fresh_guard_impl(
    source: &str,
    expected_stdout: &[u8],
    intervening: Option<(&str, bool)>,
) {
    use crate::native_tests::boxed_enum_tests::unit_source::UnitSource;
    use crate::ssa::model::{EntityId, Operation, TerminatorKind};
    use lang_frontend::{name_resolution::SymbolKind, type_checking::UnitExpressionId};

    for rooted in [false, true] {
        let unit = if rooted {
            UnitSource::analyze_rooted("fresh-read-after-clear.ko", source)
        } else {
            UnitSource::analyze("fresh-read-after-clear.ko", source)
        }
        .unwrap();
        let (typed, owned) = (unit.types(), unit.ownership());
        let [plan] = owned.nullable_whens() else {
            panic!("one source When")
        };
        let desc = plan.descriptor();
        let root = desc.stable_symbol().unwrap();
        let ast = unit.parsed().ast();
        let expression = |start: usize, text: &str| {
            let nodes = ast
                .expressions()
                .iter()
                .filter(|(_, node)| {
                    node.span().start() == start && unit.sources().slice(node.span()) == Ok(text)
                })
                .collect::<Vec<_>>();
            let [(id, _)] = nodes.as_slice() else {
                panic!("one actual {text} at {start}")
            };
            UnitExpressionId::new(desc.expression().source_unit(), *id)
        };
        let assignment = typed
            .assignment(expression(source.find("x = null").unwrap(), "x = null"))
            .unwrap();
        let condition = expression(source.find("x != null").unwrap(), "x != null");
        let fresh_call = expression(source.rfind("observe(x)").unwrap(), "observe(x)");
        let fresh_arg = expression(source.rfind("observe(x)").unwrap() + "observe(".len(), "x");
        let compare = typed.null_comparison(condition).unwrap();
        assert!(compare.non_null_when_true());
        assert_eq!(
            (compare.symbol(), compare.nullable_type()),
            (root, desc.nullable_type())
        );
        let narrowed = typed.non_null_use(fresh_arg).unwrap();
        assert_eq!(
            (
                narrowed.symbol(),
                narrowed.declared_type(),
                narrowed.narrowed_type()
            ),
            (root, desc.nullable_type(), desc.inner_type())
        );
        assert!(typed.nullable_when_use(fresh_arg).is_none());
        assert!(owned.nullable_when_use(fresh_arg).is_none());
        let fresh_loans = owned
            .loans()
            .iter()
            .filter(|l| l.call() == fresh_call && l.argument() == fresh_arg)
            .collect::<Vec<_>>();
        let [fresh_loan] = fresh_loans.as_slice() else {
            panic!("unique actual fresh Shared loan");
        };
        use lang_frontend::ownership_checking::{LoanKind, UnitLoanTarget};
        assert_eq!(fresh_loan.kind(), LoanKind::Shared);
        assert!(
            matches!(fresh_loan.target(), UnitLoanTarget::Place(place) if place.is_root() && place.root() == root)
        );
        let [old] = plan.uses() else {
            panic!("original When has only its actual first observation")
        };
        assert_ne!(old.call(), fresh_call);
        let write = typed.nullable_when_use(assignment.target()).unwrap();
        assert_eq!(write.control(), desc.expression());
        assert_eq!(write.symbol(), root);
        assert_eq!(Some(write.source_generation()), desc.source_generation());

        let entry = unit.declaration("main", SymbolKind::Function);
        let (result, routes) = crate::ssa::refine::observe_routing(|| unit.lower_entry(entry));
        let (program, entry) =
            result.unwrap_or_else(|err| panic!("rooted={rooted} {routes:?}: {err:?}"));
        let module = program.module(entry.module()).unwrap();
        let f = module
            .functions
            .iter()
            .find(|f| f.name.contains(".f.d"))
            .unwrap();
        assert!(routes.contains(&f.name));
        crate::ssa::verify::verify_program(&program).unwrap();
        let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();

        let [clear] = f
            .instructions
            .iter()
            .filter(|i| matches!(i.operation, Operation::NullableNull { .. }))
            .collect::<Vec<_>>()[..]
        else {
            panic!("one physical clear")
        };
        let [storage @ EntityId::Value(_)] = clear.results.as_slice() else {
            panic!("fresh wrapper value");
        };
        let observer = module
            .functions
            .iter()
            .find(|f| f.name.contains(".observe.d"))
            .unwrap();
        let call_span =
            |id: UnitExpressionId| ast.expressions().get(id.expression()).unwrap().span();
        let [old_call] = f
            .instructions
            .iter()
            .filter(|i| {
                matches!(i.operation, Operation::DirectCall { callee, .. } if callee == observer.id)
                    && i.origin.span() == call_span(old.call())
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("actual original call");
        };
        let Operation::DirectCall { arguments, .. } = &old_call.operation else {
            unreachable!()
        };
        let [EntityId::Loan(old_loan)] = arguments.as_slice() else {
            panic!("actual old borrowed projection");
        };
        let old_block = f.block(old_call.block).unwrap();
        let (old_owner, old_edge) = f
            .blocks
            .iter()
            .find_map(|block| {
                let term = block.terminator.as_ref()?;
                let TerminatorKind::NullableBranch {
                    owner,
                    when_non_null,
                    view,
                    ..
                } = &term.kind
                else {
                    return None;
                };
                let member = *old_loan == *view
                    || old_block
                        .parameters
                        .iter()
                        .position(|p| *p == EntityId::Loan(*old_loan))
                        .is_some_and(|slot| when_non_null.arguments[slot] == EntityId::Loan(*view));
                (term.origin.span() == call_span(desc.expression())
                    && when_non_null.target == old_block.id
                    && member)
                    .then_some((*owner, when_non_null))
            })
            .expect("original When projects the specific old owner");

        let effects = old_block
            .instructions
            .iter()
            .map(|&i| f.instruction(i).unwrap())
            .collect::<Vec<_>>();
        let obs = effects.iter().position(|i| i.id == old_call.id).unwrap();
        let end = effects
            .iter()
            .position(|i| i.operation == Operation::BorrowEnd { loan: *old_loan })
            .unwrap();
        let drop = effects
            .iter()
            .position(|i| {
                matches!(i.operation, Operation::Drop { owner }
                if owner == old_owner || old_block.parameters.iter()
                    .position(|p| *p == EntityId::Value(owner))
                    .is_some_and(|slot| old_edge.arguments[slot] == EntityId::Value(old_owner)))
            })
            .expect("actual old owner is released");
        let cleared = effects.iter().position(|i| i.id == clear.id).unwrap();
        assert!(obs < end && end < drop && drop < cleared);
        let guards = f
            .blocks
            .iter()
            .filter_map(|block| {
                let term = block.terminator.as_ref()?;
                let TerminatorKind::NullableBranch {
                    owner,
                    when_non_null,
                    view,
                    ..
                } = &term.kind
                else {
                    return None;
                };
                let span = term.origin.span();
                let condition_span = call_span(condition);
                (span.source_id() == condition_span.source_id()
                    && span.start() <= condition_span.start()
                    && span.end() >= condition_span.end()
                    && span.start() > clear.origin.span().start())
                .then_some(((*owner, *view), when_non_null))
            })
            .collect::<Vec<_>>();
        let [(guard, fresh_view)] = guards.as_slice() else {
            panic!("one actual fresh nullable guard, not a folded Boolean");
        };
        if let Some((intervening, nested)) = intervening {
            let direct_target = (intervening == "checkpoint()").then(|| {
                let target = unit.declaration("checkpoint", SymbolKind::Function);
                let span = unit.declaration_span(target);
                let function = module
                    .functions
                    .iter()
                    .find(|f| f.origin.span() == span)
                    .expect("the actual closed effect callable was emitted");
                let printer = if nested {
                    let target = unit.declaration("hidden", SymbolKind::Function);
                    let span = unit.declaration_span(target);
                    let hidden = module
                        .functions
                        .iter()
                        .find(|f| f.origin.span() == span)
                        .expect("the actual nested effect callable was emitted");
                    assert_eq!(
                        function
                            .instructions
                            .iter()
                            .filter(|inst| unit.sources().slice(inst.origin.span())
                                == Ok("hidden()")
                                && matches!(&inst.operation,
                                    Operation::DirectCall { callee, receiver: None, arguments }
                                        if *callee == hidden.id && arguments.is_empty())
                                && inst.results.is_empty())
                            .count(),
                        1,
                        "the intermediate body retains its actual direct dispatch"
                    );
                    assert!(
                        !function
                            .instructions
                            .iter()
                            .any(|inst| matches!(inst.operation, Operation::PrintString { .. }))
                    );
                    hidden
                } else {
                    function
                };
                assert_eq!(
                    printer
                        .instructions
                        .iter()
                        .filter(|inst| matches!(inst.operation, Operation::PrintString { .. }))
                        .count(),
                    1
                );
                function.id
            });
            let [output] = effects
                .iter()
                .enumerate()
                .filter_map(|(index, row)| {
                    let expected = match direct_target {
                        Some(target) => matches!(&row.operation,
                            Operation::DirectCall { callee, receiver: None, arguments }
                                if *callee == target && arguments.is_empty()
                                    && row.results.is_empty()),
                        None => matches!(row.operation, Operation::PrintString { .. }),
                    };
                    (expected && unit.sources().slice(row.origin.span()) == Ok(intervening))
                        .then_some(index)
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual independently proved effect after clear in the old When arm");
            };
            assert!(cleared < output);
            assert!(
                old_block.terminator.as_ref().is_some_and(|term| matches!(
                    &term.kind,
                    TerminatorKind::NullableBranch { owner, view, .. } if (*owner, *view) == *guard
                )),
                "new wrapper guard must execute only after that output"
            );
        }
        let guard_value = EntityId::Value(guard.0);
        // A direct value or one explicit incoming CFG block parameter may carry the new wrapper.
        let carries_storage = guard_value == *storage || f.blocks.iter().any(|block| {
            let Some(index) = block.parameters.iter().position(|p| *p == guard_value) else { return false; };
            f.blocks.iter().any(|predecessor| {
                matches!(&predecessor.terminator.as_ref().unwrap().kind,
                    TerminatorKind::Branch(edge) if edge.target == block.id && edge.arguments[index] == *storage)
            })
        });
        assert!(
            carries_storage,
            "actual guard must consume the newly installed wrapper"
        );
        let [fresh] = f.instructions.iter().filter(|i| i.origin.span() == call_span(fresh_call) &&
            matches!(i.operation, Operation::DirectCall { callee, .. } if callee == observer.id))
            .collect::<Vec<_>>()[..] else { panic!("real fresh non-null successor observes the fresh projection"); };
        let Operation::DirectCall { arguments, .. } = &fresh.operation else {
            unreachable!()
        };
        let [EntityId::Loan(observed)] = arguments.as_slice() else {
            panic!("fresh receiver loan");
        };
        assert_ne!(*observed, *old_loan);
        let fresh_block = f.block(fresh.block).unwrap();
        assert_eq!(fresh_view.target, fresh.block);
        assert!(
            *observed == guard.1
                || fresh_block
                    .parameters
                    .iter()
                    .position(|param| { *param == EntityId::Loan(*observed) })
                    .is_some_and(|i| fresh_view.arguments[i] == EntityId::Loan(guard.1))
        );
        // Native proves actual behavior and the original pointer's one release;
        // the SSA oracle above, not the skipped branch, proves loan freshness.
        use crate::native_tests::boxed_enum_tests::{
            assert_success, run_counted_allocations_in_order,
        };
        let output = run_counted_allocations_in_order(&llvm, &[0]);
        assert_success(&output, expected_stdout);
    }
}
