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
