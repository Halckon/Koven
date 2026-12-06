//! The typed SSA contract for consuming an intrinsic Box.

use super::{
    super::model::{ModelError, PlaceAccess},
    *,
};

#[test]
fn box_unbox_requires_intrinsic_origin_and_the_exact_payload() {
    for (intrinsic, wrong_payload) in [(true, false), (false, false), (true, true)] {
        let origin = origin();
        let mut program = Program::default();
        let module_id = program.add_module("box_unbox");
        let module = program.module_mut(module_id).unwrap();
        let types = add_types(module);
        // A nominal owner can share the intrinsic-looking name and exact layout.
        let shell = if intrinsic {
            module.declare_box_owner("Box#u0")
        } else {
            module.declare_heap_owner("Box#u0")
        }
        .unwrap();
        module.define_heap_owner(shell, types.point).unwrap();
        let result_type = if wrong_payload {
            module
                .add_aggregate_type("SameShape", vec![types.integer])
                .unwrap()
        } else {
            types.point
        };
        let (id, entry, parameters) =
            add_function(module, "unbox", &[types.point], vec![result_type], &origin);
        let function = module.function_mut(id).unwrap();
        let (_, allocation) = append(
            function,
            entry,
            Operation::HeapAllocate {
                owner: shell,
                payload: parameters[0],
            },
            vec![EntityType::Value(shell)],
            &origin,
        );
        let (unbox, extracted) = append(
            function,
            entry,
            Operation::BoxUnbox {
                owner: value(allocation[0]),
            },
            vec![EntityType::Value(result_type)],
            &origin,
        );
        function
            .set_terminator(
                entry,
                TerminatorKind::Return {
                    values: vec![value(extracted[0])],
                },
                origin.clone(),
            )
            .unwrap();
        if intrinsic && !wrong_payload {
            verify_program(&program).unwrap();
        } else {
            assert!(has_error_at(&errors(&program), unbox, |kind| matches!(
                kind,
                VerifyErrorKind::OperationContract { .. }
            )));
        }
    }
}

#[test]
fn box_unbox_requires_an_available_owner_and_invalidates_its_payload_place() {
    let origin = origin();
    let mut program = Program::default();
    let module_id = program.add_module("box_unbox");
    let module = program.module_mut(module_id).unwrap();
    let types = add_types(module);
    let shell = module.declare_box_owner("Box").unwrap();
    module.define_heap_owner(shell, types.point).unwrap();
    let (id, entry, parameters) = add_function(module, "unbox", &[shell], vec![], &origin);
    let owner = parameters[0];
    let function = module.function_mut(id).unwrap();
    let (_, payload) = append(
        function,
        entry,
        Operation::HeapPayloadPlace { owner },
        vec![EntityType::Place(types.point)],
        &origin,
    );
    let payload = place(payload[0]);
    let (_, loan) = append(
        function,
        entry,
        Operation::BorrowBegin {
            place: payload,
            kind: LoanKind::Shared,
        },
        vec![EntityType::Loan {
            kind: LoanKind::Shared,
            target: types.point,
        }],
        &origin,
    );
    let EntityId::Loan(loan) = loan[0] else {
        panic!("expected a payload loan");
    };
    let (unbox_borrowed, _) = append(
        function,
        entry,
        Operation::BoxUnbox { owner },
        vec![EntityType::Value(types.point)],
        &origin,
    );
    append(
        function,
        entry,
        Operation::BorrowEnd { loan },
        vec![],
        &origin,
    );
    append(
        function,
        entry,
        Operation::BoxUnbox { owner },
        vec![EntityType::Value(types.point)],
        &origin,
    );
    let (read_after_unbox, _) = append(
        function,
        entry,
        Operation::Read {
            source: PlaceAccess::Place(payload),
        },
        vec![EntityType::Value(types.point)],
        &origin,
    );
    let (drop_after_unbox, _) = append(function, entry, Operation::Drop { owner }, vec![], &origin);
    terminate(function, entry, &origin);

    let failures = errors(&program);
    assert!(has_error_at(&failures, unbox_borrowed, |kind| matches!(
        kind,
        VerifyErrorKind::OwnerLoanConflict { .. }
    )));
    assert!(has_error_at(&failures, read_after_unbox, |kind| matches!(
        kind,
        VerifyErrorKind::PlaceUnavailable { .. }
    )));
    assert!(has_error_at(&failures, drop_after_unbox, |kind| matches!(
        kind,
        VerifyErrorKind::ValueUnavailable { .. }
    )));
}

