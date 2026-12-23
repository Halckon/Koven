//! Observe the actual worker route beside the shared native fixture.
use super::{SymbolKind, UnitSource, observe};
use crate::ssa::model::{Operation, Origin};

#[path = "../../../../../lang-cli/tests/fixtures/factory_array_formal_return.rs"]
mod fixture;

#[test]
fn factory_int_array_element_and_formal_return_routes() {
    for (operand, text) in fixture::cases() {
        for rooted in [true, false] {
            let layout = if rooted { "rooted" } else { "memory" };
            let unit = if rooted {
                UnitSource::analyze_rooted("factory-array-return.ko", &text)
            } else {
                UnitSource::analyze("factory-array-return.ko", &text)
            }
            .expect("the exact native fixture is legal in ordinary Unit");
            unit.assert_frontend_clean();
            let declaration = |name| unit.declaration(name, SymbolKind::Function);
            let main = declaration("main");
            let (lowered, routes) = observe(|| unit.lower_entry(main));
            let (program, entry) = lowered.expect("ordinary Unit lowering emits");
            crate::ssa::verify::verify_program(&program).expect("the actual program verifies");

            let module = program.module(entry.module()).unwrap();
            let main_body = module.function(entry).unwrap();
            assert_eq!(
                main_body.origin,
                Origin::Source(unit.declaration_span(main))
            );
            let emitted = |name| {
                let origin = Origin::Source(unit.declaration_span(declaration(name)));
                let [function] = module
                    .functions
                    .iter()
                    .filter(|function| function.origin == origin)
                    .collect::<Vec<_>>()[..]
                else {
                    panic!("exactly one authored instance for {name}");
                };
                function
            };
            let worker = emitted("f");
            let factory = emitted("make");
            assert_eq!(
                main_body
                    .instructions
                    .iter()
                    .filter(|call| {
                        matches!(call.operation, Operation::DirectCall { callee, .. }
                            if callee == worker.id())
                    })
                    .count(),
                3,
                "real driver invokes the same worker for three modes (native output distinguishes the edges)"
            );
            assert_eq!(
                worker
                    .instructions
                    .iter()
                    .filter(|call| {
                        matches!(call.operation, Operation::DirectCall { callee, .. }
                            if callee == factory.id())
                    })
                    .count(),
                1,
                "real worker dispatches the same source-identified factory once"
            );
            let span = worker.origin.span();
            let key = (worker.name.clone(), span.start(), span.end());
            let completed = routes
                .iter()
                .filter_map(|(&route, entries)| entries.contains(&key).then_some(route))
                .collect::<Vec<_>>();
            let [route] = completed.as_slice() else {
                panic!("{layout} {operand}: exactly one completed worker route: {completed:?}");
            };
            assert!(
                matches!(
                    *route,
                    "refine" | "compatibility" | "legacy-no-refine-entry"
                ),
                "unexpected completed route: {route}"
            );
            if operand == "element" {
                assert_eq!(*route, "refine", "known factory element-return control");
            }
            // The formal-return route is measured, not declared in advance.
            println!(
                "factory-array-return\t{layout}\t{operand}\t{route}\t{}\t{}\t{}",
                worker.name,
                span.start(),
                span.end()
            );
        }
    }
}
