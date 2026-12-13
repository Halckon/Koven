//! Verify the actual Refine route and direct-call/drop order in ordinary Unit.
use super::*;
use crate::ssa::model::EntityId;
use lang_frontend::ownership_checking::{UnitDropPoint, UnitDropTarget};

#[test]
fn c5_unused_result_local_refines_with_two_exact_asap_drops() {
    const PROVIDER: &str =
        include_str!("../../../tests/fixtures/c5_unused_result_local/provider.ko");
    const CALLER: &str = include_str!("../../../tests/fixtures/c5_unused_result_local/caller.ko");
    for split in [false, true] {
        let mut sources = SourceMap::new();
        let caller_text = if split {
            format!("package p\n{CALLER}")
        } else {
            format!("package p\n{PROVIDER}\n{CALLER}")
        };
        let (app_id, app) = parsed(&mut sources, "p/main.ko", &caller_text);
        let mut inputs = vec![SourceUnitInput::new("root", "p/main.ko", app_id, &app)];
        let provider = split.then(|| {
            parsed(
                &mut sources,
                "p/provider.ko",
                &format!("package p\n{PROVIDER}"),
            )
        });
        if let Some((id, file)) = &provider {
            inputs.push(SourceUnitInput::new("root", "p/provider.ko", *id, file));
        }
        let (result_id, result) = parsed(
            &mut sources,
            "result.ko",
            include_str!("../../../../lang-std/koven/core/result.ko"),
        );
        inputs.push(SourceUnitInput::new(
            "std",
            "koven/core/result.ko",
            result_id,
            &result,
        ));
        let (mut names_env, types_env) = standard_environments();
        names_env
            .authorize_builtin_source(&sources, result_id)
            .unwrap();
        let (names, typed, owned) = analyze(&sources, &inputs, &names_env, &types_env);
        let mut planned = owned
            .ownership()
            .drops()
            .iter()
            .filter(|fact| fact.value_origin().source_id() == app_id)
            .filter_map(|fact| {
                let (UnitDropPoint::AfterStatement(statement), UnitDropTarget::Named(symbol)) =
                    (fact.point(), fact.target())
                else {
                    return None;
                };
                match sources.slice(fact.value_origin()).ok()? {
                    name @ ("first" | "second") => Some((name, statement, symbol)),
                    _ => None,
                }
            });
        let (first, first_statement, first_symbol) = planned.next().expect("first planned drop");
        let (second, second_statement, second_symbol) =
            planned.next().expect("second planned drop");
        assert!(planned.next().is_none());
        assert_eq!((first, second), ("first", "second"));
        assert_ne!(first_statement, second_statement);
        assert_ne!(first_symbol, second_symbol);

        let entry_id = declaration(&names, "p", "main");
        let (program, routed) = observe_routing(|| {
            lower_scalar_unit_with_entry(
                &sources, &inputs, &names, &types_env, &typed, &owned, entry_id,
            )
        });
        let (program, entry) = program.expect("strict ordinary lowering");
        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program(&program).unwrap();
        let module = program.module(entry.module()).unwrap();
        let function = module.function(entry).unwrap();
        assert!(routed.contains(&function.name), "split={split}: {routed:?}");
        let provider = module
            .functions
            .iter()
            .find(|f| f.name.starts_with("koven.p.run.d"))
            .expect("the actual provider");
        let calls: Vec<_> = function
            .instructions
            .iter()
            .enumerate()
            .filter_map(|(index, inst)| {
                if !matches!(inst.operation, Operation::DirectCall { callee, .. } if callee == provider.id) {
                    return None;
                }
                let [EntityId::Value(owner)] = inst.results.as_slice() else {
                    panic!("one owned Result per call")
                };
                Some((index, *owner))
            })
            .collect();
        let drops: Vec<_> = function
            .instructions
            .iter()
            .enumerate()
            .filter_map(|(index, inst)| match inst.operation {
                Operation::Drop { owner } => Some((index, owner)),
                _ => None,
            })
            .collect();
        let [(first_call, first_value), (second_call, second_value)] = calls.as_slice() else {
            panic!("expected two provider calls: {calls:?}")
        };
        let [(first_drop, first_owner), (second_drop, second_owner)] = drops.as_slice() else {
            panic!("expected two Result drops: {drops:?}")
        };
        assert_ne!(first_value, second_value);
        assert_eq!((first_value, second_value), (first_owner, second_owner));
        assert!(first_call < first_drop && first_drop < second_call && second_call < second_drop);
    }
}
