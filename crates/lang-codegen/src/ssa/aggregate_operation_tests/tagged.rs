//! Complete tagged construction/projection/drop positive and negative cases.

use super::*;

#[test]
fn tagged_payload_construction_place_and_recursive_drop_form_one_linear_flow() {
    let origin = origin();
    let mut program = Program::default();
    let module_id = program.add_module("tagged_flow");
    let module = program.module_mut(module_id).expect("module must exist");
    let resource = module.intern_type(SsaTypeKind::Opaque {
        name: "TaggedResource".to_owned(),
        ownership: Ownership::MoveOnly,
    });
    let payload_ty = module
        .add_aggregate_type("Event.Some.payload", vec![resource])
        .expect("payload must be valid");
    let tagged = module
        .add_tagged_union_type("Event", vec![payload_ty])
        .expect("tagged union must be valid");
    let (function_id, entry, parameters) =
        add_function(module, "tagged", &[resource], Vec::new(), &origin);
    let resource = parameters[0];
    let function = module
        .function_mut(function_id)
        .expect("function must exist");
    let payload_value = value(
        append(
            function,
            entry,
            Operation::AggregateConstruct {
                aggregate: payload_ty,
                fields: vec![resource],
            },
            vec![EntityType::Value(payload_ty)],
            &origin,
        )
        .1[0],
    );
    let tagged_value = value(
        append(
            function,
            entry,
            Operation::TaggedConstruct {
                tagged,
                variant: 0,
                payload: payload_value,
            },
            vec![EntityType::Value(tagged)],
            &origin,
        )
        .1[0],
    );
    append(
        function,
        entry,
        Operation::TaggedPayloadPlace {
            owner: tagged_value,
            variant: 0,
        },
        vec![EntityType::Place(payload_ty)],
        &origin,
    );
    append(
        function,
        entry,
        Operation::Drop {
            owner: tagged_value,
        },
        Vec::new(),
        &origin,
    );
    terminate(function, entry, &origin);

    verify_program(&program).expect("valid tagged owner flow must verify");
    let rendered = render_program(&program);
    assert_diagnostic!(rendered.contains("tagged.construct"), "{rendered}");
    assert_diagnostic!(rendered.contains("tagged.payload_place"), "{rendered}");
}

#[test]
fn tagged_operations_reject_out_of_range_case_and_wrong_payload_type() {
    let origin = origin();
    let mut program = Program::default();
    let module_id = program.add_module("invalid_tagged");
    let module = program.module_mut(module_id).expect("module must exist");
    let integer = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });
    let expected_payload = module
        .add_aggregate_type("Expected.payload", vec![integer])
        .expect("payload must be valid");
    let wrong_payload = module
        .add_aggregate_type("Wrong.payload", Vec::new())
        .expect("payload must be valid");
    let tagged = module
        .add_tagged_union_type("Expected", vec![expected_payload])
        .expect("tagged union must be valid");
    let (function_id, entry, parameters) = add_function(
        module,
        "invalid_tagged",
        &[wrong_payload, tagged],
        Vec::new(),
        &origin,
    );
    let payload = parameters[0];
    let tagged_owner = parameters[1];
    let function = module
        .function_mut(function_id)
        .expect("function must exist");
    let (wrong_construct, _) = append(
        function,
        entry,
        Operation::TaggedConstruct {
            tagged,
            variant: 0,
            payload,
        },
        vec![EntityType::Value(tagged)],
        &origin,
    );
    let (wrong_case, _) = append(
        function,
        entry,
        Operation::TaggedPayloadPlace {
            owner: tagged_owner,
            variant: 1,
        },
        vec![EntityType::Place(expected_payload)],
        &origin,
    );
    terminate(function, entry, &origin);

    let errors = errors(&program);
    for instruction in [wrong_construct, wrong_case] {
        assert!(has_error_at(&errors, instruction, |kind| matches!(
            kind,
            VerifyErrorKind::OperationContract { .. }
        )));
    }
}

