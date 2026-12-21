use crate::test_support::diagnostics::assert_text_eq;
use lang_frontend::{
    name_resolution::SourceUnitInput,
    ownership_checking::{UnitDropPoint, UnitDropTarget},
    source::{SourceId, SourceMap},
    type_checking::standard_environments,
};

use super::{
    LoweringErrorKind,
    model::{Definition, EntityId, Operation, ScalarConstant, TerminatorKind},
    render::render_program,
    unit_lower::lower_scalar_unit_with_entry,
    unit_lower_test_support::{analyze, declaration, parsed},
};

#[test]
fn lowers_cross_package_generic_alias_call_to_deterministic_verified_ssa() {
    let mut sources = SourceMap::new();
    let (provider_source, provider) = parsed(
        &mut sources,
        "p/provider.ko",
        "package p\nfun <T> identity(own input: T): T = input",
    );
    let (consumer_source, consumer) = parsed(
        &mut sources,
        "q/consumer.ko",
        "package q\nimport p.identity as id\nfun entry(): Int = id(7)",
    );
    let inputs = [
        SourceUnitInput::new("root", "p/provider.ko", provider_source, &provider),
        SourceUnitInput::new("root", "q/consumer.ko", consumer_source, &consumer),
    ];
    let reversed = [inputs[1], inputs[0]];
    let (name_environment, type_environment) = standard_environments();
    let (names, typed, owned) = analyze(&sources, &inputs, &name_environment, &type_environment);
    let entry = declaration(&names, "q", "entry");

    let (forward, forward_entry) = lower_scalar_unit_with_entry(
        &sources,
        &inputs,
        &names,
        &type_environment,
        &typed,
        &owned,
        entry,
    )
    .expect("cross-package unit lowers to verified SSA");
    let (backward, backward_entry) = lower_scalar_unit_with_entry(
        &sources,
        &reversed,
        &names,
        &type_environment,
        &typed,
        &owned,
        entry,
    )
    .expect("input permutation lowers identically");

    assert_text_eq!(render_program(&forward), render_program(&backward));
    let module = &forward.modules[0];
    assert_eq!(module.functions.len(), 2);
    assert_eq!(
        module.functions[forward_entry.index()].name,
        "koven.q.entry.d1"
    );
    assert_eq!(
        backward.modules[0].functions[backward_entry.index()].name,
        "koven.q.entry.d1"
    );
    assert!(
        module.functions[0]
            .name
            .starts_with("koven.p.identity.d0.t")
    );
    assert_eq!(
        module
            .functions
            .iter()
            .flat_map(|function| function.instructions.iter())
            .filter(|instruction| matches!(instruction.operation, Operation::DirectCall { .. }))
            .count(),
        1
    );
}

mod direct_resource_abi;

