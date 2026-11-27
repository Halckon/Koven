use super::*;

const PRIOR_CAPTURE_SOURCE: &str = "fun run(flags: List<Int>) { var g: move () -> Unit = move {}\nvar f: move () -> Unit = move {}\nfor (_ in flags) { block { f = move { g() } }\ng = move {} }\nval used = f() }";

#[test]
fn unit_prior_callable_capture_must_restore_its_source_for_the_next_round() {
    use lang_frontend::{
        ownership_checking::{ClosureCaptureEffect, ClosureCaptureMode, UnitClosureCaptureSource},
        type_checking::UnitExpressionId,
    };

    let without_reset = PRIOR_CAPTURE_SOURCE.replace("\ng = move {} }", " }");
    for (text, restored) in [
        (PRIOR_CAPTURE_SOURCE, true),
        (without_reset.as_str(), false),
    ] {
        with_iteration_unit_evidence(text, |sources, parsed, unit, owned| {
            assert!(owned.deferred().is_empty(), "{:?}", owned.deferred());
            let moved_use = text.find("g()").unwrap();
            if restored {
                assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
                assert_eq!(owned.iterations().len(), 1);
                let capture = parsed
                    .ast()
                    .expressions()
                    .iter()
                    .find_map(|(id, node)| {
                        (sources.slice(node.span()) == Ok("move { g() }"))
                            .then_some(UnitExpressionId::new(unit, id))
                    })
                    .unwrap();
                let captures = owned.captures_of(capture).collect::<Vec<_>>();
                let [fact] = captures.as_slice() else {
                    panic!("one real moved callable capture");
                };
                let UnitClosureCaptureSource::Symbol(source) = fact.source() else {
                    panic!("g must be its actual outer binding");
                };
                assert_eq!(source.source_unit(), unit);
                assert_eq!(fact.mode(), ClosureCaptureMode::Owned);
                assert_eq!(fact.effect(), ClosureCaptureEffect::Move);
                assert_eq!(fact.reference_span().start(), moved_use);
                assert_eq!(sources.slice(fact.reference_span()), Ok("g"));
                assert!(owned.clone().validate().is_ok());
            } else {
                let [diagnostic] = owned.diagnostics() else {
                    panic!(
                        "one actual move on the next iteration: {:?}",
                        owned.diagnostics()
                    );
                };
                assert_eq!(diagnostic.code().to_string(), "L0131");
                assert_eq!(diagnostic.primary_span().start(), moved_use);
                assert_eq!(sources.slice(diagnostic.primary_span()), Ok("g"));
                assert!(owned.iterations().is_empty());
                assert!(owned.captures().is_empty());
                assert!(owned.drops().is_empty());
                assert!(owned.clone().validate().is_err());
            }
        });
    }
}
