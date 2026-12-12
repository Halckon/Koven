//! Verify forwarding a shared resource receiver preserves its entry loan.
use super::*;

fn assert_routes(provider: &str, caller: &str, entry: &str) {
    for split in [false, true] {
        let mut sources = SourceMap::new();
        let caller_text = if split {
            format!("package p\n{caller}")
        } else {
            format!("package p\n{provider}\n{caller}")
        };
        let (app_id, app) = parsed(&mut sources, "p/main.ko", &caller_text);
        let mut inputs = vec![SourceUnitInput::new("root", "p/main.ko", app_id, &app)];
        let provider_text = format!("package p\n{provider}");
        let separate = split.then(|| parsed(&mut sources, "p/provider.ko", &provider_text));
        if let Some((id, file)) = &separate {
            inputs.push(SourceUnitInput::new("root", "p/provider.ko", *id, file));
        }
        let (names_env, types_env) = standard_environments();
        let (names, typed, owned) = analyze(&sources, &inputs, &names_env, &types_env);
        let entry_id = declaration(&names, "p", entry);
        let (program, routed) = observe_routing(|| {
            lower_scalar_unit_with_entry(
                &sources, &inputs, &names, &types_env, &typed, &owned, entry_id,
            )
        });
        let (program, _) = program.expect("the ordinary path must still lower");
        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program(&program).unwrap();
        let prefix = format!("koven.p.{entry}.d");
        assert!(
            program.modules[0]
                .functions
                .iter()
                .any(|f| f.name.starts_with(&prefix))
        );
        if entry == "peek" {
            use crate::ssa::model::EntityId;
            let function = program.modules[0]
                .functions
                .iter()
                .find(|f| f.name.starts_with(&prefix))
                .unwrap();
            let [EntityId::Loan(parent)] = function
                .block(function.entry_block().unwrap())
                .unwrap()
                .parameters
                .as_slice()
            else {
                panic!("one imported receiver loan");
            };
            let ops: Vec<_> = function
                .instructions
                .iter()
                .map(|row| &row.operation)
                .collect();
            let [
                Operation::DirectCall {
                    callee,
                    receiver: Some(EntityId::Loan(receiver)),
                    arguments,
                },
            ] = ops.as_slice()
            else {
                panic!("forward one loan without begin, end or drop: {ops:?}");
            };
            assert_eq!(receiver, parent);
            assert!(arguments.is_empty());
            assert!(
                program.modules[0]
                    .functions
                    .iter()
                    .any(|f| f.id == *callee && f.name.contains(".TcpStream.fd.s"))
            );
        }
        assert!(
            routed.iter().any(|name| name.starts_with(&prefix)),
            "{entry}, split={split}: {routed:?}"
        );
    }
}

#[test]
fn c5_borrowed_resource_receiver_refines_on_the_imported_loan() {
    let provider = include_str!("../../../tests/fixtures/net0_c5/borrowed_receiver_provider.ko");
    let caller = include_str!("../../../tests/fixtures/net0_c5/borrowed_receiver_caller.ko");
    assert_routes(provider, caller, "peek");
    assert_routes(provider, caller, "fieldPeek");
}
