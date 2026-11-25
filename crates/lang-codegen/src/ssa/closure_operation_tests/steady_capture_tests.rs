//! SSA primitive only: two generations of the same physical closure, no Unit certificate.
use super::*;
use crate::ssa::verify::VerifyLocation;

#[derive(Clone, Copy)]
enum IncomingLoan {
    Selected,
    Independent,
    Retired,
}

#[test]
fn steady_closure_backedge_rebinds_the_selected_capture_loan() {
    for incoming in [
        IncomingLoan::Selected,
        IncomingLoan::Independent,
        IncomingLoan::Retired,
    ] {
        let origin = origin();
        let mut program = Program::default();
        let id = program.add_module("steady-capture");
        let module = program.module_mut(id).unwrap();
        let root_type = module.intern_type(SsaTypeKind::ZeroSized {
            name: "Backing".into(),
            ownership: Ownership::MoveOnly,
        });
        let bool_type = module.intern_type(SsaTypeKind::Boolean);
        let reference = module.add_shared_reference_type(root_type).unwrap();
        let layout = module
            .add_aggregate_type("Capture", vec![reference])
            .unwrap();
        let closure = module
            .add_concrete_closure_type(
                "Replacement",
                vec![],
                vec![],
                layout,
                vec![ClosureCaptureType {
                    mode: ClosureCaptureMode::Shared,
                    ty: root_type,
                }],
            )
            .unwrap();
        let (thunk, thunk_entry, _) =
            add_thunk(module, "replacement", layout, &[], vec![], &origin);
        module
            .function_mut(thunk)
            .unwrap()
            .set_terminator(
                thunk_entry,
                TerminatorKind::Return { values: vec![] },
                origin.clone(),
            )
            .unwrap();
        let (run, entry, parameters) =
            add_function(module, "run", &[root_type, bool_type], vec![], &origin);
        let function = module.function_mut(run).unwrap();
        let loan_type = EntityType::Loan {
            kind: LoanKind::Shared,
            target: root_type,
        };
        let parameters_for_edge = [
            EntityType::Value(root_type),
            EntityType::Value(bool_type),
            EntityType::Value(closure),
            loan_type,
        ];
        let mut new_block = || {
            let id = function
                .add_block(parameters_for_edge.to_vec(), origin.clone())
                .unwrap();
            (id, function.block(id).unwrap().parameters.clone())
        };
        let (header, header_params) = new_block();
        let (body, body_params) = new_block();
        let (exit, exit_params) = new_block();
        let begin = |function: &mut Function, block, owner| {
            let EntityId::Place(place) = function
                .append_instruction(
                    block,
                    Operation::RootPlace { owner },
                    vec![EntityType::Place(root_type)],
                    origin.clone(),
                )
                .unwrap()
                .1[0]
            else {
                panic!("actual root place")
            };
            let EntityId::Loan(loan) = function
                .append_instruction(
                    block,
                    Operation::BorrowBegin {
                        place,
                        kind: LoanKind::Shared,
                    },
                    vec![loan_type],
                    origin.clone(),
                )
                .unwrap()
                .1[0]
            else {
                panic!("actual shared borrow")
            };
            loan
        };
        let form = |function: &mut Function, block, loan| {
            append_values(
                function,
                block,
                Operation::ClosureConstruct {
                    closure,
                    thunk,
                    captures: vec![ClosureCaptureOperand::Shared(loan)],
                },
                &[closure],
                &origin,
            )[0]
        };
        let prior = begin(function, entry, parameters[0]);
        let prior_owner = form(function, entry, prior);
        function
            .set_terminator(
                entry,
                TerminatorKind::Branch(Edge {
                    target: header,
                    arguments: vec![
                        EntityId::Value(parameters[0]),
                        EntityId::Value(parameters[1]),
                        EntityId::Value(prior_owner),
                        EntityId::Loan(prior),
                    ],
                }),
                origin.clone(),
            )
            .unwrap();
        let EntityId::Value(flag) = header_params[1] else {
            panic!("selector")
        };
        function
            .set_terminator(
                header,
                TerminatorKind::Conditional {
                    condition: flag,
                    when_true: Edge {
                        target: body,
                        arguments: header_params.clone(),
                    },
                    when_false: Edge {
                        target: exit,
                        arguments: header_params,
                    },
                },
                origin.clone(),
            )
            .unwrap();
        let [
            EntityId::Value(root),
            flag,
            EntityId::Value(former),
            EntityId::Loan(old_loan),
        ] = body_params[..]
        else {
            panic!("actual previous pair at the steady entry")
        };
        let fresh_loan = begin(function, body, root);
        let fresh = form(function, body, fresh_loan);
        assert_ne!(fresh, former);
        assert_ne!(fresh_loan, old_loan);
        append_values(
            function,
            body,
            Operation::Drop { owner: former },
            &[],
            &origin,
        );
        let sent = match incoming {
            IncomingLoan::Selected => fresh_loan,
            IncomingLoan::Independent => begin(function, body, root),
            IncomingLoan::Retired => old_loan,
        };
        match incoming {
            IncomingLoan::Selected => assert_eq!(sent, fresh_loan),
            IncomingLoan::Independent => {
                assert_ne!(sent, fresh_loan);
                assert_ne!(sent, old_loan);
            }
            IncomingLoan::Retired => assert_eq!(sent, old_loan),
        }
        function
            .set_terminator(
                body,
                TerminatorKind::Branch(Edge {
                    target: header,
                    arguments: vec![
                        EntityId::Value(root),
                        flag,
                        EntityId::Value(fresh),
                        EntityId::Loan(sent),
                    ],
                }),
                origin.clone(),
            )
            .unwrap();
        let [EntityId::Value(backing), _, EntityId::Value(current), _] = exit_params[..] else {
            panic!("exhaustion transports only its selected closure")
        };
        append_values(
            function,
            exit,
            Operation::CallableInvoke {
                callable: current,
                arguments: vec![],
            },
            &[],
            &origin,
        );
        for owner in [current, backing] {
            append_values(function, exit, Operation::Drop { owner }, &[], &origin);
        }
        function
            .set_terminator(exit, TerminatorKind::Return { values: vec![] }, origin)
            .unwrap();

        match incoming {
            IncomingLoan::Selected => {
                verify_program(&program).expect("owner and selected loan travel together")
            }
            IncomingLoan::Independent | IncomingLoan::Retired => {
                let errors = verify_program(&program)
                    .expect_err("the fresh owner lacks its explicit capture counterpart");
                assert!(
                    errors.errors.iter().any(|error| {
                        error.location
                            == (VerifyLocation::Edge {
                                source: body,
                                successor: 0,
                            })
                            // Even the retired loan is first rejected here as
                            // a mismatch against the selected physical environment.
                            && error.kind == VerifyErrorKind::OwnerLoanConflict { value: fresh }
                    }),
                    "{:?}",
                    errors.errors
                );
            }
        }
    }
}
