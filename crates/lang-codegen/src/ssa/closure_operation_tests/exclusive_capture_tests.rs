//! ADR-0036：根槽、独占环境字段与 thunk 投影的验证规则。每条反例只在合法程序上改动一处。
use super::*;
use crate::ssa::model::{CallableSignature, CaptureSlot, LoanId};

/// 构造函数与 thunk 中可以注入的一处错误。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fault {
    None,
    LendClosure,
    LendReentrantClosure,
    BranchOnHeldLoan,
    ReadRootWhileHeld,
    ReplaceRootWhileHeld,
    CloseWhileHeld,
    EndHeldLoan,
    ReborrowHeldLoan,
    CaptureHeldLoanAgain,
    CaptureSecondReborrow,
    CaptureRootItself,
    CaptureAsShared,
    EndRoot,
    ForgetRoot,
    CloseTwice,
    CloseReborrow,
    CaptureClosure,
    ReturnClosure,
    CallThunkDirectly,
    ProjectOutsideThunk,
    ProjectTwice,
    ForgetProjection,
}

struct Fixture {
    resource: SsaTypeId,
    environment: SsaTypeId,
    closure: SsaTypeId,
    view: SsaTypeId,
    thunk: FunctionId,
    origin: Origin,
}

const fn loan(kind: LoanKind, target: SsaTypeId) -> EntityType {
    EntityType::Loan { kind, target }
}

fn append_loan(
    function: &mut Function,
    block: BlockId,
    operation: Operation,
    ty: EntityType,
    origin: &Origin,
) -> LoanId {
    match function
        .append_instruction(block, operation, vec![ty], origin.clone())
        .expect("loan instruction")
        .1[0]
    {
        EntityId::Loan(loan) => loan,
        entity => panic!("expected loan, got {entity:?}"),
    }
}

fn append(function: &mut Function, block: BlockId, operation: Operation, origin: &Origin) {
    function
        .append_instruction(block, operation, vec![], origin.clone())
        .expect("instruction");
}

/// 环境只有一个独占捕获的闭包，thunk 投影它、归还后返回。
fn fixture(module: &mut Module, fault: Fault) -> Fixture {
    let origin = origin();
    let mut resource = module.intern_type(SsaTypeKind::StringOwner);
    if fault == Fault::BranchOnHeldLoan {
        resource = module
            .add_inline_nullable_type(resource)
            .expect("nullable resource");
    }
    let field = module
        .add_exclusive_reference_type(resource)
        .expect("exclusive field");
    let environment = module
        .add_aggregate_type("Env", vec![field])
        .expect("environment");
    let mut signature = CallableSignature {
        parameters: vec![],
        returns: vec![],
        never_returns: false,
    };
    let mut view = module
        .add_callable_view_type(signature.clone())
        .expect("view");
    if fault == Fault::LendReentrantClosure {
        signature.parameters.push(loan(LoanKind::Shared, view));
        view = module
            .add_callable_view_type(signature.clone())
            .expect("view");
    }
    let closure = module
        .add_concrete_closure_signature(
            "Writer",
            signature.clone(),
            environment,
            vec![ClosureCaptureType {
                mode: ClosureCaptureMode::Exclusive,
                ty: resource,
            }],
        )
        .expect("closure");
    let thunk = module
        .add_function("thunk", vec![], origin.clone())
        .expect("thunk");
    let function = module.function_mut(thunk).expect("thunk");
    let mut parameters = vec![loan(LoanKind::Shared, environment)];
    parameters.extend(signature.parameters);
    let entry = function
        .add_block(parameters, origin.clone())
        .expect("thunk entry");
    let EntityId::Loan(env) = function.block(entry).expect("entry").parameters[0] else {
        panic!("environment loan");
    };
    let project = |function: &mut Function| {
        append_loan(
            function,
            entry,
            Operation::CaptureSlot(CaptureSlot::Project {
                environment: env,
                field: 0,
            }),
            loan(LoanKind::Exclusive, resource),
            &origin,
        )
    };
    let slot = project(function);
    if fault == Fault::ProjectTwice {
        let second = project(function);
        append(
            function,
            entry,
            Operation::BorrowEnd { loan: second },
            &origin,
        );
    }
    if fault != Fault::ForgetProjection {
        append(
            function,
            entry,
            Operation::BorrowEnd { loan: slot },
            &origin,
        );
    }
    function
        .set_terminator(
            entry,
            TerminatorKind::Return { values: vec![] },
            origin.clone(),
        )
        .expect("return");
    Fixture {
        resource,
        environment,
        closure,
        view,
        thunk,
        origin,
    }
}