#[test]
fn box_unbox_cannot_use_a_box_loan_as_a_value() {
    let origin = origin();
    let mut program = Program::default();
    let module_id = program.add_module("box_unbox");
    let module = program.module_mut(module_id).unwrap();
    let types = add_types(module);
    let shell = module.declare_box_owner("Box").unwrap();
    module.define_heap_owner(shell, types.point).unwrap();
    let id = module
        .add_function("borrowed", vec![], origin.clone())
        .unwrap();
    let function = module.function_mut(id).unwrap();
    let entry = function
        .add_block(
            vec![EntityType::Loan {
                kind: LoanKind::Shared,
                target: shell,
            }],
            origin.clone(),
        )
        .unwrap();
    let EntityId::Loan(loan) = function.block(entry).unwrap().parameters[0] else {
        panic!("expected a borrowed Box parameter");
    };
    let fake_owner = ValueId {
        function: loan.function(),
        index: loan.index(),
    };
    assert!(matches!(
        function.append_instruction(
            entry,
            Operation::BoxUnbox { owner: fake_owner },
            vec![EntityType::Value(types.point)],
            origin,
        ),
        Err(ModelError::UnknownEntity { .. })
    ));
}

#[test]
fn box_unbox_shell_cannot_register_a_nominal_deinit() {
    let origin = origin();
    let mut program = Program::default();
    let module_id = program.add_module("box_unbox");
    let module = program.module_mut(module_id).unwrap();
    let types = add_types(module);
    let shell = module.declare_box_owner("Box").unwrap();
    module.define_heap_owner(shell, types.point).unwrap();
    let receiver = EntityType::Loan {
        kind: LoanKind::Shared,
        target: shell,
    };
    let deinit = module
        .add_instance_function("Box.deinit", receiver, vec![], origin.clone())
        .unwrap();
    let function = module.function_mut(deinit).unwrap();
    let entry = function.add_block(vec![receiver], origin.clone()).unwrap();
    terminate(function, entry, &origin);
    assert_eq!(
        module.set_deinit(shell, deinit),
        Err(ModelError::InvalidDeinit {
            owner: shell,
            function: deinit
        })
    );
    module.deinits.insert(shell, deinit);
    assert!(
        errors(&program)
            .iter()
            .any(|error| matches!(error.kind, VerifyErrorKind::InvalidTypeDefinition { .. }))
    );
}

#[test]
fn box_unbox_releases_an_empty_payload_shell_without_reading_memory() {
    let origin = origin();
    let mut program = Program::default();
    let module_id = program.add_module("box_unbox");
    let module = program.module_mut(module_id).unwrap();
    let payload = module.add_aggregate_type("Empty", vec![]).unwrap();
    let shell = module.declare_box_owner("Box").unwrap();
    module.define_heap_owner(shell, payload).unwrap();
    let (id, entry, parameters) = add_function(module, "unbox", &[shell], vec![payload], &origin);
    let function = module.function_mut(id).unwrap();
    let (_, extracted) = append(
        function,
        entry,
        Operation::BoxUnbox {
            owner: parameters[0],
        },
        vec![EntityType::Value(payload)],
        &origin,
    );
    function
        .set_terminator(
            entry,
            TerminatorKind::Return {
                values: vec![value(extracted[0])],
            },
            origin,
        )
        .unwrap();

    let llvm = crate::llvm::render_verified_program(&program).unwrap();
    assert!(!llvm.contains("load "), "{llvm}");
    assert_eq!(llvm.matches("call void @free(").count(), 1, "{llvm}");
    assert!(!llvm.contains("@malloc"), "{llvm}");
}