#[test]
fn shared_tagged_payload_requires_exact_case_and_true_edge() {
    for (guard_variant, on_true, valid) in [(0, true, true), (1, true, false), (0, false, false)] {
        let origin = origin();
        let mut program = Program::default();
        let module_id = program.add_module("borrowed_tagged");
        let module = program.module_mut(module_id).unwrap();
        let int = module.intern_type(SsaTypeKind::Integer {
            bits: 32,
            signed: true,
        });
        let boolean = module.intern_type(SsaTypeKind::Boolean);
        let payload = module
            .add_aggregate_type("First.payload", vec![int])
            .unwrap();
        let other = module
            .add_aggregate_type("Second.payload", vec![int])
            .unwrap();
        let tagged = module
            .add_tagged_union_type("Cases", vec![payload, other])
            .unwrap();
        let id = module
            .add_function("inspect_case", vec![], origin.clone())
            .unwrap();
        let function = module.function_mut(id).unwrap();
        let shared = |target| EntityType::Loan {
            kind: crate::ssa::model::LoanKind::Shared,
            target,
        };
        let guard = function
            .add_block(vec![shared(tagged)], origin.clone())
            .unwrap();
        let project = function
            .add_block(vec![shared(tagged)], origin.clone())
            .unwrap();
        let skip = function
            .add_block(vec![shared(tagged)], origin.clone())
            .unwrap();
        let loan = |block| {
            let EntityId::Loan(loan) = function.block(block).unwrap().parameters[0] else {
                panic!("expected shared block parameter")
            };
            loan
        };
        let guard_loan = loan(guard);
        let project_loan = loan(project);
        let skip_loan = loan(skip);
        let tag = value(
            append(
                function,
                guard,
                Operation::BorrowedTaggedDiscriminant { source: guard_loan },
                vec![EntityType::Value(int)],
                &origin,
            )
            .1[0],
        );
        let expected = value(
            append(
                function,
                guard,
                Operation::Constant(crate::ssa::model::ScalarConstant::Integer(guard_variant)),
                vec![EntityType::Value(int)],
                &origin,
            )
            .1[0],
        );
        let condition = value(
            append(
                function,
                guard,
                Operation::Compare {
                    operator: crate::ssa::model::ComparisonOperator::Equal,
                    left: tag,
                    right: expected,
                },
                vec![EntityType::Value(boolean)],
                &origin,
            )
            .1[0],
        );
        let edge = |target| crate::ssa::model::Edge {
            target,
            arguments: vec![EntityId::Loan(guard_loan)],
        };
        function
            .set_terminator(
                guard,
                TerminatorKind::Conditional {
                    condition,
                    when_true: edge(if on_true { project } else { skip }),
                    when_false: edge(if on_true { skip } else { project }),
                },
                origin.clone(),
            )
            .unwrap();
        let (derive, results) = append(
            function,
            project,
            Operation::SharedTaggedPayloadLoan {
                base: project_loan,
                variant: 0,
            },
            vec![shared(payload)],
            &origin,
        );
        let EntityId::Loan(child) = results[0] else {
            panic!("expected derived loan")
        };
        append(
            function,
            project,
            Operation::BorrowEnd { loan: child },
            vec![],
            &origin,
        );
        for (block, loan) in [(project, project_loan), (skip, skip_loan)] {
            append(
                function,
                block,
                Operation::BorrowEnd { loan },
                vec![],
                &origin,
            );
            terminate(function, block, &origin);
        }
        if valid {
            verify_program(&program).expect("exact source and true case edge must verify");
        } else {
            assert!(has_error_at(&errors(&program), derive, |kind| matches!(
                kind,
                VerifyErrorKind::OperationContract {
                    reason: "shared tagged payload requires the exact true discriminant edge"
                }
            )));
        }
    }
}