fn construct(
    function: &mut Function,
    block: BlockId,
    fixture: &Fixture,
    capture: ClosureCaptureOperand,
) -> ValueId {
    append_values(
        function,
        block,
        Operation::ClosureConstruct {
            closure: fixture.closure,
            thunk: fixture.thunk,
            captures: vec![capture],
        },
        &[fixture.closure],
        &fixture.origin,
    )[0]
}

fn program(fault: Fault) -> Program {
    let mut program = Program::default();
    let module_id = program.add_module("exclusive-capture");
    let module = program.module_mut(module_id).expect("module");
    let f = fixture(module, fault);
    let (resource, origin) = (f.resource, &f.origin);
    let inner = module.intern_type(SsaTypeKind::StringOwner);
    let exclusive = loan(LoanKind::Exclusive, resource);
    let shared = loan(LoanKind::Shared, resource);
    let outer = (fault == Fault::CaptureClosure).then(|| {
        let environment = module
            .add_aggregate_type("OuterEnv", vec![f.closure])
            .expect("outer environment");
        let outer = module
            .add_concrete_closure_type(
                "Outer",
                vec![],
                vec![],
                environment,
                vec![ClosureCaptureType {
                    mode: ClosureCaptureMode::Owned,
                    ty: f.closure,
                }],
            )
            .expect("outer closure");
        let (thunk, entry, _) = add_thunk(module, "outer", environment, &[], vec![], origin);
        module
            .function_mut(thunk)
            .expect("outer thunk")
            .set_terminator(
                entry,
                TerminatorKind::Return { values: vec![] },
                origin.clone(),
            )
            .expect("return");
        (outer, thunk)
    });
    if fault == Fault::ProjectOutsideThunk {
        // 普通函数接收环境借用并伪装成 thunk 入口，再由别处直接调用。
        let (id, entry, _) = add_thunk(module, "forged", f.environment, &[], vec![], origin);
        let function = module.function_mut(id).expect("forged");
        let EntityId::Loan(environment) = function.block(entry).expect("entry").parameters[0]
        else {
            panic!("environment loan");
        };
        let slot = append_loan(
            function,
            entry,
            Operation::CaptureSlot(CaptureSlot::Project {
                environment,
                field: 0,
            }),
            exclusive,
            origin,
        );
        append(function, entry, Operation::BorrowEnd { loan: slot }, origin);
        function
            .set_terminator(
                entry,
                TerminatorKind::Return { values: vec![] },
                origin.clone(),
            )
            .expect("return");
        let (caller, block, _) = add_thunk(module, "caller", f.environment, &[], vec![], origin);
        let function = module.function_mut(caller).expect("caller");
        let environment = function.block(block).expect("entry").parameters[0];
        append(
            function,
            block,
            Operation::DirectCall {
                callee: id,
                receiver: None,
                arguments: vec![environment],
            },
            origin,
        );
        function
            .set_terminator(
                block,
                TerminatorKind::Return { values: vec![] },
                origin.clone(),
            )
            .expect("return");
    }
    if fault == Fault::CallThunkDirectly {
        let pointer = module
            .add_function_pointer_type(vec![], vec![])
            .expect("pointer");
        let (id, entry, _) = add_function(module, "address", &[], vec![], origin);
        let function = module.function_mut(id).expect("address");
        let address = append_values(
            function,
            entry,
            Operation::FunctionAddress { target: f.thunk },
            &[pointer],
            origin,
        )[0];
        append(function, entry, Operation::Drop { owner: address }, origin);
        function
            .set_terminator(
                entry,
                TerminatorKind::Return { values: vec![] },
                origin.clone(),
            )
            .expect("return");
    }

    let returns = if fault == Fault::ReturnClosure {
        vec![f.closure]
    } else {
        vec![]
    };
    let (main, entry, parameters) =
        add_function(module, "main", &[resource, resource], returns, origin);
    let function = module.function_mut(main).expect("main");
    let slot = append_loan(
        function,
        entry,
        Operation::CaptureSlot(CaptureSlot::Open {
            value: parameters[0],
        }),
        exclusive,
        origin,
    );
    let reborrow = |function: &mut Function| {
        append_loan(
            function,
            entry,
            Operation::ExclusiveRootReborrow { source: slot },
            exclusive,
            origin,
        )
    };
    let held = if fault == Fault::CaptureRootItself {
        slot
    } else {
        reborrow(function)
    };
    let capture = match fault {
        Fault::CaptureAsShared => ClosureCaptureOperand::Shared(held),
        _ => ClosureCaptureOperand::Exclusive(held),
    };
    let mut closure = construct(function, entry, &f, capture);
    if fault == Fault::BranchOnHeldLoan {
        let absent = function
            .add_block(vec![], origin.clone())
            .expect("absent block");
        let present = function
            .add_block(vec![loan(LoanKind::Shared, inner)], origin.clone())
            .expect("present block");
        let EntityId::Loan(view) = function.block(present).expect("present").parameters[0] else {
            panic!("payload view");
        };
        for block in [absent, present] {
            function
                .set_terminator(block, TerminatorKind::Abort, origin.clone())
                .expect("abort");
        }
        let edge = |target| Edge {
            target,
            arguments: vec![],
        };
        function
            .set_terminator(
                entry,
                TerminatorKind::NullableLoanBranch {
                    source: held,
                    when_null: edge(absent),
                    when_non_null: edge(present),
                    view,
                },
                origin.clone(),
            )
            .expect("branch");
        return program;
    }
    match fault {
        Fault::ReadRootWhileHeld | Fault::ReborrowHeldLoan => {
            let source = if fault == Fault::ReadRootWhileHeld {
                slot
            } else {
                held
            };
            let read = append_loan(
                function,
                entry,
                Operation::SharedReborrow { source },
                shared,
                origin,
            );
            append(function, entry, Operation::BorrowEnd { loan: read }, origin);
        }
        Fault::LendClosure | Fault::LendReentrantClosure => {
            let EntityId::Place(place) = function
                .append_instruction(
                    entry,
                    Operation::RootPlace { owner: closure },
                    vec![EntityType::Place(f.closure)],
                    origin.clone(),
                )
                .expect("closure place")
                .1[0]
            else {
                panic!("closure place");
            };
            let lent = append_loan(
                function,
                entry,
                Operation::BorrowBegin {
                    place,
                    kind: LoanKind::Shared,
                },
                loan(LoanKind::Shared, f.closure),
                origin,
            );
            let view = append_loan(
                function,
                entry,
                Operation::CallableViewOf { source: lent },
                loan(LoanKind::Shared, f.view),
                origin,
            );
            for ended in [view, lent] {
                append(
                    function,
                    entry,
                    Operation::BorrowEnd { loan: ended },
                    origin,
                );
            }
        }
        Fault::ReplaceRootWhileHeld => append(
            function,
            entry,
            Operation::LoanReplace {
                loan: slot,
                value: parameters[1],
            },
            origin,
        ),
        Fault::EndHeldLoan => {
            append(function, entry, Operation::BorrowEnd { loan: held }, origin);
        }
        Fault::CaptureHeldLoanAgain => {
            let second = construct(function, entry, &f, ClosureCaptureOperand::Exclusive(held));
            append(function, entry, Operation::Drop { owner: second }, origin);
        }
        Fault::CaptureSecondReborrow => {
            let other = reborrow(function);
            let second = construct(function, entry, &f, ClosureCaptureOperand::Exclusive(other));
            append(function, entry, Operation::Drop { owner: second }, origin);
        }
        _ => {}
    }
    if let Some((outer, thunk)) = outer {
        closure = append_values(
            function,
            entry,
            Operation::ClosureConstruct {
                closure: outer,
                thunk,
                captures: vec![ClosureCaptureOperand::Owned(closure)],
            },
            &[outer],
            origin,
        )[0];
    }
    let close = |function: &mut Function, slot| {
        let value = append_values(
            function,
            entry,
            Operation::CaptureSlot(CaptureSlot::Close { slot }),
            &[resource],
            origin,
        )[0];
        append(function, entry, Operation::Drop { owner: value }, origin);
    };
    if fault == Fault::CloseWhileHeld {
        close(function, slot);
    }
    let mut values = vec![];
    if fault == Fault::ReturnClosure {
        values.push(closure);
    } else {
        append(function, entry, Operation::Drop { owner: closure }, origin);
    }
    match fault {
        Fault::CloseWhileHeld | Fault::ForgetRoot => {}
        Fault::EndRoot => append(function, entry, Operation::BorrowEnd { loan: slot }, origin),
        Fault::CloseReborrow => {
            let child = reborrow(function);
            close(function, child);
        }
        _ => close(function, slot),
    }
    if fault == Fault::CloseTwice {
        close(function, slot);
    }
    if fault != Fault::ReplaceRootWhileHeld {
        append(
            function,
            entry,
            Operation::Drop {
                owner: parameters[1],
            },
            origin,
        );
    }
    function
        .set_terminator(entry, TerminatorKind::Return { values }, origin.clone())
        .expect("return");
    program
}

