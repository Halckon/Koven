//! Original nested-output Unit witness: the bounded body proof must Refine.
use super::{SymbolKind, UnitSource, observe};
use crate::ssa::{
    model::{Operation, Origin},
    unit_plan::{MAX_UNIT_GENERIC_INSTANCES, plan_unit_instances_from_facts},
};
use lang_frontend::{
    ownership_checking::{LoanKind, UnitDropPoint, UnitLoanTarget},
    parser::{Expression, Statement, StringPart},
    type_checking::{
        BuiltinType, CallableResultSource, UnitCallTarget, UnitCallableTarget, UnitExpressionId,
        UnitStatementId,
    },
};

fn original_nested_source() -> String {
    let test = include_str!("../../refine_subset_tests/scalar/read_then_clear.rs");
    let raw = test
        .split_once(concat!("const FRESH_GUARD_SOURCE: &str = r#", "\""))
        .expect("original test source")
        .1
        .split_once("\"#;")
        .expect("closing original raw source")
        .0;
    // Match the third variant and the package prefix added by routes_from_entry.
    let before_guard = raw.replace(
        "            if (x != null)",
        "            println(\"between\")\n            if (x != null)",
    );
    assert_ne!(raw, before_guard);
    format!(
        "package p\nfun hidden(): Unit {{ println(\"between\") }}\nfun checkpoint(): Unit {{ hidden() }}\n{}",
        before_guard.replace(r#"println("between")"#, "checkpoint()"),
    )
}

#[test]
fn original_nested_output_after_clear_reports_actual_route_and_effect_boundary() {
    let source = original_nested_source();
    let unit = UnitSource::analyze_rooted("p/main.ko", &source)
        .expect("original rooted Unit remains legal");
    unit.assert_frontend_clean();
    let declaration = |name| unit.declaration(name, SymbolKind::Function);
    let f = declaration("f");
    let checkpoint = declaration("checkpoint");
    let hidden = declaration("hidden");
    let ast = unit.parsed().ast();
    let (typed, owned) = (unit.types(), unit.ownership());
    let [plan] = owned.nullable_whens() else {
        panic!("one actual old nullable When");
    };
    let desc = plan.descriptor();
    let root = desc.stable_symbol().unwrap();
    let source_unit = desc.expression().source_unit();
    let exact = |start, text| {
        let [(id, _)] = ast
            .expressions()
            .iter()
            .filter(|(_, node)| {
                node.span().start() == start && unit.sources().slice(node.span()) == Ok(text)
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one exact original expression {start}: {text}");
        };
        UnitExpressionId::new(source_unit, id)
    };
    let clear = exact(source.find("x = null").unwrap(), "x = null");
    let in_f = exact(source.rfind("checkpoint()").unwrap(), "checkpoint()");
    let in_checkpoint = exact(source.rfind("hidden()").unwrap(), "hidden()");
    let in_hidden = exact(
        source.find(r#"println("between")"#).unwrap(),
        r#"println("between")"#,
    );
    let condition = exact(source.find("x != null").unwrap(), "x != null");
    let fresh_call = exact(source.rfind("observe(x)").unwrap(), "observe(x)");
    let fresh_arg = exact(source.rfind("observe(x)").unwrap() + "observe(".len(), "x");
    let assignment = typed.assignment(clear).unwrap();
    assert!(assignment.falls_through());
    let write = typed.nullable_when_use(assignment.target()).unwrap();
    assert_eq!(write.control(), desc.expression());
    assert_eq!(write.symbol(), root);
    assert_eq!(Some(write.source_generation()), desc.source_generation());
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
    let [old] = plan.uses() else {
        panic!("the old observation is distinct from the fresh guard");
    };
    assert_ne!(old.call(), fresh_call);
    let [loan] = owned
        .loans()
        .iter()
        .filter(|loan| loan.call() == fresh_call && loan.argument() == fresh_arg)
        .collect::<Vec<_>>()[..]
    else {
        panic!("actual fresh Shared loan");
    };
    assert_eq!(loan.kind(), LoanKind::Shared);
    assert!(
        matches!(loan.target(), UnitLoanTarget::Place(place) if place.is_root() && place.root() == root)
    );

    // Each actual nullary call is ordinarily legal and reached. The nested
    // body retains its own dispatch before the certified literal print.
    for (call, caller, callee) in [(in_f, f, checkpoint), (in_checkpoint, checkpoint, hidden)] {
        let node = ast.expressions().get(call.expression()).unwrap();
        let span = node.span();
        let owner = unit.declaration_span(caller);
        assert!(
            span.source_id() == owner.source_id()
                && span.start() >= owner.start()
                && span.end() <= owner.end()
        );
        let Expression::Call {
            arguments,
            type_arguments,
            ..
        } = node.payload()
        else {
            panic!("actual source call");
        };
        assert!(arguments.is_empty() && type_arguments.is_empty());
        let descriptor = typed.call(call).unwrap();
        assert_eq!(descriptor.target(), UnitCallTarget::Declaration(callee));
        assert!(
            descriptor.arguments().is_empty() && descriptor.instance().type_arguments().is_empty()
        );
        assert!(
            descriptor.receiver().is_none() && !descriptor.aborts() && !descriptor.prints_line()
        );
        assert_eq!(descriptor.result_source(), CallableResultSource::Owned);
        assert_eq!(
            Some(descriptor.return_type()),
            typed.types().builtin(BuiltinType::Unit)
        );
        assert_eq!(typed.expression_falls_through(call), Some(true));
        assert_eq!(owned.call_may_dispatch(call), Some(true));
        let [statement] = ast.statements().iter().filter_map(|(id, row)| {
            matches!(row.payload(), Statement::Expression { expression } if *expression == call.expression())
                .then_some(UnitStatementId::new(source_unit, id))
        }).collect::<Vec<_>>()[..] else {
            panic!("one actual authored standalone effect statement");
        };
        let points = [
            UnitDropPoint::CallReturn(call),
            UnitDropPoint::AfterExpression(call),
            UnitDropPoint::AfterStatement(statement),
        ];
        assert!(owned.loans().iter().all(|loan| loan.call() != call));
        assert!(
            owned
                .drops()
                .iter()
                .all(|drop| !points.contains(&drop.point()))
        );
        assert!(
            owned
                .direct_call_loan_ends()
                .iter()
                .all(|end| end.loan().call() != call && !points.contains(&end.point()))
        );
    }
    // Use the original Unit instance worklist to authenticate the two
    // lexical call sites. Looking up hidden() with the outer f token must
    // not accidentally stand in for the actual registered checkpoint route.
    let instances = plan_unit_instances_from_facts(
        &[unit.parsed()],
        unit.names(),
        typed,
        owned,
        declaration("main"),
        MAX_UNIT_GENERIC_INSTANCES,
    )
    .expect("the ordinary original source instance plan");
    let token = |target| {
        let [instance] = instances
            .iter()
            .filter(|instance| instance.key().target() == UnitCallableTarget::Declaration(target))
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual source instance");
        };
        assert!(!instance.key().is_specialized());
        instance.source_token()
    };
    let routes = instances.callable_plan();
    let (f_token, checkpoint_token, hidden_token) = (token(f), token(checkpoint), token(hidden));
    assert_eq!(
        routes.checked_registered_direct_source(f, f_token, in_f, checkpoint),
        Some(checkpoint_token)
    );
    assert!(routes.call_site(f_token, in_checkpoint).is_none());
    assert_eq!(
        routes.checked_registered_direct_source(
            checkpoint,
            checkpoint_token,
            in_checkpoint,
            hidden
        ),
        Some(hidden_token)
    );
    let print = typed.call(in_hidden).unwrap();
    assert!(print.prints_line() && !print.aborts());
    assert_eq!(typed.expression_falls_through(in_hidden), Some(true));
    let Expression::Call { arguments, .. } = ast
        .expressions()
        .get(in_hidden.expression())
        .unwrap()
        .payload()
    else {
        panic!("actual print call");
    };
    let [argument] = arguments.as_slice() else {
        panic!("one actual literal")
    };
    let Expression::String { parts } = ast.expressions().get(argument.value).unwrap().payload()
    else {
        panic!("static print literal");
    };
    assert!(parts.iter().all(|part| matches!(part, StringPart::Text(_))));

    let (lowered, routes) = observe(|| unit.lower_entry(declaration("main")));
    let (program, entry) = lowered.expect("original rooted Unit emits");
    crate::ssa::verify::verify_program(&program).expect("actual emitted SSA verifies");
    crate::llvm::render_verified_program(&program).expect("existing LLVM path verifies");
    let module = program.module(entry.module()).unwrap();
    let emitted = |target| {
        let origin = Origin::Source(unit.declaration_span(target));
        let [function] = module
            .functions
            .iter()
            .filter(|f| f.origin == origin)
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual emitted source body")
        };
        function
    };
    let bodies = [emitted(f), emitted(checkpoint), emitted(hidden)];
    for (caller, callee, call) in [
        (bodies[0], bodies[1], in_f),
        (bodies[1], bodies[2], in_checkpoint),
    ] {
        let span = ast.expressions().get(call.expression()).unwrap().span();
        assert_eq!(
            caller
                .instructions
                .iter()
                .filter(|instruction| instruction.origin.span() == span
                    && matches!(&instruction.operation,
                Operation::DirectCall { callee: target, receiver: None, arguments }
                    if *target == callee.id() && arguments.is_empty())
                    && instruction.results.is_empty())
                .count(),
            1
        );
    }
    assert_eq!(
        bodies[2]
            .instructions
            .iter()
            .filter(|instruction| matches!(instruction.operation, Operation::PrintString { .. }))
            .count(),
        1
    );
    for function in bodies {
        let span = function.origin.span();
        let key = (function.name.clone(), span.start(), span.end());
        let completed: Vec<_> = routes
            .iter()
            .filter_map(|(&route, entries)| entries.contains(&key).then_some(route))
            .collect();
        let [route] = completed.as_slice() else {
            panic!(
                "one actual completed route for {}: {completed:?}",
                function.name
            );
        };
        println!(
            "nested-output\trooted=true\t{route}\t{}\t{}\t{}",
            function.name,
            span.start(),
            span.end()
        );
        assert_eq!(*route, "refine", "the original nested effect must Refine");
    }
}

/// Observe only the fourth-level original neighbor, not the direct/two/three
/// output variants already tested by the generalized current When route.
#[test]
#[ignore = "current ordinary fourth-depth original route with verified physical fresh guard"]
fn original_fourth_depth_output_after_clear_actual_route() {
    use super::named_output_middle::{standalone_operations, standalone_print};
    use crate::ssa::model::{EntityId, TerminatorKind};

    let original = original_nested_source();
    let hidden = r#"fun hidden(): Unit { println("between") }"#;
    assert_eq!(original.matches(hidden).count(), 1);
    let deeper = original.replacen(
        hidden,
        r#"fun leaf(): Unit { println("between") }
fun hidden(): Unit { leaf() }"#,
        1,
    );
    let leaf = r#"fun leaf(): Unit { println("between") }"#;
    assert_eq!(deeper.matches(leaf).count(), 1);
    let source = deeper.replacen(
        leaf,
        r#"fun terminal(): Unit { println("between") }
fun leaf(): Unit { terminal() }"#,
        1,
    );
    assert_ne!(source, deeper);

    let mut failures = Vec::new();
    let mut verified = 0;
    for rooted in [false, true] {
        let unit = if rooted {
            UnitSource::analyze_rooted("p/main.ko", &source)
        } else {
            UnitSource::analyze("p/main.ko", &source)
        }
        .expect("original fourth-depth source remains legal");
        unit.assert_frontend_clean();
        assert_eq!(
            unit.sources().source_text(unit.parsed().source_id()),
            Ok(source.as_str())
        );
        let declaration = |name| unit.declaration(name, SymbolKind::Function);
        let typed = unit.types();
        let owned = unit.ownership();
        let ast = unit.parsed().ast();
        let [plan] = owned.nullable_whens() else {
            panic!("one actual original nullable When");
        };
        let desc = plan.descriptor();
        let source_unit = desc.expression().source_unit();
        let root = desc.stable_symbol().unwrap();
        let exact = |start, text| {
            let [(id, _)] = ast
                .expressions()
                .iter()
                .filter(|(_, node)| {
                    node.span().source_id() == unit.parsed().source_id()
                        && node.span().start() == start
                        && unit.sources().slice(node.span()) == Ok(text)
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one exact source {text} at {start}");
            };
            UnitExpressionId::new(source_unit, id)
        };
        let clear = exact(source.find("x = null").unwrap(), "x = null");
        let condition = exact(source.find("x != null").unwrap(), "x != null");
        let fresh_call = exact(source.rfind("observe(x)").unwrap(), "observe(x)");
        let fresh_arg = exact(source.rfind("observe(x)").unwrap() + "observe(".len(), "x");
        let assignment = typed.assignment(clear).unwrap();
        assert!(assignment.falls_through());
        let write = typed.nullable_when_use(assignment.target()).unwrap();
        assert_eq!((write.control(), write.symbol()), (desc.expression(), root));
        assert_eq!(Some(write.source_generation()), desc.source_generation());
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
        let [old] = plan.uses() else {
            panic!("one old When observation");
        };
        assert_ne!(old.call(), fresh_call);
        let [fresh_loan] = owned
            .loans()
            .iter()
            .filter(|row| row.call() == fresh_call && row.argument() == fresh_arg)
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual fresh Shared loan");
        };
        assert_eq!(fresh_loan.kind(), LoanKind::Shared);
        assert!(
            matches!(fresh_loan.target(), UnitLoanTarget::Place(place) if place.is_root() && place.root() == root)
        );

        // Authenticate every real lexical edge using current typed and
        // ownership facts, not the deleted closed-output body admission.
        let chain = ["f", "checkpoint", "hidden", "leaf", "terminal"];
        let declarations = chain.map(declaration);
        let mut calls = Vec::new();
        for (index, pair) in declarations.windows(2).enumerate() {
            let spelling = format!("{}()", chain[index + 1]);
            let start = source.rfind(&spelling).unwrap();
            let call = exact(start, &source[start..start + spelling.len()]);
            let owner = unit.declaration_span(pair[0]);
            let node = ast.expressions().get(call.expression()).unwrap();
            let span = node.span();
            assert!(
                span.source_id() == owner.source_id()
                    && owner.start() <= span.start()
                    && span.end() <= owner.end()
            );
            let Expression::Call {
                arguments,
                type_arguments,
                ..
            } = node.payload()
            else {
                panic!("actual source call");
            };
            assert!(arguments.is_empty() && type_arguments.is_empty());
            let descriptor = typed.call(call).unwrap();
            assert_eq!(descriptor.target(), UnitCallTarget::Declaration(pair[1]));
            assert!(
                descriptor.arguments().is_empty()
                    && descriptor.instance().type_arguments().is_empty()
                    && descriptor.receiver().is_none()
                    && !descriptor.aborts()
            );
            assert_eq!(descriptor.result_source(), CallableResultSource::Owned);
            assert_eq!(
                Some(descriptor.return_type()),
                typed.types().builtin(BuiltinType::Unit)
            );
            assert_eq!(typed.expression_falls_through(call), Some(true));
            assert_eq!(owned.call_may_dispatch(call), Some(true));
            let [statement] = ast.statements().iter().filter_map(|(id, row)| matches!(row.payload(), Statement::Expression { expression } if *expression == call.expression())
                .then_some(UnitStatementId::new(source_unit, id))).collect::<Vec<_>>()[..]
            else { panic!("one authored standalone effect statement"); };
            let points = [
                UnitDropPoint::CallReturn(call),
                UnitDropPoint::AfterExpression(call),
                UnitDropPoint::AfterStatement(statement),
            ];
            assert!(owned.loans().iter().all(|loan| loan.call() != call));
            assert!(
                owned
                    .drops()
                    .iter()
                    .all(|drop| !points.contains(&drop.point()))
            );
            assert!(
                owned
                    .direct_call_loan_ends()
                    .iter()
                    .all(|end| end.loan().call() != call && !points.contains(&end.point()))
            );
            calls.push(call);
        }

        let (lowered, completed) = observe(|| unit.lower_entry(declaration("main")));
        let (program, entry) = match lowered {
            Ok(result) => result,
            Err(error) => {
                println!(
                    "fourth-output rooted={rooted} actual-rejection={error:?} partial={completed:?}"
                );
                failures.push(rooted);
                continue;
            }
        };
        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        let module = program.module(entry.module()).unwrap();
        let emitted = |target| {
            let origin = Origin::Source(unit.declaration_span(target));
            let [function] = module
                .functions
                .iter()
                .filter(|function| function.origin == origin)
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual emitted source body");
            };
            function
        };
        let bodies = declarations.map(emitted);
        let span_of = |id: UnitExpressionId| ast.expressions().get(id.expression()).unwrap().span();
        let mut physical = Vec::new();
        for (pair, &call) in bodies.windows(2).zip(&calls) {
            let [site] = pair[0].instructions.iter().filter(|row| row.origin.span() == span_of(call)
                && matches!(&row.operation, Operation::DirectCall { callee, receiver: None, arguments }
                    if *callee == pair[1].id() && arguments.is_empty()) && row.results.is_empty())
                .collect::<Vec<_>>()[..] else { panic!("actual source-qualified direct chain"); };
            physical.push(site);
        }
        // Each intermediate is exactly its authenticated direct edge, not
        // that call plus an extra effect or alternate control-flow path.
        for (intermediate, site) in bodies[1..4].iter().zip(&physical[1..]) {
            let ops = standalone_operations(intermediate);
            let [only] = ops.as_slice() else {
                panic!("one exact intermediate DirectCall: {ops:?}");
            };
            assert_eq!(only.id, site.id);
        }
        standalone_print(&unit, bodies[4]);

        let f = bodies[0];
        let observer = emitted(declaration("observe"));
        let [old_call] = f.instructions.iter().filter(|row|
            row.origin.span() == span_of(old.call()) && matches!(row.operation, Operation::DirectCall { callee, .. } if callee == observer.id()))
            .collect::<Vec<_>>()[..] else { panic!("actual old observer"); };
        let Operation::DirectCall { arguments, .. } = &old_call.operation else {
            unreachable!()
        };
        let [EntityId::Loan(old_loan)] = arguments.as_slice() else {
            panic!("actual old loan");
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
                (term.origin.span() == span_of(desc.expression())
                    && when_non_null.target == old_block.id
                    && member)
                    .then_some((*owner, when_non_null))
            })
            .expect("old owner qualified by the original when edge");

        let [clear] = f
            .instructions
            .iter()
            .filter(|row| matches!(row.operation, Operation::NullableNull { .. }))
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual clear");
        };
        let [storage @ EntityId::Value(_)] = clear.results.as_slice() else {
            panic!("fresh nullable wrapper");
        };
        let effects = old_block
            .instructions
            .iter()
            .map(|id| f.instruction(*id).unwrap())
            .collect::<Vec<_>>();
        let obs = effects
            .iter()
            .position(|row| row.id == old_call.id)
            .unwrap();
        let end = effects
            .iter()
            .position(|row| row.operation == Operation::BorrowEnd { loan: *old_loan })
            .unwrap();
        let drop = effects.iter().position(|row| matches!(row.operation, Operation::Drop { owner }
            if owner == old_owner || old_block.parameters.iter().position(|p| *p == EntityId::Value(owner))
                .is_some_and(|slot| old_edge.arguments[slot] == EntityId::Value(old_owner)))).unwrap();
        let cleared = effects.iter().position(|row| row.id == clear.id).unwrap();
        let first_output = effects
            .iter()
            .position(|row| row.id == physical[0].id)
            .unwrap();
        assert!(obs < end && end < drop && drop < cleared && cleared < first_output);

        let term = old_block.terminator.as_ref().unwrap();
        let TerminatorKind::NullableBranch {
            owner,
            when_non_null,
            view,
            ..
        } = &term.kind
        else {
            panic!("actual fresh guard after output");
        };
        let condition_span = span_of(condition);
        assert!(
            term.origin.span().source_id() == condition_span.source_id()
                && term.origin.span().start() <= condition_span.start()
                && condition_span.end() <= term.origin.span().end()
                && term.origin.span().start() > clear.origin.span().start()
        );
        // The current generalized builder may transport the newly installed
        // wrapper through a real incoming column. All actual incoming values
        // must identify the same clear result, not a different nullable owner.
        let guard_owner = EntityId::Value(*owner);
        if guard_owner != *storage {
            use crate::ssa::borrow_memory_test_support::borrowed_cleanup_carrier::{
                incoming, parameter,
            };
            let (guard_block, slot) = parameter(f, guard_owner).expect("actual wrapper transport");
            assert_eq!(guard_block, old_block.id);
            let edges = incoming(f, guard_block);
            assert!(!edges.is_empty());
            assert!(
                edges
                    .iter()
                    .all(|(_, edge)| edge.arguments[slot] == *storage)
            );
        }
        let [fresh] = f.instructions.iter().filter(|row| row.origin.span() == span_of(fresh_call)
            && matches!(row.operation, Operation::DirectCall { callee, .. } if callee == observer.id()))
            .collect::<Vec<_>>()[..] else { panic!("actual fresh borrow consumer"); };
        let Operation::DirectCall { arguments, .. } = &fresh.operation else {
            unreachable!();
        };
        let [EntityId::Loan(fresh_loan)] = arguments.as_slice() else {
            panic!("actual fresh receiver loan");
        };
        assert_ne!(*fresh_loan, *old_loan);
        assert_ne!(*view, *old_loan);
        assert_eq!(fresh.block, when_non_null.target);
        assert!(
            *fresh_loan == *view
                || f.block(fresh.block)
                    .unwrap()
                    .parameters
                    .iter()
                    .position(|p| *p == EntityId::Loan(*fresh_loan))
                    .is_some_and(|slot| when_non_null.arguments[slot] == EntityId::Loan(*view))
        );

        // The actual fresh consumer's own loan must end exactly once in
        // its block, after the call and before any other cleanup or exit.
        let [fresh_end] = f
            .instructions
            .iter()
            .filter(|row| row.operation == Operation::BorrowEnd { loan: *fresh_loan })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual fresh receiver loan end");
        };
        assert_eq!(fresh_end.block, fresh.block);
        let fresh_block = f.block(fresh.block).unwrap();
        let fresh_at = fresh_block
            .instructions
            .iter()
            .position(|id| *id == fresh.id)
            .unwrap();
        let end_at = fresh_block
            .instructions
            .iter()
            .position(|id| *id == fresh_end.id)
            .unwrap();
        assert!(fresh_at < end_at);
        assert!(
            fresh_block.instructions[..end_at]
                .iter()
                .all(|id| !matches!(
                    f.instruction(*id).unwrap().operation,
                    Operation::BorrowEnd { .. }
                        | Operation::Drop { .. }
                        | Operation::Consume { .. }
                )),
            "fresh loan end precedes every scope cleanup"
        );

        for function in bodies {
            let span = function.origin.span();
            let key = (function.name.clone(), span.start(), span.end());
            let routes = completed
                .iter()
                .filter_map(|(&route, entries)| entries.contains(&key).then_some(route))
                .collect::<Vec<_>>();
            let [route] = routes.as_slice() else {
                panic!("one actual completed route {key:?}: {completed:?}");
            };
            assert!(matches!(*route, "refine" | "compatibility"));
            println!("fourth-output rooted={rooted} actual-route={route} function={key:?}");
        }
        verified += 1;
    }
    assert!(
        failures.is_empty(),
        "original fourth-depth verified source regressed: {failures:?}"
    );
    assert_eq!(verified, 2);
}
