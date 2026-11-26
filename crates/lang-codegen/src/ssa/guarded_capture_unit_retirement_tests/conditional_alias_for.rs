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

#[test]
fn exact_original_invariant_callable_reuses_same_named_binding_through_provider() {
    const SOURCE: &str = "fun read(xs: List<Int>) {}\nfun run(own xs: List<Int>, own ys: List<Int>, flag: Boolean, flags: List<Boolean>) {
            var f: () -> Unit = if (flag) ({ read(xs) }) else ({ read(ys) })
            for (_ in flags) { val invoked = f() }
            val used = f()
        }";
    check_retained_provider(SOURCE, false);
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
