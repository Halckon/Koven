//! Verify independently qualified method targets with caller and class in separate sources.
use super::*;

#[test]
fn distinct_receiver_methods_dispatch_across_a_reordered_unit() {
    let mut sources = SourceMap::new();
    let (library_id, library) = unit_lower_test_support::parsed(
        &mut sources,
        "library/Node.ko",
        "package library\npublic class Node { fun touch(): Int = 1; fun other(): Int = 2 }",
    );
    let (app_id, app) = unit_lower_test_support::parsed(
        &mut sources,
        "app/Main.ko",
        "package app\nimport library.Node\nfun run(node: Node): Unit { node.touch(); node.other() }\nfun entry(): Unit { val node = Node(); run(node) }",
    );
    let (environment, types) = standard_environments();
    for reverse in [false, true] {
        let mut inputs = [
            SourceUnitInput::new("app", "app/Main.ko", app_id, &app),
            SourceUnitInput::new("library", "library/Node.ko", library_id, &library),
        ];
        if reverse {
            inputs.reverse();
        }
        let (names, typed, owned) =
            unit_lower_test_support::analyze(&sources, &inputs, &environment, &types);
        let declaration = unit_lower_test_support::declaration(&names, "app", "entry");
        let ((program, entry), routed) = {
            let (lowered, routed) = crate::ssa::refine::observe_routing(|| {
                crate::ssa::unit_lower::lower_scalar_unit_with_entry(
                    &sources,
                    &inputs,
                    &names,
                    &types,
                    &typed,
                    &owned,
                    declaration,
                )
            });
            (lowered.unwrap(), routed)
        };
        verify_program(&program).unwrap();
        let module = &program.modules[0];
        let run = module
            .functions
            .iter()
            .find(|function| {
                let origin = function.origin.span();
                origin.source_id() == app_id
                    && sources
                        .slice(origin)
                        .is_ok_and(|text| text.starts_with("fun run("))
            })
            .expect("actual application function");
        assert!(routed.contains(&run.name));
        let block = run.block(run.entry_block().unwrap()).unwrap();
        let [EntityId::Loan(imported)] = block.parameters.as_slice() else {
            panic!("one imported entry loan")
        };
        let forwards = block
            .instructions
            .iter()
            .map(|id| run.instruction(*id).unwrap())
            .filter_map(|row| match &row.operation {
                Operation::DirectCall {
                    callee,
                    receiver,
                    arguments,
                } => {
                    assert_eq!(*receiver, Some(EntityId::Loan(*imported)));
                    assert!(arguments.is_empty());
                    let target = module.function(*callee).unwrap().origin.span();
                    assert_eq!(row.origin.span().source_id(), app_id);
                    assert_eq!(target.source_id(), library_id);
                    Some((
                        sources.slice(row.origin.span()).unwrap(),
                        sources.slice(target).unwrap(),
                    ))
                }
                Operation::BorrowBegin { .. }
                | Operation::BorrowEnd { .. }
                | Operation::Drop { .. } => {
                    panic!("borrowed caller cannot begin, end or drop its imported receiver")
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(forwards.len(), 2);
        for ((call, target), (expected_call, expected_target)) in forwards.into_iter().zip([
            ("node.touch()", "fun touch("),
            ("node.other()", "fun other("),
        ]) {
            assert_eq!(call, expected_call);
            assert!(target.starts_with(expected_target));
        }
        crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    }
}
