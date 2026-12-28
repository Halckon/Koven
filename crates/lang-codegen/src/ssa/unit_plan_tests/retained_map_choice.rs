//! Source-only freeze: distinct original arm tokens; no joined runtime callback.
use super::*;
use crate::ssa::lowering_support::callable_instances::CallableKey;
use lang_frontend::ownership_checking::UnitLoweringFacts;

fn original() -> &'static str {
    include_str!("../../../../lang-cli/tests/native_cli/runtime_constructor.rs")
        .split_once("const PREBOUND_MAP_CHOICE: &str = r#\"")
        .unwrap()
        .1
        .split_once("\"#;")
        .unwrap()
        .0
}

#[test]
fn retained_map_choice_freezes_exact_two_arms_without_a_single_runtime_origin() {
    let original = original();
    let renamed = original
        .replace("onLeft", "leftHandler")
        .replace("onRight", "rightHandler")
        .replace("selected", "chosen");
    let reversed = original.replace(
        "if (flag) onLeft else onRight",
        "if (flag) onRight else onLeft",
    );
    for text in [original, renamed.as_str(), reversed.as_str()] {
        for rooted in [false, true] {
            let mut sources = SourceMap::new();
            let path = "retained-map-plan.ko";
            let (source, file) = parsed(&mut sources, path, text);
            let inputs = [if rooted {
                SourceUnitInput::new("root", path, source, &file)
            } else {
                SourceUnitInput::memory_document(source, &file)
            }];
            let (name_environment, environment) = standard_environments();
            let (names, typed, owned) = analyze(&sources, &inputs, &name_environment, &environment);
            let descriptors = typed.types().map_with_values();
            assert_eq!(descriptors.len(), 3);
            let receipt = owned
                .retained_map_choice_at(descriptors[0].expression())
                .unwrap();
            let (visit, scope) = receipt.scope();
            assert_eq!(visit, declaration(&names, "visit"));
            let plan = plan(
                &sources,
                &inputs,
                &names,
                &environment,
                &typed,
                &owned,
                declaration(&names, "main"),
            );
            let source_token = |name| {
                plan.iter()
                    .find(|instance| {
                        instance.key().target()
                            == UnitCallableTarget::Declaration(declaration(&names, name))
                    })
                    .unwrap()
                    .source_token()
            };
            let caller = source_token("visit");
            let frozen = plan.callable_plan();
            let actual = frozen
                .retained_map_choice(caller, scope)
                .expect("exact ordinary receipt");
            assert_eq!(actual.receipt(), receipt);
            let tokens = actual.tokens();
            assert_ne!(tokens[0], tokens[1]);
            assert_eq!(
                frozen.borrowed_arguments(caller).collect::<BTreeSet<_>>(),
                tokens.into_iter().collect()
            );
            for (token, holder) in tokens.into_iter().zip(receipt.holders()) {
                let (_, _, formation, _, _, _) = holder.identities();
                assert!(
                    matches!(frozen.callable(token), Some(CallableKey::Lambda { owner, expression }) if *owner==caller && *expression==formation)
                );
                assert_eq!(frozen.borrowed_argument(caller, formation), Some(token));
            }
            for site in receipt.sites() {
                let call = site.call().1;
                assert_eq!(
                    owned.ownership().retained_map_choice_at(call),
                    Some(receipt)
                );
                assert!(frozen.runtime_callback(caller, call).is_none());
                assert!(
                    frozen
                        .borrowed_argument(caller, site.operands()[2])
                        .is_none()
                );
            }
            assert!(
                frozen
                    .retained_map_choice(source_token("main"), scope)
                    .is_none()
            );
            assert!(
                frozen
                    .retained_map_choice(caller, receipt.selection().1.0)
                    .is_none()
            );
        }
    }
}

#[test]
fn retained_map_choice_does_not_reserve_tokens_for_unsealed_guard() {
    let text = original().replace("if (hit)", "if (!hit)");
    assert_ne!(text, original());
    for rooted in [false, true] {
        let mut sources = SourceMap::new();
        let path = "retained-map-negative.ko";
        let (source, file) = parsed(&mut sources, path, &text);
        let inputs = [if rooted {
            SourceUnitInput::new("root", path, source, &file)
        } else {
            SourceUnitInput::memory_document(source, &file)
        }];
        let (name_environment, environment) = standard_environments();
        let (names, typed, owned) = analyze(&sources, &inputs, &name_environment, &environment);
        assert!(
            typed
                .types()
                .map_with_values()
                .iter()
                .all(|d| owned.retained_map_choice_at(d.expression()).is_none())
        );
        let error = plan_unit_instances(
            &sources,
            &inputs,
            &names,
            &environment,
            &typed,
            &owned,
            declaration(&names, "main"),
        )
        .expect_err("missing sealed retained receipt cannot freeze a joined callable");
        assert_eq!(error.kind, LoweringErrorKind::UnsupportedNode);
        assert!(error.span.is_some());
    }
}