#[test]
fn a_whole_slot_reborrow_moves_into_one_closure_and_returns_when_it_drops() {
    verify_program(&program(Fault::None)).expect("open, capture, drop and close is valid");
    let rendered = render_program(&program(Fault::None));
    for text in [
        "capture_slot.open %v0",
        "(exclusive %l1)",
        "capture_slot.close %l0",
        "capture_slot.project %l0, 0",
        "exclusive_ref<",
    ] {
        assert!(rendered.contains(text), "{text}\n{rendered}");
    }
}

/// 闭包存活期间，根槽及其再借都不能从外部访问、归还或再次交给闭包。
#[test]
fn a_held_slot_rejects_every_outside_access() {
    for fault in [
        Fault::ReadRootWhileHeld,
        Fault::ReplaceRootWhileHeld,
        Fault::CloseWhileHeld,
        Fault::CaptureSecondReborrow,
    ] {
        assert!(
            has_error(&program(fault), |kind| matches!(
                kind,
                VerifyErrorKind::LoanDependencyActive { .. }
            )),
            "{fault:?}: {:?}",
            verify_program(&program(fault))
        );
    }
    for fault in [
        Fault::EndHeldLoan,
        Fault::ReborrowHeldLoan,
        Fault::BranchOnHeldLoan,
        Fault::CaptureHeldLoanAgain,
    ] {
        assert!(
            has_error(&program(fault), |kind| matches!(
                kind,
                VerifyErrorKind::OwnerLoanConflict { .. }
            )),
            "{fault:?}"
        );
    }
}

