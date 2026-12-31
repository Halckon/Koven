//! The actual default path, not a test-only alternate lowering. The original
//! private observation remains archived in its measured candidate; this test
//! uses a genuine same-analysis sealed source receipt, actual SSA and LLVM.
use super::{physical_certificate::check_real_candidate_and_mutations, *};
use crate::ssa::{
    model::{EntityId, Operation, ScalarConstant},
    unit_lower_test_support::{analyze, parsed},
    verify::{VerifyErrorKind, VerifyLocation, verify_program},
};
use lang_frontend::{
    name_resolution::SourceUnitInput,
    ownership_checking::owned_compilation_unit_view,
    source::SourceMap,
    type_checking::{complete_compilation_unit_types, standard_environments},
};

const CASES: [&str; 4] = [
    "fun main(): Unit { var n = 0; val w = { n = 1 }; val x = { w() }; x() }",
    r#"fun main(): Unit { var n = 0; val w = { n += 1; println("${n}") }; val x = { w(); w() }; x() }"#,
    "fun main() { var number = 7; val write = { number = 11 }; val run = { write(); write() }; run() }",
    r#"fun main() { var number = 7; val write = { number += 3; println("${number}") }; val run = { write() }; run() }"#,
];

#[test]
fn ordinary_nested_writer_uses_certified_refine_and_rejects_actual_mutations() {
    for rooted in [false, true] {
        for text in CASES {
            let mut sources = SourceMap::new();
            let (source, file) = parsed(&mut sources, "ordinary-writer-wrapper.ko", text);
            let inputs = [if rooted {
                SourceUnitInput::new("root", "ordinary-writer-wrapper.ko", source, &file)
            } else {
                SourceUnitInput::memory_document(source, &file)
            }];
            let (env, types) = standard_environments();
            let (names, typed, owned) = analyze(&sources, &inputs, &env, &types);
            let entry = names
                .names()
                .index()
                .declarations()
                .iter()
                .find(|decl| decl.name() == "main")
                .unwrap()
                .id();
            let final_types =
                complete_compilation_unit_types(&sources, &inputs, &names, &types, typed.types())
                    .unwrap()
                    .to_owned_receipt();
            let view =
                owned_compilation_unit_view(&sources, &inputs, &names, &types, &typed, &owned)
                    .unwrap();
            // Raw ordinary products without the same-analysis final receipt
            // cannot select the new scoped plan.
            let denied = crate::ssa::unit_lower::lower_owned_unit_with_entry(&view, entry);
            assert!(
                matches!(denied,Err(error) if error.kind==LoweringErrorKind::UnsupportedNode),
                "uncertified handoff must stay closed: {text}"
            );
            let view = view.with_final_types(&final_types).unwrap();
            let idx = Index::new(&view).unwrap();
            let source_plan = nominate(&idx, entry).unwrap();
            let (result, routes) = crate::ssa::refine::observe_routing(|| {
                crate::ssa::unit_lower::lower_owned_unit_with_entry(&view, entry)
            });
            let (mut program, host_id) =
                result.expect("ordinary prepared source must emit and pass final verifier");
            let module = program.module(host_id.module()).unwrap();
            let host = module.function(host_id).unwrap();
            let receipt = host
                .narrow_writer
                .as_ref()
                .expect("source-qualified actual receipt")
                .clone();
            let (plan, physical) = receipt.test_parts();
            assert_eq!(
                plan,
                &super::physical_certificate::SourceTape::from_plan(&source_plan).unwrap()
            );
            assert_eq!(physical.host, host_id);
            for id in [host_id, physical.writer_thunk, physical.wrapper_thunk] {
                let function = module.function(id).unwrap();
                assert!(
                    routes.contains(&function.name),
                    "actual Refine route for {}: {routes:?}",
                    function.name
                );
            }
            check_real_candidate_and_mutations(module, plan, physical);
            verify_program(&program).expect("independent final verifier");
            crate::llvm::render_verified_program_with_entry(&program, host_id)
                .expect("actual LLVM adapter");

            let formation = {
                let host = program
                    .module(host_id.module())
                    .unwrap()
                    .function(host_id)
                    .unwrap();
                let entity = host.entity(EntityId::Value(physical.wrapper)).unwrap();
                let crate::ssa::model::Definition::InstructionResult { instruction, .. } =
                    entity.definition
                else {
                    panic!("actual wrapper formation");
                };
                instruction
            };
            // A structurally identical actual model with no source receipt
            // must still hit the original generic capture prohibition.
            let stored = program
                .module_mut(host_id.module())
                .unwrap()
                .function_mut(host_id)
                .unwrap()
                .narrow_writer
                .take()
                .unwrap();
            let errors = verify_program(&program)
                .expect_err("bare nested exclusive capture still forbidden");
            assert!(
                errors.errors.iter().any(|error| error.location
                    == VerifyLocation::Instruction(formation)
                    && error.kind
                        == VerifyErrorKind::OperationContract {
                            reason: "a closure with exclusive captures cannot be captured"
                        }),
                "{errors:?}"
            );
            program
                .module_mut(host_id.module())
                .unwrap()
                .function_mut(host_id)
                .unwrap()
                .narrow_writer = Some(stored);

            // Same-typed, actual emitted root initializer corruption is not a
            // generic SSA type violation, but must invalidate the source receipt.
            let original = {
                let row = &mut program
                    .module_mut(host_id.module())
                    .unwrap()
                    .function_mut(host_id)
                    .unwrap()
                    .instructions[0];
                let Operation::Constant(ScalarConstant::Integer(old)) = row.operation else {
                    panic!("root literal");
                };
                std::mem::replace(
                    &mut row.operation,
                    Operation::Constant(ScalarConstant::Integer(old.wrapping_add(1))),
                )
            };
            let errors = verify_program(&program)
                .expect_err("wrong actual source initializer invalidates certificate");
            assert!(errors.errors.iter().any(|error|error.location==VerifyLocation::Function(host_id)
                && error.kind==VerifyErrorKind::OperationContract{reason:"nested writer requires an exact source and complete synchronous capture certificate"}),"{errors:?}");
            program
                .module_mut(host_id.module())
                .unwrap()
                .function_mut(host_id)
                .unwrap()
                .instructions[0]
                .operation = original;

            // Wrong same-function root identity in the receipt is independently
            // rejected even when the real instruction graph is unmodified.
            let mut wrong = physical;
            wrong.held = physical.root;
            program
                .module_mut(host_id.module())
                .unwrap()
                .function_mut(host_id)
                .unwrap()
                .narrow_writer =
                Some(super::physical_certificate::Receipt::new(&source_plan, wrong).unwrap());
            let errors = verify_program(&program).expect_err("wrong source-held receipt rejected");
            assert!(errors.errors.iter().any(|error|error.location==VerifyLocation::Function(host_id)
                && error.kind==VerifyErrorKind::OperationContract{reason:"nested writer requires an exact source and complete synchronous capture certificate"}),"{errors:?}");
            program
                .module_mut(host_id.module())
                .unwrap()
                .function_mut(host_id)
                .unwrap()
                .narrow_writer = Some(receipt);
            verify_program(&program).expect("restored original model");
            let duplicate = program
                .module(host_id.module())
                .unwrap()
                .function(host_id)
                .unwrap()
                .narrow_writer
                .as_ref()
                .unwrap()
                .clone();
            program
                .module_mut(host_id.module())
                .unwrap()
                .function_mut(physical.writer_thunk)
                .unwrap()
                .narrow_writer = Some(duplicate);
            let errors = verify_program(&program)
                .expect_err("second model receipt violates singleton source contract");
            assert!(errors.errors.iter().any(|error|error.location==VerifyLocation::Function(host_id)
                && error.kind==VerifyErrorKind::OperationContract{reason:"nested writer requires an exact source and complete synchronous capture certificate"}),"{errors:?}");
            program
                .module_mut(host_id.module())
                .unwrap()
                .function_mut(physical.writer_thunk)
                .unwrap()
                .narrow_writer = None;
            verify_program(&program).expect("one exact source receipt restored");
        }
    }
}