fn for_each_abi01_order(
    entry: &str,
    mut check: impl FnMut(&SourceMap, &[SourceUnitInput<'_>], [SourceId; 2]),
) {
    let mut sources = SourceMap::new();
    let (app_id, app) = parsed(&mut sources, "app/Entry.ko", entry);
    let (left_id, left) = parsed(
        &mut sources,
        "left/Dispatch.ko",
        include_str!("../../tests/fixtures/abi01_same_basename_generics/left-src/left/Dispatch.ko"),
    );
    let (right_id, right) = parsed(
        &mut sources,
        "right/Dispatch.ko",
        include_str!(
            "../../tests/fixtures/abi01_same_basename_generics/right-src/right/Dispatch.ko"
        ),
    );
    let inputs = [
        SourceUnitInput::new("app-src", "app/Entry.ko", app_id, &app),
        SourceUnitInput::new("left-src", "left/Dispatch.ko", left_id, &left),
        SourceUnitInput::new("right-src", "right/Dispatch.ko", right_id, &right),
    ];
    for order in [inputs, [inputs[2], inputs[1], inputs[0]]] {
        check(&sources, &order, [left_id, right_id]);
    }
}

#[test]
fn same_basename_generic_calls_keep_targets_and_value_abi_in_both_unit_orders() {
    use super::model::{EntityType, SsaTypeKind};
    use crate::abi::{ArgumentAbi, CallResult, CallSitePlan, FnAbiPlan, ParamAbi, ResultAbi};

    let (environment, types) = standard_environments();
    let entry =
        include_str!("../../tests/fixtures/abi01_same_basename_generics/app-src/app/Entry.ko");
    for_each_abi01_order(entry, |sources, order, [left_id, right_id]| {
        let (names, typed, owned) = analyze(sources, order, &environment, &types);
        let main = declaration(&names, "app", "main");
        let (lowered, routed) = super::refine::observe_routing(|| {
            lower_scalar_unit_with_entry(sources, order, &names, &types, &typed, &owned, main)
        });
        let (program, entry) = lowered.expect("valid generic calls");
        super::verify::verify_program(&program).unwrap();
        let module = program.module(entry.module()).unwrap();
        let caller = module.function(entry).unwrap();
        // A set of four instances would still pass if the two same-width callees were swapped.
        let mut calls = Vec::new();
        for row in &caller.instructions {
            let Operation::DirectCall {
                callee,
                receiver,
                arguments,
            } = &row.operation
            else {
                continue;
            };
            assert!(receiver.is_none());
            let target = module.function(*callee).unwrap();
            assert!(routed.contains(&target.name));
            let Ok(abi) = FnAbiPlan::koven_native(module, target) else {
                panic!("verified target has a native ABI");
            };
            let ([ParamAbi::Value { entity, ty }], ResultAbi::Value(ret)) =
                (abi.parameters.as_slice(), abi.result)
            else {
                panic!("one direct value parameter and result");
            };
            assert_eq!(target.blocks[0].parameters, [EntityId::Value(*entity)]);
            assert_eq!(*ty, ret);
            let Some(SsaTypeKind::Integer { bits, signed: true }) = module.type_kind(*ty) else {
                panic!("signed Int or Long");
            };
            let ([EntityId::Value(arg)], [EntityId::Value(out)]) =
                (arguments.as_slice(), row.results.as_slice())
            else {
                panic!("one actual value and result");
            };
            let Ok(call) = CallSitePlan::direct(&abi, arguments, &[*out]) else {
                panic!("matching direct call");
            };
            assert!(matches!(call.operands().next(), Some(Ok(ArgumentAbi::Value(v))) if v == *arg));
            assert!(matches!(call.result, CallResult::Value(v) if v == *out));
            assert_eq!(
                caller.entity(EntityId::Value(*out)).unwrap().ty,
                EntityType::Value(ret)
            );
            let input = caller.entity(EntityId::Value(*arg)).unwrap();
            assert_eq!(input.ty, EntityType::Value(*ty));
            let Definition::InstructionResult { instruction, .. } = input.definition else {
                panic!("argument is a literal");
            };
            let Operation::Constant(ScalarConstant::Integer(value)) =
                caller.instruction(instruction).unwrap().operation
            else {
                panic!("integer argument");
            };
            let site = sources.slice(row.origin.span()).unwrap();
            calls.push((site, target.origin.span().source_id(), *bits, value));
        }
        assert_eq!(
            calls,
            [
                ("fromLeft<Int>(17)", left_id, 32, 17),
                ("fromRight<Int>(23)", right_id, 32, 23),
                ("fromRight<Long>(4294967297L)", right_id, 64, 4_294_967_297),
                ("fromLeft<Long>(8589934593L)", left_id, 64, 8_589_934_593),
            ]
        );
        super::range_lowering_tests::local_control::support::run_unmodified(
            &program,
            entry,
            "abi01",
            include_bytes!("../../tests/fixtures/abi01_same_basename_generics/expected.stdout"),
        );
    });
}

#[test]
fn package_identity_keeps_same_named_functions_distinct_and_dead_body_unlowered() {
    let mut sources = SourceMap::new();
    let (left_source, left) = parsed(
        &mut sources,
        "left/provider.ko",
        "package left\nfun answer(): Int = 1",
    );
    let (right_source, right) = parsed(
        &mut sources,
        "right/provider.ko",
        "package right\nfun answer(): Int = 2",
    );
    let (entry_source, entry_file) = parsed(
        &mut sources,
        "main/entry.ko",
        "package main\nfun entry(): Int = left.answer()",
    );
    let inputs = [
        SourceUnitInput::new("root", "left/provider.ko", left_source, &left),
        SourceUnitInput::new("root", "right/provider.ko", right_source, &right),
        SourceUnitInput::new("root", "main/entry.ko", entry_source, &entry_file),
    ];
    let (name_environment, type_environment) = standard_environments();
    let (names, typed, owned) = analyze(&sources, &inputs, &name_environment, &type_environment);

    let (program, _) = lower_scalar_unit_with_entry(
        &sources,
        &inputs,
        &names,
        &type_environment,
        &typed,
        &owned,
        declaration(&names, "main", "entry"),
    )
    .expect("reachable package function lowers");
    let names = program.modules[0]
        .functions
        .iter()
        .map(|function| function.name.as_str())
        .collect::<Vec<_>>();
    assert_eq!(names.len(), 2);
    assert!(
        names
            .iter()
            .any(|name| name.starts_with("koven.left.answer.d"))
    );
    assert!(
        names
            .iter()
            .any(|name| name.starts_with("koven.main.entry.d"))
    );
    assert!(!names.iter().any(|name| name.contains("right.answer")));
}

#[test]
fn moves_a_string_across_files_and_drops_the_callee_owner_once() {
    let mut sources = SourceMap::new();
    let (provider_source, provider) = parsed(
        &mut sources,
        "p/provider.ko",
        "package p\nfun consume(own input: String): Unit {}",
    );
    let (consumer_source, consumer) = parsed(
        &mut sources,
        "q/consumer.ko",
        "package q\n\
         fun entry(): Unit {\n\
             val message = \"hello\"\n\
             val consumed = p.consume(message)\n\
         }",
    );
    let inputs = [
        SourceUnitInput::new("root", "p/provider.ko", provider_source, &provider),
        SourceUnitInput::new("root", "q/consumer.ko", consumer_source, &consumer),
    ];
    let (name_environment, type_environment) = standard_environments();
    let (names, typed, owned) = analyze(&sources, &inputs, &name_environment, &type_environment);

    let (program, _) = lower_scalar_unit_with_entry(
        &sources,
        &inputs,
        &names,
        &type_environment,
        &typed,
        &owned,
        declaration(&names, "q", "entry"),
    )
    .expect("MoveOnly String delivery lowers to verified SSA");
    let operations = program.modules[0]
        .functions
        .iter()
        .flat_map(|function| function.instructions.iter())
        .map(|instruction| &instruction.operation)
        .collect::<Vec<_>>();
    assert_eq!(
        operations
            .iter()
            .filter(|operation| matches!(operation, Operation::StringLiteral { .. }))
            .count(),
        1
    );
    assert_eq!(
        operations
            .iter()
            .filter(|operation| matches!(operation, Operation::DirectCall { .. }))
            .count(),
        1
    );
    assert_eq!(
        operations
            .iter()
            .filter(|operation| matches!(operation, Operation::Drop { .. }))
            .count(),
        1,
        "callee owns and drops the moved String exactly once"
    );
}

#[test]
fn explicit_return_transfers_a_cross_file_string_result_without_drop() {
    let mut sources = SourceMap::new();
    let (provider_source, provider) = parsed(
        &mut sources,
        "p/provider.ko",
        "package p\nfun produce(): String = \"kept\"",
    );
    let (consumer_source, consumer) = parsed(
        &mut sources,
        "q/consumer.ko",
        "package q\nfun entry(): String { return p.produce() }",
    );
    let inputs = [
        SourceUnitInput::new("root", "p/provider.ko", provider_source, &provider),
        SourceUnitInput::new("root", "q/consumer.ko", consumer_source, &consumer),
    ];
    let (name_environment, type_environment) = standard_environments();
    let (names, typed, owned) = analyze(&sources, &inputs, &name_environment, &type_environment);

    let (program, entry) = lower_scalar_unit_with_entry(
        &sources,
        &inputs,
        &names,
        &type_environment,
        &typed,
        &owned,
        declaration(&names, "q", "entry"),
    )
    .expect("explicit return transfers the String owner");
    assert_eq!(
        program.modules[0]
            .functions
            .iter()
            .flat_map(|function| function.instructions.iter())
            .filter(|instruction| matches!(instruction.operation, Operation::Drop { .. }))
            .count(),
        0,
        "returned owners must not be dropped in either callable"
    );
    assert_eq!(
        program.modules[0].functions[entry.index()]
            .blocks
            .iter()
            .filter_map(|block| block.terminator.as_ref())
            .filter(|terminator| matches!(
                terminator.kind,
                super::model::TerminatorKind::Return { .. }
            ))
            .count(),
        1
    );
}

#[test]
fn conditional_early_return_transfers_one_string_owner_on_each_cfg_path() {
    let mut sources = SourceMap::new();
    let (provider_source, provider) = parsed(
        &mut sources,
        "p/provider.ko",
        "package p\n\
         fun choose(own flag: Boolean, own text: String): String {\n\
             if (flag) { return text }\n\
             return text\n\
         }",
    );
    let (consumer_source, consumer) = parsed(
        &mut sources,
        "q/consumer.ko",
        "package q\nfun entry(): String = p.choose(true, \"kept\")",
    );
    let inputs = [
        SourceUnitInput::new("root", "p/provider.ko", provider_source, &provider),
        SourceUnitInput::new("root", "q/consumer.ko", consumer_source, &consumer),
    ];
    let reversed = [inputs[1], inputs[0]];
    let (name_environment, type_environment) = standard_environments();
    let (names, typed, owned) = analyze(&sources, &inputs, &name_environment, &type_environment);
    let entry = declaration(&names, "q", "entry");

    let (forward, _) = lower_scalar_unit_with_entry(
        &sources,
        &inputs,
        &names,
        &type_environment,
        &typed,
        &owned,
        entry,
    )
    .expect("conditional owner paths lower to verified SSA");
    let (backward, _) = lower_scalar_unit_with_entry(
        &sources,
        &reversed,
        &names,
        &type_environment,
        &typed,
        &owned,
        entry,
    )
    .expect("input permutation preserves conditional SSA");
    assert_text_eq!(render_program(&forward), render_program(&backward));
    let provider = forward.modules[0]
        .functions
        .iter()
        .find(|function| function.name.starts_with("koven.p.choose.d"))
        .expect("provider function exists");
    assert_eq!(
        provider
            .blocks
            .iter()
            .filter_map(|block| block.terminator.as_ref())
            .filter(|terminator| matches!(
                terminator.kind,
                super::model::TerminatorKind::Conditional { .. }
            ))
            .count(),
        1
    );
    assert_eq!(
        provider
            .blocks
            .iter()
            .filter_map(|block| block.terminator.as_ref())
            .filter(|terminator| matches!(
                terminator.kind,
                super::model::TerminatorKind::Return { .. }
            ))
            .count(),
        2,
        "both mutually exclusive owner paths return exactly once"
    );
}

#[test]
fn implicit_else_drops_an_owner_not_consumed_on_that_path() {
    let mut sources = SourceMap::new();
    let (provider_source, provider) = parsed(
        &mut sources,
        "p/provider.ko",
        "package p\n\
         fun sink(own input: String): Unit {}\n\
         fun discard(own flag: Boolean, own text: String): Unit {\n\
             val outerCopy = flag\n\
             if (flag) {\n\
                 val branchCopy = outerCopy\n\
                 block { val done = sink(text) }\n\
             }\n\
         }",
    );
    let (consumer_source, consumer) = parsed(
        &mut sources,
        "q/consumer.ko",
        "package q\nfun entry(): Unit { val done = p.discard(true, \"drop\") }",
    );
    let inputs = [
        SourceUnitInput::new("root", "p/provider.ko", provider_source, &provider),
        SourceUnitInput::new("root", "q/consumer.ko", consumer_source, &consumer),
    ];
    let (name_environment, type_environment) = standard_environments();
    let (names, typed, owned) = analyze(&sources, &inputs, &name_environment, &type_environment);
    assert!(owned.ownership().drops().iter().any(|fact| {
        matches!(fact.point(), UnitDropPoint::BranchExit { branch: 1, .. })
            && matches!(fact.target(), UnitDropTarget::Named(_))
            && sources
                .slice(fact.value_origin())
                .is_ok_and(|name| name == "text")
    }));

    let (program, _) = lower_scalar_unit_with_entry(
        &sources,
        &inputs,
        &names,
        &type_environment,
        &typed,
        &owned,
        declaration(&names, "q", "entry"),
    )
    .expect("each conditional path discharges the String owner before the merge");
    assert_eq!(
        program.modules[0]
            .functions
            .iter()
            .flat_map(|function| function.instructions.iter())
            .filter(|instruction| matches!(instruction.operation, Operation::Drop { .. }))
            .count(),
        2,
        "then transfers to the callee while the implicit else drops at the branch exit"
    );
}

#[test]
fn explicit_else_normal_paths_merge_after_each_moves_the_owner() {
    let mut sources = SourceMap::new();
    let (provider_source, provider) = parsed(
        &mut sources,
        "p/provider.ko",
        "package p\n\
         fun sink(own input: String): Unit {}\n\
         fun route(own flag: Boolean, own text: String): Unit {\n\
             if (flag) {\n\
                 val left = sink(text)\n\
             } else {\n\
                 val right = sink(text)\n\
             }\n\
         }",
    );
    let (consumer_source, consumer) = parsed(
        &mut sources,
        "q/consumer.ko",
        "package q\nfun entry(): Unit { val done = p.route(true, \"drop\") }",
    );
    let inputs = [
        SourceUnitInput::new("root", "p/provider.ko", provider_source, &provider),
        SourceUnitInput::new("root", "q/consumer.ko", consumer_source, &consumer),
    ];
    let (name_environment, type_environment) = standard_environments();
    let (names, typed, owned) = analyze(&sources, &inputs, &name_environment, &type_environment);

    let (program, _) = lower_scalar_unit_with_entry(
        &sources,
        &inputs,
        &names,
        &type_environment,
        &typed,
        &owned,
        declaration(&names, "q", "entry"),
    )
    .expect("both normal branches transfer the owner before a verified merge");
    let route = program.modules[0]
        .functions
        .iter()
        .find(|function| function.name.starts_with("koven.p.route.d"))
        .expect("route function exists");
    assert_eq!(
        route
            .blocks
            .iter()
            .filter_map(|block| block.terminator.as_ref())
            .filter(|terminator| matches!(
                terminator.kind,
                super::model::TerminatorKind::Conditional { .. }
            ))
            .count(),
        1
    );
    assert_eq!(
        program.modules[0]
            .functions
            .iter()
            .flat_map(|function| function.instructions.iter())
            .filter(|instruction| matches!(instruction.operation, Operation::Drop { .. }))
            .count(),
        1,
        "only sink owns a drop; neither caller branch retains the transferred String"
    );
}

#[test]
fn copyable_value_if_merges_results_deterministically_across_files() {
    let mut sources = SourceMap::new();
    let (provider_source, provider) = parsed(
        &mut sources,
        "p/provider.ko",
        "package p\n\
         fun use(own selected: Int, own carried: Int): Int = selected\n\
         fun select(own flag: Boolean, own carried: Int): Int =\n\
             use(if (flag) 1 else 2, carried)",
    );
    let (consumer_source, consumer) = parsed(
        &mut sources,
        "q/consumer.ko",
        "package q\nfun entry(): Int = p.select(false, 9)",
    );
    let inputs = [
        SourceUnitInput::new("root", "p/provider.ko", provider_source, &provider),
        SourceUnitInput::new("root", "q/consumer.ko", consumer_source, &consumer),
    ];
    let reversed = [inputs[1], inputs[0]];
    let (name_environment, type_environment) = standard_environments();
    let (names, typed, owned) = analyze(&sources, &inputs, &name_environment, &type_environment);
    let entry = declaration(&names, "q", "entry");

    let (forward, _) = crate::ssa::with_per_family_lowering(|| {
        lower_scalar_unit_with_entry(
            &sources,
            &inputs,
            &names,
            &type_environment,
            &typed,
            &owned,
            entry,
        )
    })
    .expect("copyable value if lowers to verified SSA");
    let (backward, _) = crate::ssa::with_per_family_lowering(|| {
        lower_scalar_unit_with_entry(
            &sources,
            &reversed,
            &names,
            &type_environment,
            &typed,
            &owned,
            entry,
        )
    })
    .expect("input permutation preserves value-if SSA");
    assert_text_eq!(render_program(&forward), render_program(&backward));
    let select = forward.modules[0]
        .functions
        .iter()
        .find(|function| function.name.starts_with("koven.p.select.d"))
        .expect("select function exists");
    let edges = select
        .blocks
        .iter()
        .filter_map(|block| match block.terminator.as_ref()?.kind {
            TerminatorKind::Branch(ref edge) => Some(edge),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(edges.len(), 2, "both value branches must feed the merge");
    for edge in edges {
        assert_eq!(edge.arguments.len(), 3, "result, flag, carried");
        let EntityId::Value(result) = edge.arguments[0] else {
            panic!("value-if result slot must contain a value")
        };
        let Definition::InstructionResult { instruction, .. } = select
            .entity(EntityId::Value(result))
            .expect("result entity exists")
            .definition
        else {
            panic!("the first edge argument must be the branch result")
        };
        assert!(matches!(
            select
                .instruction(instruction)
                .expect("result instruction")
                .operation,
            Operation::Constant(ScalarConstant::Integer(1 | 2))
        ));
        assert!(edge.arguments[1..].iter().all(|argument| matches!(
            select.entity(*argument).expect("binding argument").definition,
            Definition::BlockParameter { .. }
        )));
    }
}

#[test]
fn generic_copyable_value_if_uses_the_concrete_instance_type() {
    let mut sources = SourceMap::new();
    let (provider_source, provider) = parsed(
        &mut sources,
        "p/provider.ko",
        "package p\n\
         fun <T : Copyable> select(\n\
             own flag: Boolean,\n\
             own left: T,\n\
             own right: T\n\
         ): T = if (flag) left else right",
    );
    let (consumer_source, consumer) = parsed(
        &mut sources,
        "q/consumer.ko",
        "package q\nfun entry(): Int = p.select(true, 1, 2)",
    );
    let inputs = [
        SourceUnitInput::new("root", "p/provider.ko", provider_source, &provider),
        SourceUnitInput::new("root", "q/consumer.ko", consumer_source, &consumer),
    ];
    let (name_environment, type_environment) = standard_environments();
    let (names, typed, owned) = analyze(&sources, &inputs, &name_environment, &type_environment);

    let (program, _) = lower_scalar_unit_with_entry(
        &sources,
        &inputs,
        &names,
        &type_environment,
        &typed,
        &owned,
        declaration(&names, "q", "entry"),
    )
    .expect("the generic value-if gate must use the concrete Int instance");
    assert!(
        program.modules[0]
            .functions
            .iter()
            .any(|function| function.name.starts_with("koven.p.select.d")
                && function.name.contains(".t2"))
    );
}

#[test]
fn exhaustive_boolean_when_lowers_reversed_entries_deterministically() {
    let mut sources = SourceMap::new();
    let (provider_source, provider) = parsed(
        &mut sources,
        "p/provider.ko",
        "package p\n\
         fun select(own flag: Boolean): Int = when (flag) {\n\
             false -> 2\n\
             true -> 1\n\
         }",
    );
    let (consumer_source, consumer) = parsed(
        &mut sources,
        "q/consumer.ko",
        "package q\nfun entry(): Int = p.select(true)",
    );
    let inputs = [
        SourceUnitInput::new("root", "p/provider.ko", provider_source, &provider),
        SourceUnitInput::new("root", "q/consumer.ko", consumer_source, &consumer),
    ];
    let reversed = [inputs[1], inputs[0]];
    let (name_environment, type_environment) = standard_environments();
    let (names, typed, owned) = analyze(&sources, &inputs, &name_environment, &type_environment);
    let entry = declaration(&names, "q", "entry");

    let (forward, _) = lower_scalar_unit_with_entry(
        &sources,
        &inputs,
        &names,
        &type_environment,
        &typed,
        &owned,
        entry,
    )
    .expect("exhaustive Boolean when lowers to verified SSA");
    let (backward, _) = lower_scalar_unit_with_entry(
        &sources,
        &reversed,
        &names,
        &type_environment,
        &typed,
        &owned,
        entry,
    )
    .expect("input permutation preserves Boolean-when SSA");
    assert_text_eq!(render_program(&forward), render_program(&backward));
    let select = forward.modules[0]
        .functions
        .iter()
        .find(|function| function.name.starts_with("koven.p.select.d"))
        .expect("select function exists");
    let conditional = select
        .blocks
        .iter()
        .filter_map(|block| block.terminator.as_ref())
        .find_map(|terminator| match &terminator.kind {
            TerminatorKind::Conditional {
                when_true,
                when_false,
                ..
            } => Some((when_true, when_false)),
            _ => None,
        })
        .expect("select has one Boolean conditional");
    let branch_constant = |target| {
        select
            .block(target)
            .expect("conditional target belongs to select")
            .instructions
            .iter()
            .filter_map(|instruction| select.instruction(*instruction))
            .find_map(|instruction| match instruction.operation {
                Operation::Constant(ScalarConstant::Integer(value)) => Some(value),
                _ => None,
            })
            .expect("when entry materializes its integer result")
    };
    assert_eq!(branch_constant(conditional.0.target), 1);
    assert_eq!(branch_constant(conditional.1.target), 2);
}

#[test]
fn reversed_boolean_when_preserves_branch_exit_index_for_owner_drop() {
    let mut sources = SourceMap::new();
    let (provider_source, provider) = parsed(
        &mut sources,
        "p/provider.ko",
        "package p\n\
         fun sink(own input: String): Unit {}\n\
         fun route(own flag: Boolean, own text: String): Unit {\n\
             when (flag) {\n\
                 false -> { val moved = sink(text) }\n\
                 true -> {}\n\
             }\n\
         }",
    );
    let (consumer_source, consumer) = parsed(
        &mut sources,
        "q/consumer.ko",
        "package q\nfun entry(): Unit { val done = p.route(false, \"moved\") }",
    );
    let inputs = [
        SourceUnitInput::new("root", "p/provider.ko", provider_source, &provider),
        SourceUnitInput::new("root", "q/consumer.ko", consumer_source, &consumer),
    ];
    let (name_environment, type_environment) = standard_environments();
    let (names, typed, owned) = analyze(&sources, &inputs, &name_environment, &type_environment);
    assert!(owned.ownership().drops().iter().any(|fact| {
        matches!(fact.point(), UnitDropPoint::BranchExit { branch: 1, .. })
            && matches!(fact.target(), UnitDropTarget::Named(_))
            && sources
                .slice(fact.value_origin())
                .is_ok_and(|name| name == "text")
    }));

    let (program, _) = lower_scalar_unit_with_entry(
        &sources,
        &inputs,
        &names,
        &type_environment,
        &typed,
        &owned,
        declaration(&names, "q", "entry"),
    )
    .expect("Boolean-when paths consume or drop the owner before merging");
    assert_eq!(
        program.modules[0]
            .functions
            .iter()
            .flat_map(|function| function.instructions.iter())
            .filter(|instruction| matches!(instruction.operation, Operation::Drop { .. }))
            .count(),
        2,
        "sink drops the false-path argument and original entry 1 drops on the true path"
    );
}

#[test]
fn subjectless_when_lowers_to_verified_ssa() {
    let mut sources = SourceMap::new();
    let (provider_source, provider) = parsed(
        &mut sources,
        "p/provider.ko",
        "package p\n\
         fun select(own first: Boolean, own second: Boolean): Int = when {\n\
             first -> 1\n\
             second -> 2\n\
             else -> 3\n\
         }",
    );
    let (consumer_source, consumer) = parsed(
        &mut sources,
        "q/consumer.ko",
        "package q\nfun entry(): Int = p.select(true, false)",
    );
    let inputs = [
        SourceUnitInput::new("root", "p/provider.ko", provider_source, &provider),
        SourceUnitInput::new("root", "q/consumer.ko", consumer_source, &consumer),
    ];
    let (name_environment, type_environment) = standard_environments();
    let (names, typed, owned) = analyze(&sources, &inputs, &name_environment, &type_environment);

    let (program, _) = lower_scalar_unit_with_entry(
        &sources,
        &inputs,
        &names,
        &type_environment,
        &typed,
        &owned,
        declaration(&names, "q", "entry"),
    )
    .expect("subjectless Boolean chain lowers to verified SSA");
    let select = program.modules[0]
        .functions
        .iter()
        .find(|function| function.name.starts_with("koven.p.select.d"))
        .expect("select function exists");
    assert_eq!(
        select
            .blocks
            .iter()
            .filter_map(|block| block.terminator.as_ref())
            .filter(|terminator| matches!(terminator.kind, TerminatorKind::Conditional { .. }))
            .count(),
        2,
        "each subjectless condition is evaluated once"
    );
}

#[test]
fn value_if_with_one_diverging_branch_returns_the_normal_result() {
    let mut sources = SourceMap::new();
    let (provider_source, provider) = parsed(
        &mut sources,
        "p/provider.ko",
        "package p\n\
         fun select(own flag: Boolean): Int {\n\
             val selected = if (flag) { return 7 } else 9\n\
             return selected\n\
         }",
    );
    let (consumer_source, consumer) = parsed(
        &mut sources,
        "q/consumer.ko",
        "package q\nfun entry(): Int = p.select(false)",
    );
    let inputs = [
        SourceUnitInput::new("root", "p/provider.ko", provider_source, &provider),
        SourceUnitInput::new("root", "q/consumer.ko", consumer_source, &consumer),
    ];
    let (name_environment, type_environment) = standard_environments();
    let (names, typed, owned) = analyze(&sources, &inputs, &name_environment, &type_environment);

    let (program, _) = lower_scalar_unit_with_entry(
        &sources,
        &inputs,
        &names,
        &type_environment,
        &typed,
        &owned,
        declaration(&names, "q", "entry"),
    )
    .expect("Nothing branch does not require a synthetic result");
    let select = program.modules[0]
        .functions
        .iter()
        .find(|function| function.name.starts_with("koven.p.select.d"))
        .expect("select function exists");
    assert_eq!(
        select
            .blocks
            .iter()
            .filter_map(|block| block.terminator.as_ref())
            .filter(|terminator| matches!(
                terminator.kind,
                super::model::TerminatorKind::Return { .. }
            ))
            .count(),
        2
    );
}

#[test]
fn path_specific_outer_owner_move_on_break_remains_an_explicit_boundary() {
    let mut sources = SourceMap::new();
    let (source, parsed) = parsed(
        &mut sources,
        "p/main.ko",
        "package p\n\
         fun sink(own input: String): Unit {}\n\
         fun run(own flag: Boolean, own text: String): Unit {\n\
             while (flag) {\n\
                 val done = sink(text)\n\
                 break\n\
             }\n\
         }\n\
         fun entry(): Unit { val done = run(true, \"moved\") }",
    );
    let inputs = [SourceUnitInput::new("root", "p/main.ko", source, &parsed)];
    let (name_environment, type_environment) = standard_environments();
    let (names, typed, owned) = analyze(&sources, &inputs, &name_environment, &type_environment);

    let error = match lower_scalar_unit_with_entry(
        &sources,
        &inputs,
        &names,
        &type_environment,
        &typed,
        &owned,
        declaration(&names, "p", "entry"),
    ) {
        Ok(_) => panic!("path-specific outer owner state must not publish invalid SSA"),
        Err(error) => error,
    };
    assert_eq!(error.kind, LoweringErrorKind::UnsupportedNode);
    assert!(error.span.is_some());
}
