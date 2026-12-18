//! Ordinary sources for independently closed branch arms; no fault injection.
use lang_frontend::{
    lexer::lex,
    name_resolution::{SourceUnitInput, index_compilation_unit, resolve_compilation_unit_names},
    ownership_checking::check_compilation_unit_ownership,
    parser::parse_file,
    source::SourceMap,
    type_checking::{check_compilation_unit_types, standard_environments},
};
fn observing<T>(on: bool, run: impl FnOnce() -> T) -> T {
    #[cfg(feature = "loan-observation-test-support")]
    {
        lang_frontend::ownership_checking::with_loan_observation(on, run)
    }
    #[cfg(not(feature = "loan-observation-test-support"))]
    {
        let _ = on;
        run()
    }
}
fn check(body: &str, accepted: bool) {
    let mut sources = SourceMap::new();
    let text = format!(
        "fun view(source:String):borrow String from source=source\nfun observe(item:String):Unit {{}}\nfun run(source:String,other:String,flag:Boolean,choose:Boolean):Unit {{{body}}}"
    );
    let source = sources.add_source("arms.ko", &text).unwrap();
    let parsed = parse_file(&sources, &lex(&sources, source).unwrap()).unwrap();
    assert!(
        parsed.diagnostics().is_empty(),
        "{:?}",
        parsed.diagnostics()
    );
    let (env, types) = standard_environments();
    for on in [false, true] {
        for rooted in [false, true] {
            let inputs = [if rooted {
                SourceUnitInput::new("root", "arms.ko", source, &parsed)
            } else {
                SourceUnitInput::memory_document(source, &parsed)
            }];
            let index = index_compilation_unit(&sources, &inputs).unwrap();
            let names = resolve_compilation_unit_names(&sources, &inputs, &index, &env)
                .unwrap()
                .validate()
                .unwrap();
            let typed = check_compilation_unit_types(&sources, &inputs, &names, &types)
                .unwrap()
                .validate()
                .unwrap();
            let unit = observing(on, || {
                check_compilation_unit_ownership(&sources, &inputs, &names, &types, &typed).unwrap()
            });
            // v0.94 起 no-carry 选择域外的形状由通用 R-loop 判定（SPEC-1021）：L0164 不再是唯一的
            // 拒绝理由；有诊断时不发布任何 no-carry 证明。没有诊断时产物必须自洽，单个循环不发布证明，
            // 并列的兄弟循环中封闭的那个可以发布自己的证明。
            if !accepted {
                let diagnostics = unit.diagnostics();
                assert!(
                    diagnostics.is_empty()
                        || diagnostics.iter().any(|d| d.code().to_string() != "L0164"),
                    "{body}: {diagnostics:?}"
                );
                let facts_empty =
                    unit.no_carry_loops().is_empty() && unit.no_carry_branches().is_empty();
                if !diagnostics.is_empty() {
                    assert!(facts_empty, "{body}: failure revokes every capability");
                } else {
                    assert!(unit.clone().validate().is_ok(), "{body}");
                    assert!(
                        facts_empty || body.matches("while(").count() > 1,
                        "{body}: unsealed shape published"
                    );
                }
                continue;
            }
            assert_eq!(
                unit.diagnostics().is_empty(),
                accepted,
                "unit {body}: {:?}",
                unit.diagnostics()
            );
            assert!(
                unit.no_carry_loops().is_empty(),
                "arms must not impersonate straight loop facts"
            );
            assert_eq!(
                unit.borrow_results().bindings().len(),
                if accepted { 2 } else { 0 }
            );
            assert_eq!(
                unit.borrow_results().ends().len(),
                if accepted { 2 } else { 0 }
            );
            assert_eq!(unit.no_carry_branches().len(), usize::from(accepted));
            if accepted {
                let pair = &unit.no_carry_branches()[0];
                assert!(unit.owns_no_carry_branch(pair));
                let other_check =
                    check_compilation_unit_ownership(&sources, &inputs, &names, &types, &typed)
                        .unwrap();
                assert!(!other_check.owns_no_carry_branch(pair));
                let [left, right] = pair.arms();
                assert_eq!(left.source(), right.source());
                assert_eq!(left.loop_statement(), right.loop_statement());
                assert_ne!(left.binding(), right.binding());
                assert_ne!(left.body(), right.body());
                assert_ne!(left.initializer(), right.initializer());
                assert_ne!(left.end(), right.end());
                assert!(!left.same_identity(right));
                for arm in pair.arms() {
                    assert!(!unit.owns_no_carry_loop(arm));
                    assert_eq!(
                        unit.borrow_results()
                            .ends()
                            .iter()
                            .filter(|e| e.binding() == arm.binding() && e.point() == arm.end())
                            .count(),
                        1
                    );
                    assert_eq!(
                        unit.borrow_results()
                            .bindings()
                            .iter()
                            .filter(|b| b.binding() == arm.binding()
                                && b.initializer() == arm.initializer())
                            .count(),
                        1
                    );
                }
                assert_eq!(pair, &other_check.no_carry_branches()[0]);
            }
        }
    }
}
#[test]
fn ordinary_loop_arm_borrows_close_independently() {
    for (left, right) in [(1, 1), (1, 3), (5, 2)] {
        check(
            &format!(
                "while(flag){{if(choose){{borrow val left=view(source);{}}}else{{borrow val right=view(source);{}}}}}",
                "observe(left);".repeat(left),
                "observe(right);".repeat(right)
            ),
            true,
        );
    }
}
#[test]
fn ordinary_loop_arm_borrows_reject_unsealed_boundaries() {
    for body in [
        "while(flag){if(choose){borrow val left=view(source);observe(left)}else{borrow val right=view(other);observe(right)}}",
        "while(flag){if(choose){borrow val left=view(source);observe(left)}}",
        "while(flag){if(true){borrow val left=view(source);observe(left)}else{borrow val right=view(source);observe(right)}}",
        "while(flag){if(choose){borrow val left=view(source);observe(left);continue}else{borrow val right=view(source);observe(right)}}",
        "while(flag){if(choose){borrow val left=view(source);observe(left)}else{borrow val right=view(source);observe(right);break}}",
        "while(flag){if(choose){borrow val left=view(source);observe(left);return}else{borrow val right=view(source);observe(right)}}",
        "while(flag){if(choose){borrow val left=view(source);if(flag){observe(left)}}else{borrow val right=view(source);observe(right)}}",
        "while(flag){borrow val left=view(source);if(choose){observe(left)}else{observe(left)}}",
        "while(flag){if(choose){borrow val left=view(source);observe(left)}else{borrow val right=view(source);observe(right)};observe(source)}",
        "while(flag){while(flag){if(choose){borrow val left=view(source);observe(left)}else{borrow val right=view(source);observe(right)}}}",
        "while(flag){if(choose){borrow val left=view(source);observe(left)}else{borrow val right=view(source);observe(right)}};while(flag){borrow val later=view(source);observe(later);continue}",
    ] {
        check(body, false);
    }
}

#[test]
fn ordinary_loop_arm_finite_exit_candidates_remain_outside_selected_shape() {
    // Ordinary source changes, not producer/receipt fault injection. The current
    // mutable/conditional exit candidates remain outside the approved tail-break domain.
    for body in [
        "var again=flag;while(again){if(choose){borrow val left=view(source);observe(left)}else{borrow val right=view(source);observe(right)};again=false}",
        "var rounds=2;while(rounds>0){if(choose){borrow val left=view(source);observe(left)}else{borrow val right=view(source);observe(right)};rounds=rounds-1}",
        "while(flag){if(choose){borrow val left=view(source);observe(left)}else{borrow val right=view(source);observe(right)};if(choose){break}}",
    ] {
        check(body, false);
    }
}