#[test]
fn ordinary_neighbor_writer_shapes_still_have_no_certificate() {
    for text in [
        "fun main() { var n = 0; val w = { n = 1 }; val x = { w(); w(); w() }; x() }",
        "fun main() { var n = 0; val w = { n += 1 }; val x = { w(); w() }; x(); println(\"z\") }",
        "fun main() { var n = 0; val w = { n += 1 }; val x = { w(); w() }; x() }",
    ] {
        let mut sources = SourceMap::new();
        let (source, file) = parsed(&mut sources, "ordinary-writer-negative.ko", text);
        let inputs = [SourceUnitInput::memory_document(source, &file)];
        let (env, types) = standard_environments();
        let (names, typed, owned) = analyze(&sources, &inputs, &env, &types);
        let entry = names
            .names()
            .index()
            .declarations()
            .iter()
            .find(|decl| decl.name() == "main")
            .unwrap()
            .id();
        let final_types =
            complete_compilation_unit_types(&sources, &inputs, &names, &types, typed.types())
                .unwrap()
                .to_owned_receipt();
        let view = owned_compilation_unit_view(&sources, &inputs, &names, &types, &typed, &owned)
            .unwrap()
            .with_final_types(&final_types)
            .unwrap();
        assert!(
            prepare(&view, entry).unwrap().is_none(),
            "unapproved source shape: {text}"
        );
        let denied = crate::ssa::unit_lower::lower_owned_unit_with_entry(&view, entry);
        assert!(
            matches!(denied,Err(error) if error.kind==LoweringErrorKind::UnsupportedNode),
            "generic gate must stay closed: {text}"
        );
    }
}