/// 根槽恰好归还一次：遗漏时槽中的值无人析构，重复时会析构两次。
#[test]
fn a_slot_closes_exactly_once_and_only_from_its_root() {
    assert!(has_error(&program(Fault::ForgetRoot), |kind| matches!(
        kind,
        VerifyErrorKind::ActiveLoanAtExit { .. }
    )));
    assert!(has_error(&program(Fault::CloseTwice), |kind| matches!(
        kind,
        VerifyErrorKind::LoanInactive { .. }
    )));
    for (fault, reason) in [
        (
            Fault::EndRoot,
            "a capture slot ends only through capture_slot.close",
        ),
        (
            Fault::CloseReborrow,
            "capture_slot.close requires a slot opened in this function",
        ),
        (
            Fault::CaptureRootItself,
            "an exclusive capture takes one whole-slot reborrow once",
        ),
        (
            Fault::CaptureClosure,
            "a closure with exclusive captures cannot be captured",
        ),
    ] {
        assert!(
            has_error(&program(fault), |kind| matches!(
                kind,
                VerifyErrorKind::OperationContract { reason: actual } if *actual == reason
            )),
            "{fault:?}: {:?}",
            verify_program(&program(fault))
        );
    }
}

/// 只有闭包自己的 thunk 能从环境取回独占访问，且同一字段同时只有一条。
#[test]
fn only_the_real_thunk_entry_projects_an_exclusive_capture() {
    for fault in [Fault::ProjectOutsideThunk, Fault::CallThunkDirectly] {
        assert!(
            has_error(&program(fault), |kind| matches!(
                kind,
                VerifyErrorKind::OperationContract {
                    reason: "an exclusive capture is projected only from its own thunk environment"
                }
            )),
            "{fault:?}: {:?}",
            verify_program(&program(fault))
        );
    }
    assert!(has_error(&program(Fault::ProjectTwice), |kind| matches!(
        kind,
        VerifyErrorKind::LoanDependencyActive { .. }
    )));
    assert!(has_error(&program(Fault::ForgetProjection), |kind| {
        matches!(kind, VerifyErrorKind::ActiveLoanAtExit { .. })
    }));
}

