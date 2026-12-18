//! Quarantined syntax exploration only: no core sessions, facts, End events or authority.
use super::*;
use crate::{lexer::lex, parser::parse_file, source::SourceMap};

fn probe(source: &str) -> (bool, bool) {
    let mut sources = SourceMap::new();
    let id = sources.add_source("two-source-shape.ko", source).unwrap();
    let lexed = lex(&sources, id).unwrap();
    assert!(lexed.diagnostics().is_empty());
    let parsed = parse_file(&sources, &lexed).unwrap();
    assert!(parsed.diagnostics().is_empty());
    let (loop_id, body) = parsed
        .ast()
        .statements()
        .iter()
        .find_map(|(id, node)| {
            if let Statement::While { body, .. } = node.payload() {
                Some((id, *body))
            } else {
                None
            }
        })
        .unwrap();
    // These syntax-only callbacks deliberately confer no typed/ownership authority.
    // Fixture names are unique; actual checker adapters must use resolved symbol identities.
    let resolve = |name| {
        let span = match name {
            Name::Reference(span) | Name::Declaration(NameMarker::Present(span)) => span,
            _ => return None,
        };
        sources.slice(span).ok()
    };
    let text = |id| {
        sources
            .slice(parsed.ast().expressions().get(id).unwrap().span())
            .unwrap()
    };
    let parameter = |id, boolean| {
        if boolean {
            text(id) == "choose"
        } else {
            matches!(text(id), "left" | "right")
        }
    };
    let call = |id, initializer| {
        let Expression::Call { callee, .. } = parsed.ast().expressions().get(id).unwrap().payload()
        else {
            return false;
        };
        text(*callee) == if initializer { "view" } else { "consume" }
    };
    let checks = (
        |id| matches!(text(id), "remaining" | "rounds" | "0" | "1" | "remaining-1"),
        |id| text(id) == "rounds",
        |id, expected: &str| text(id) == expected,
    );
    let old = selection(&parsed, loop_id, body, resolve, parameter, call, checks).is_some();
    let candidate = select::<_, true>(&parsed, loop_id, body, resolve, parameter, call, checks);
    if let Some(selected) = &candidate {
        assert_eq!(selected.first.root, "left");
        assert_eq!(selected.second.as_ref().unwrap().root, "right");
        assert_ne!(selected.first.body, selected.second.as_ref().unwrap().body);
        assert!(selected.counter.is_some());
        assert!(selected.exit.is_none() && selected.conditional.is_none());
    }
    (old, candidate.is_some())
}

const SOURCE: &str = "fun view(source:String):borrow String from source=source\nfun consume(item:String):Unit {}\nfun run(left:String,right:String,rounds:Int,choose:Boolean):Unit {var remaining=rounds;while(remaining>0){if(choose){borrow val a=view(left);consume(a)}else{borrow val b=view(right);consume(b);consume(b)};remaining=remaining-1}}";

#[test]
fn distinct_source_counter_syntax_stays_outside_production_selection() {
    assert_eq!(probe(SOURCE), (false, true));
    assert_eq!(
        probe(&SOURCE.replace("view(right)", "view(left)")),
        (true, false)
    );
    assert_eq!(
        probe(&SOURCE.replace("remaining=remaining-1", "remaining=remaining-2")),
        (false, false)
    );
    assert_eq!(
        probe(&SOURCE.replace("remaining=remaining-1", "break")),
        (false, false)
    );
    assert_eq!(
        probe(
            &SOURCE
                .replace("remaining>0", "choose")
                .replace(";remaining=remaining-1", "")
        ),
        (false, false)
    );
    assert_eq!(
        probe(&SOURCE.replace("consume(b);consume(b)", "consume(b);return")),
        (false, false)
    );
}

#[test]
fn distinct_source_candidate_publishes_no_counter_authority() {
    use crate::{
        name_resolution::{
            SourceUnitInput, index_compilation_unit, resolve_compilation_unit_names,
        },
        ownership_checking::check_compilation_unit_ownership,
        type_checking::{check_compilation_unit_types, standard_environments},
    };
    // v0.94 起两种源码都由通用 R-loop 接受（SPEC-1021）；只有同源的计数分支取得 no-carry
    // 证明权限，异源候选不发布。
    for (source, candidate) in [
        (SOURCE.to_owned(), false),
        (SOURCE.replace("view(right)", "view(left)"), true),
    ] {
        let mut sources = SourceMap::new();
        let id = sources.add_source("unit-candidate.ko", source).unwrap();
        let lexed = lex(&sources, id).unwrap();
        let parsed = parse_file(&sources, &lexed).unwrap();
        assert!(lexed.diagnostics().is_empty() && parsed.diagnostics().is_empty());
        for input in [
            SourceUnitInput::new("root", "unit-candidate.ko", id, &parsed),
            SourceUnitInput::memory_document(id, &parsed),
        ] {
            let inputs = [input];
            let (environment, types) = standard_environments();
            let index = index_compilation_unit(&sources, &inputs).unwrap();
            let names = resolve_compilation_unit_names(&sources, &inputs, &index, &environment)
                .unwrap()
                .validate()
                .unwrap();
            let typed = check_compilation_unit_types(&sources, &inputs, &names, &types)
                .unwrap()
                .validate()
                .unwrap();
            let analyze = || {
                check_compilation_unit_ownership(&sources, &inputs, &names, &types, &typed).unwrap()
            };
            #[cfg(feature = "loan-observation-test-support")]
            let products = {
                use crate::ownership_checking::{legacy_ownership_eq, with_loan_observation};
                let observed = with_loan_observation(true, analyze);
                let unobserved = with_loan_observation(false, analyze);
                assert!(legacy_ownership_eq(&observed, &unobserved));
                [observed, unobserved]
            };
            #[cfg(not(feature = "loan-observation-test-support"))]
            let products = [analyze()];
            for owned in products {
                assert!(owned.diagnostics().is_empty());
                assert!(owned.no_carry_loops().is_empty());
                assert!(owned.no_carry_branches().is_empty());
                assert_eq!(
                    owned.no_carry_counter_branches().len(),
                    usize::from(candidate)
                );
                if candidate {
                    let fact = &owned.no_carry_counter_branches()[0];
                    assert!(owned.owns_no_carry_counter_branch(fact));
                    assert!(!owned.owns_no_carry_branch(fact.pair()));
                    assert_eq!(
                        fact.pair().arms()[0].source(),
                        fact.pair().arms()[1].source()
                    );
                    assert_ne!(
                        fact.pair().arms()[0].binding(),
                        fact.pair().arms()[1].binding()
                    );
                } else {
                    // 异源分支的两个借用局部仍按通用规则发布，只是不取得计数分支证明。
                    assert_eq!(owned.borrow_results().bindings().len(), 2);
                }
                assert!(owned.validate().is_ok());
            }
        }
    }
}
