//! Temporary same-source diagnosis, not a retirement acceptance test.
use super::{SymbolKind, UnitSource, observe};
use crate::ssa::model::{Operation, Origin, ScalarConstant};
use lang_frontend::{parser::Expression, type_checking::UnitExpressionId};

fn original_source() -> &'static str {
    let native = include_str!("../../../native_comma_when_cleanup_tests.rs");
    native
        .split_once(concat!("const DEAD_CALLABLE_SOURCE: &str = r#", "\""))
        .expect("original authored native source")
        .1
        .split_once("\"#;")
        .expect("closing raw string")
        .0
}

#[test]
fn original_dead_callable_returning_if_reports_actual_route_and_prefix() {
    for rooted in [false, true] {
        let source = original_source();
        let unit = if rooted {
            UnitSource::analyze_rooted("if-callable-reachability.ko", source)
        } else {
            UnitSource::analyze("if-callable-reachability.ko", source)
        }
        .expect("original legal Unit");
        unit.assert_frontend_clean();
        let declaration = |name| unit.declaration(name, SymbolKind::Function);
        let choose = declaration("choose");
        let choose_span = unit.declaration_span(choose);
        let source_unit = unit.names().names().index().source_units()[0].id();
        let ast = unit.parsed().ast();
        let expression = |text: &str| {
            let found: Vec<_> = ast
                .expressions()
                .iter()
                .filter(|(_, node)| {
                    let span = node.span();
                    span.source_id() == choose_span.source_id()
                        && span.start() >= choose_span.start()
                        && span.end() <= choose_span.end()
                        && unit.sources().slice(span) == Ok(text)
                })
                .collect();
            let [(id, _)] = found.as_slice() else {
                panic!("one exact expression in choose: {text}");
            };
            UnitExpressionId::new(source_unit, *id)
        };
        let condition = expression("pred(return 7)");
        let ret = expression("return 7");
        let int = expression("7");
        let dead = expression("apply({ println(\"dead\") })");
        let trailing_return = expression("return 2");
        let if_expr = expression("if (pred(return 7)) { apply({ println(\"dead\") }) }");
        let typed = unit.types();
        let owned = unit.ownership();

        let node = ast.expressions().get(condition.expression()).unwrap();
        let Expression::Call { arguments, .. } = node.payload() else {
            panic!("the original condition is a direct call")
        };
        let [arg] = arguments.as_slice() else {
            panic!("one actual argument")
        };
        assert_eq!(arg.value, ret.expression());
        let returned = ast.expressions().get(ret.expression()).unwrap();
        let Expression::Return {
            value: Some(value), ..
        } = returned.payload()
        else {
            panic!("the source return belongs to choose")
        };
        assert_eq!(*value, int.expression());
        assert!(typed.call(condition).is_some());
        assert_eq!(typed.ordinary_boolean_outcomes(condition), (false, false));
        assert_eq!(typed.expression_falls_through(condition), Some(false));
        assert_eq!(typed.expression_falls_through(ret), Some(false));
        assert_eq!(typed.expression_falls_through(int), Some(true));
        assert_eq!(typed.expression_falls_through(if_expr), Some(false));
        assert!(owned.call_site_was_entered(condition));
        assert_eq!(owned.call_may_dispatch(condition), Some(false));
        assert!(!owned.call_argument_completed(ret));
        assert!(!owned.call_site_was_entered(dead));
        let choose_drops = owned
            .drops()
            .iter()
            .filter(|drop| {
                let span = drop.value_origin();
                span.source_id() == choose_span.source_id()
                    && span.start() >= choose_span.start()
                    && span.end() <= choose_span.end()
            })
            .collect::<Vec<_>>();
        println!("rooted={rooted}: choose source-origin drop rows={choose_drops:?}");
        println!(
            "rooted={rooted}: condition={:?} then-dispatch={:?} trailing-fallthrough={:?} loans={} drops={}",
            typed.ordinary_boolean_outcomes(condition),
            owned.call_may_dispatch(dead),
            typed.expression_falls_through(trailing_return),
            owned.loans().len(),
            owned.drops().len(),
        );

        let (lowered, routes) = observe(|| unit.lower_entry(declaration("main")));
        let (program, entry) = lowered.expect("the originally successful ordinary Unit emits");
        crate::ssa::verify::verify_program(&program).expect("actual ordinary Unit verifies");
        let module = program.module(entry.module()).unwrap();
        let origin = Origin::Source(choose_span);
        let [function] = module
            .functions
            .iter()
            .filter(|function| function.origin == origin)
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual authored choose body")
        };
        let main = module.function(entry).unwrap();
        assert_eq!(
            main.instructions
                .iter()
                .filter(|instruction| matches!(instruction.operation,
                Operation::DirectCall { callee, .. } if callee == function.id()))
                .count(),
            1
        );
        assert!(function.instructions.iter().any(|instruction| matches!(
            instruction.operation,
            Operation::Constant(ScalarConstant::Integer(7))
        )));
        assert!(function.instructions.iter().all(|instruction| !matches!(
            instruction.operation,
            Operation::DirectCall { .. } | Operation::ClosureConstruct { .. }
        )));
        let key = (
            function.name.clone(),
            choose_span.start(),
            choose_span.end(),
        );
        let completed: Vec<_> = routes
            .iter()
            .filter_map(|(&route, entries)| entries.contains(&key).then_some(route))
            .collect();
        let [route] = completed.as_slice() else {
            panic!("one completed route for the real choose origin: {completed:?}")
        };
        assert_eq!(*route, "refine", "actual migrated choose body");
        println!(
            "dead-callable-returning-if\trooted={rooted}\t{route}\t{}\t{}\t{}",
            function.name,
            choose_span.start(),
            choose_span.end()
        );
    }
}