/// 可写闭包可以借出；它自己又接收函数值时，接收方能在它执行期间重新进入同一环境，因此拒绝。
#[test]
fn a_writer_that_takes_callables_cannot_be_lent() {
    verify_program(&program(Fault::LendClosure)).expect("a plain writer can be lent");
    assert!(has_error(&program(Fault::LendReentrantClosure), |kind| {
        matches!(
            kind,
            VerifyErrorKind::OperationContract {
                reason: "an exclusive closure that takes callables cannot be lent"
            }
        )
    }));
}

/// 独占环境不能以共享捕获形成，也不能随闭包离开根槽所在的函数。
#[test]
fn an_exclusive_environment_keeps_its_mode_and_scope() {
    for fault in [Fault::CaptureAsShared, Fault::ReturnClosure] {
        verify_program(&program(fault)).expect_err("exclusive environment must stay local");
    }
}

/// 循环里再次执行同一个打开操作前，上一轮的槽必须已经归还。
#[test]
fn reopening_a_slot_that_is_still_borrowed_is_rejected() {
    for carried in [false, true] {
        let mut program = Program::default();
        let module_id = program.add_module("reopen");
        let module = program.module_mut(module_id).expect("module");
        let origin = origin();
        let integer = module.intern_type(SsaTypeKind::Integer {
            bits: 64,
            signed: true,
        });
        let exclusive = loan(LoanKind::Exclusive, integer);
        let (id, entry, parameters) =
            add_function(module, "loop", &[integer], vec![integer], &origin);
        let function = module.function_mut(id).expect("function");
        let open = |function: &mut Function, block| {
            append_loan(
                function,
                block,
                Operation::CaptureSlot(CaptureSlot::Open {
                    value: parameters[0],
                }),
                exclusive,
                &origin,
            )
        };
        let first = open(function, entry);
        let body = function
            .add_block(vec![exclusive], origin.clone())
            .expect("loop body");
        let next = open(function, body);
        let carried = if carried { next } else { first };
        for (block, argument) in [(entry, first), (body, carried)] {
            function
                .set_terminator(
                    block,
                    TerminatorKind::Branch(Edge {
                        target: body,
                        arguments: vec![EntityId::Loan(argument)],
                    }),
                    origin.clone(),
                )
                .expect("branch");
        }
        assert!(has_error(&program, |kind| matches!(
            kind,
            VerifyErrorKind::LoanDependencyActive { .. } | VerifyErrorKind::LoanInactive { .. }
        )));
    }
}

/// 函数返回后栈槽失效：从根槽派生的借用不能返回，即使槽中的值可复制、无须归还。
#[test]
fn a_borrow_of_a_slot_cannot_be_returned() {
    for escapes in [false, true] {
        let mut program = Program::default();
        let module_id = program.add_module("slot-return");
        let module = program.module_mut(module_id).expect("module");
        let origin = origin();
        let integer = module.intern_type(SsaTypeKind::Integer {
            bits: 64,
            signed: true,
        });
        let shared = loan(LoanKind::Shared, integer);
        let id = module
            .add_function("escape", vec![integer], origin.clone())
            .expect("function");
        let function = module.function_mut(id).expect("function");
        function.borrow_return = Some(0);
        let entry = function
            .add_block(vec![shared, EntityType::Value(integer)], origin.clone())
            .expect("entry");
        let [EntityId::Loan(parameter), EntityId::Value(value)] =
            function.block(entry).expect("entry").parameters[..]
        else {
            panic!("entry parameters");
        };
        let slot = append_loan(
            function,
            entry,
            Operation::CaptureSlot(CaptureSlot::Open { value }),
            loan(LoanKind::Exclusive, integer),
            &origin,
        );
        let read = append_loan(
            function,
            entry,
            Operation::SharedReborrow { source: slot },
            shared,
            &origin,
        );
        if !escapes {
            append(
                function,
                entry,
                Operation::BorrowEnd { loan: read },
                &origin,
            );
        }
        let returned = if escapes { read } else { parameter };
        function
            .set_terminator(
                entry,
                TerminatorKind::BorrowReturn { loan: returned },
                origin.clone(),
            )
            .expect("return");
        assert_eq!(verify_program(&program).is_err(), escapes);
    }
}
