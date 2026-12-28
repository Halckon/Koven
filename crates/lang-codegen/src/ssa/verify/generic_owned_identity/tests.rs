//! Synthetic, fully model-verified mutations of real SSA identities. These
//! exercise the replay independently from source nomination; they are not
//! native acceptance or evidence that current Refine emits the approved route.
use super::*;
type IdentitySignature = super::IdentitySignature<CallableToken>;
type EmittedIdentity = super::EmittedIdentity<CallableToken>;
mod p2;
use crate::ssa::model::{ClosureCaptureType, LoanKind, ScalarConstant};
use lang_frontend::source::SourceMap;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct TestKey {
    id: usize,
    arguments: Vec<(usize, CallableToken)>,
}
impl SourceIdentity for TestKey {
    fn callable_arguments(&self) -> &[(usize, CallableToken)] {
        &self.arguments
    }
}

struct Fixture {
    program: Program,
    module: ModuleId,
    arena: CallableArena<TestKey, usize>,
    source_functions: BTreeMap<SourceToken, FunctionId>,
    layouts: BTreeMap<CallableToken, ConcreteCallable>,
    caller: SourceToken,
    workers: [SourceToken; 2],
    plans: [IdentitySignature; 2],
    emitted: [EmittedIdentity; 2],
}

fn value(
    function: &mut Function,
    block: BlockId,
    op: Operation,
    ty: SsaTypeId,
    span: Span,
) -> (InstructionId, ValueId) {
    let (inst, values) = function
        .append_instruction(block, op, vec![EntityType::Value(ty)], Origin::Source(span))
        .unwrap();
    let [EntityId::Value(result)] = values.as_slice() else {
        panic!("one value");
    };
    (inst, *result)
}
fn fixture() -> Fixture {
    let mut source_map = SourceMap::default();
    let source = source_map
        .add_source("identity-physical.ko", "x".repeat(200))
        .unwrap();
    let span = |start, end| source_map.span(source, start, end).unwrap();
    let source_spans = [
        SourceSpans {
            caller: span(0, 100),
            worker: span(100, 120),
            formal: span(103, 107),
            returned: span(114, 115),
            captured: span(1, 3),
            capture_scalar: span(2, 3),
            capture_value: 7,
            formation: span(5, 9),
            capture_reference: span(6, 7),
            member_read: span(6, 8),
            thunk_return: span(6, 8),
            ingress: span(10, 14),
            reads: [span(20, 23), span(24, 27)],
            print: span(17, 30),
            actual_interpolation: None,
            drop_origin: span(9, 10),
            lexical_exit: span(0, 32),
            tail: span(33, 40),
        },
        SourceSpans {
            caller: span(0, 100),
            worker: span(130, 150),
            formal: span(133, 137),
            returned: span(144, 145),
            captured: span(41, 43),
            capture_scalar: span(42, 43),
            capture_value: 8,
            formation: span(45, 49),
            capture_reference: span(46, 47),
            member_read: span(46, 48),
            thunk_return: span(46, 48),
            ingress: span(50, 54),
            reads: [span(60, 63), span(64, 67)],
            print: span(57, 70),
            actual_interpolation: None,
            drop_origin: span(49, 50),
            lexical_exit: span(41, 72),
            tail: span(73, 80),
        },
    ];
    let mut program = Program::default();
    let module_id = program.add_module("rcb05 physical identity");
    let module = program.module_mut(module_id).unwrap();
    let int = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });
    let string = module.intern_type(SsaTypeKind::StringOwner);
    let payload = module
        .add_aggregate_type("ResourcePayload", vec![int])
        .unwrap();
    let resource = module.declare_heap_owner("Resource").unwrap();
    module.define_heap_owner(resource, payload).unwrap();
    let deinit_origin = Origin::Source(span(155, 165));
    let deinit_receiver = EntityType::Loan {
        kind: LoanKind::Shared,
        target: resource,
    };
    let deinit = module
        .add_instance_function(
            "Resource.deinit",
            deinit_receiver,
            vec![],
            deinit_origin.clone(),
        )
        .unwrap();
    let body = module.function_mut(deinit).unwrap();
    let block = body
        .add_block(vec![deinit_receiver], deinit_origin.clone())
        .unwrap();
    body.append_instruction(
        block,
        Operation::PrintLiteral {
            bytes: b"drop\n".to_vec(),
        },
        vec![],
        deinit_origin.clone(),
    )
    .unwrap();
    body.set_terminator(
        block,
        TerminatorKind::Return { values: vec![] },
        deinit_origin,
    )
    .unwrap();
    module.set_deinit(resource, deinit).unwrap();
    let environment = module.add_aggregate_type("Env", vec![resource]).unwrap();
    let closure = module
        .add_concrete_closure_type(
            "ConcreteClosure",
            vec![],
            vec![int],
            environment,
            vec![ClosureCaptureType {
                mode: ClosureCaptureMode::Owned,
                ty: resource,
            }],
        )
        .unwrap();
    let thunks = std::array::from_fn::<_, 2, _>(|index| {
        let thunk_span = source_spans[index].formation;
        let thunk = module
            .add_function(
                format!("read{index}"),
                vec![int],
                Origin::Source(thunk_span),
            )
            .unwrap();
        let body = module.function_mut(thunk).unwrap();
        let block = body
            .add_block(
                vec![EntityType::Loan {
                    kind: LoanKind::Shared,
                    target: environment,
                }],
                Origin::Source(thunk_span),
            )
            .unwrap();
        let [EntityId::Loan(env)] = body.block(block).unwrap().parameters.as_slice() else {
            panic!("env loan");
        };
        let env = *env;
        let (_, fields) = body
            .append_instruction(
                block,
                Operation::SharedFieldLoan {
                    base: env,
                    field: 0,
                },
                vec![EntityType::Loan {
                    kind: LoanKind::Shared,
                    target: resource,
                }],
                Origin::Source(source_spans[index].capture_reference),
            )
            .unwrap();
        let [EntityId::Loan(field)] = fields.as_slice() else {
            panic!("field loan");
        };
        let (_, result) = value(
            body,
            block,
            Operation::HeapFieldRead {
                receiver: *field,
                field: 0,
            },
            int,
            source_spans[index].member_read,
        );
        body.append_instruction(
            block,
            Operation::BorrowEnd { loan: *field },
            vec![],
            Origin::Source(thunk_span),
        )
        .unwrap();
        body.set_terminator(
            block,
            TerminatorKind::Return {
                values: vec![result],
            },
            Origin::Source(source_spans[index].thunk_return),
        )
        .unwrap();
        thunk
    });
    let workers_physical = std::array::from_fn::<_, 2, _>(|index| {
        let source = source_spans[index];
        let worker = module
            .add_function(
                format!("id{index}"),
                vec![closure],
                Origin::Source(source.worker),
            )
            .unwrap();
        let body = module.function_mut(worker).unwrap();
        let block = body
            .add_block(
                vec![EntityType::Value(closure)],
                Origin::Source(source.formal),
            )
            .unwrap();
        let [EntityId::Value(formal)] = body.block(block).unwrap().parameters.as_slice() else {
            panic!("formal");
        };
        let formal = *formal;
        body.set_terminator(
            block,
            TerminatorKind::Return {
                values: vec![formal],
            },
            Origin::Source(source.returned),
        )
        .unwrap();
        worker
    });
    let caller_physical = module
        .add_function("caller", vec![], Origin::Source(source_spans[0].caller))
        .unwrap();
    let mut arena = CallableArena::<TestKey, usize>::default();
    let caller = arena
        .intern_source(TestKey {
            id: 0,
            arguments: vec![],
        })
        .unwrap();
    let tokens = std::array::from_fn::<_, 2, _>(|expression| {
        arena
            .intern_callable(CallableKey::Lambda {
                owner: caller,
                expression,
            })
            .unwrap()
    });
    let workers = std::array::from_fn::<_, 2, _>(|index| {
        arena
            .intern_source(TestKey {
                id: index + 1,
                arguments: vec![(0, tokens[index])],
            })
            .unwrap()
    });
    let source_functions = BTreeMap::from([
        (caller, caller_physical),
        (workers[0], workers_physical[0]),
        (workers[1], workers_physical[1]),
    ]);
    let layouts = BTreeMap::from([
        (
            tokens[0],
            ConcreteCallable {
                layout: closure,
                thunk: thunks[0],
            },
        ),
        (
            tokens[1],
            ConcreteCallable {
                layout: closure,
                thunk: thunks[1],
            },
        ),
    ]);
    let plans = std::array::from_fn::<_, 2, _>(|index| {
        IdentitySignature::freeze(
            module,
            &arena,
            &source_functions,
            &layouts,
            caller,
            workers[index],
            &index,
            tokens[index],
            tokens[index],
            source_spans[index],
        )
        .expect("exact token, single Value concrete parameter and return")
    });
    let body = module.function_mut(caller_physical).unwrap();
    let block = body
        .add_block(vec![], Origin::Source(source_spans[0].caller))
        .unwrap();
    // Both owners are allocated before either formation; both holders remain
    // live until after all invocations. Swaps therefore preserve normal SSA
    // arity/type/linearity while deliberately violating source identity.
    let payloads = std::array::from_fn::<_, 2, _>(|index| {
        let source = source_spans[index];
        let (_, scalar) = value(
            body,
            block,
            Operation::Constant(ScalarConstant::Integer(source.capture_value)),
            int,
            source.capture_scalar,
        );
        value(
            body,
            block,
            Operation::AggregateConstruct {
                aggregate: payload,
                fields: vec![scalar],
            },
            payload,
            source.captured,
        )
        .1
    });
    let captures = std::array::from_fn::<_, 2, _>(|index| {
        value(
            body,
            block,
            Operation::HeapAllocate {
                owner: resource,
                payload: payloads[index],
            },
            resource,
            source_spans[index].captured,
        )
        .1
    });
    let formed = std::array::from_fn::<_, 2, _>(|index| {
        value(
            body,
            block,
            Operation::ClosureConstruct {
                closure,
                thunk: thunks[index],
                captures: vec![ClosureCaptureOperand::Owned(captures[index])],
            },
            closure,
            source_spans[index].formation,
        )
    });
    let holders = std::array::from_fn::<_, 2, _>(|index| {
        value(
            body,
            block,
            Operation::DirectCall {
                callee: workers_physical[index],
                receiver: None,
                arguments: vec![EntityId::Value(formed[index].1)],
            },
            closure,
            source_spans[index].ingress,
        )
    });
    let reads = std::array::from_fn::<_, 2, _>(|index| {
        std::array::from_fn::<_, 2, _>(|read| {
            value(
                body,
                block,
                Operation::CallableInvoke {
                    callable: holders[index].1,
                    arguments: vec![],
                },
                int,
                source_spans[index].reads[read],
            )
        })
    });
    let prints = std::array::from_fn::<_, 2, _>(|index| {
        let source = source_spans[index].print;
        let (_, first) = value(
            body,
            block,
            Operation::StringFromScalar {
                scalar: reads[index][0].1,
            },
            string,
            source,
        );
        let (_, space) = value(
            body,
            block,
            Operation::StringLiteral {
                string,
                bytes: b" ".to_vec(),
            },
            string,
            source,
        );
        let (_, prefix) = value(
            body,
            block,
            Operation::StringAppend {
                owner: first,
                fragment: EntityId::Value(space),
            },
            string,
            source,
        );
        body.append_instruction(
            block,
            Operation::Drop { owner: space },
            vec![],
            Origin::Source(source),
        )
        .unwrap();
        let (_, last) = value(
            body,
            block,
            Operation::StringFromScalar {
                scalar: reads[index][1].1,
            },
            string,
            source,
        );
        let (_, accumulator) = value(
            body,
            block,
            Operation::StringAppend {
                owner: prefix,
                fragment: EntityId::Value(last),
            },
            string,
            source,
        );
        body.append_instruction(
            block,
            Operation::Drop { owner: last },
            vec![],
            Origin::Source(source),
        )
        .unwrap();
        let (_, places) = body
            .append_instruction(
                block,
                Operation::RootPlace { owner: accumulator },
                vec![EntityType::Place(string)],
                Origin::Source(source),
            )
            .unwrap();
        let [EntityId::Place(place)] = places.as_slice() else {
            panic!("String place");
        };
        let (_, loans) = body
            .append_instruction(
                block,
                Operation::BorrowBegin {
                    place: *place,
                    kind: LoanKind::Shared,
                },
                vec![EntityType::Loan {
                    kind: LoanKind::Shared,
                    target: string,
                }],
                Origin::Source(source),
            )
            .unwrap();
        let [EntityId::Loan(loan)] = loans.as_slice() else {
            panic!("String loan");
        };
        let print = body
            .append_instruction(
                block,
                Operation::PrintString { value: *loan },
                vec![],
                Origin::Source(source),
            )
            .unwrap()
            .0;
        body.append_instruction(
            block,
            Operation::BorrowEnd { loan: *loan },
            vec![],
            Origin::Source(source),
        )
        .unwrap();
        body.append_instruction(
            block,
            Operation::Drop { owner: accumulator },
            vec![],
            Origin::Source(source),
        )
        .unwrap();
        print
    });
    let drops = std::array::from_fn::<_, 2, _>(|index| {
        body.append_instruction(
            block,
            Operation::Drop {
                owner: holders[index].1,
            },
            vec![],
            Origin::Source(source_spans[index].drop_origin),
        )
        .unwrap()
        .0
    });
    let tails = std::array::from_fn::<_, 2, _>(|index| {
        body.append_instruction(
            block,
            Operation::PrintLiteral {
                bytes: b"tail\n".to_vec(),
            },
            vec![],
            Origin::Source(source_spans[index].tail),
        )
        .unwrap()
        .0
    });
    body.set_terminator(
        block,
        TerminatorKind::Return { values: vec![] },
        Origin::Source(span(98, 99)),
    )
    .unwrap();
    let emitted = std::array::from_fn::<_, 2, _>(|index| EmittedIdentity {
        token: tokens[index],
        capture: captures[index],
        formation: formed[index].0,
        ingress: holders[index].0,
        reads: [reads[index][0].0, reads[index][1].0],
        print: prints[index],
        drop: drops[index],
        tail: tails[index],
    });
    Fixture {
        program,
        module: module_id,
        arena,
        source_functions,
        layouts,
        caller,
        workers,
        plans,
        emitted,
    }
}

fn check(fixture: &Fixture, expected: [bool; 2]) {
    let verified = verify_program_for_lowering(&fixture.program)
        .expect("ordinary whole-program verifier must accept the physical fixture");
    let index = PhysicalIndex::from_verified(&verified, fixture.module).unwrap();
    for (ordinal, wanted) in expected.into_iter().enumerate() {
        assert_eq!(
            index
                .authenticate(fixture.plans[ordinal], fixture.emitted[ordinal])
                .is_some(),
            wanted,
            "actual route {ordinal}"
        );
    }
    let routes = [
        (fixture.plans[0], fixture.emitted[0]),
        (fixture.plans[1], fixture.emitted[1]),
    ];
    assert_eq!(
        index.authenticate_all(&routes).is_some(),
        expected.into_iter().all(|x| x),
        "complete caller proof only"
    );
}

#[test]
#[ignore = "RCB05 staged physical identity prototype; run in serialized gate"]
fn exact_identity_token_and_concrete_signature_are_not_layout_equality() {
    let fixture = fixture();
    check(&fixture, [true, true]);
    let module = fixture.program.module(fixture.module).unwrap();
    let first = fixture.plans[0];
    let second = fixture.plans[1];
    assert_eq!(first.concrete.layout, second.concrete.layout);
    assert_ne!(first.token, second.token);
    let mut forged_layouts = fixture.layouts.clone();
    forged_layouts.insert(first.token, second.concrete);
    assert!(
        IdentitySignature::freeze(
            module,
            &fixture.arena,
            &fixture.source_functions,
            &forged_layouts,
            fixture.caller,
            fixture.workers[0],
            &0,
            first.token,
            first.token,
            first.source
        )
        .is_none(),
        "same-layout source-wrong thunk cannot bind token"
    );
    assert!(
        IdentitySignature::freeze(
            module,
            &fixture.arena,
            &fixture.source_functions,
            &fixture.layouts,
            fixture.caller,
            fixture.workers[0],
            &0,
            first.token,
            second.token,
            first.source
        )
        .is_none()
    );
    assert!(
        IdentitySignature::freeze(
            module,
            &fixture.arena,
            &fixture.source_functions,
            &fixture.layouts,
            fixture.caller,
            fixture.workers[0],
            &1,
            first.token,
            first.token,
            first.source
        )
        .is_none()
    );
    assert!(
        IdentitySignature::freeze(
            module,
            &fixture.arena,
            &fixture.source_functions,
            &fixture.layouts,
            fixture.caller,
            fixture.workers[1],
            &0,
            first.token,
            first.token,
            first.source
        )
        .is_none()
    );
}

fn swap_operations(
    fixture: &mut Fixture,
    left: InstructionId,
    right: InstructionId,
    exchange: impl FnOnce(&mut Operation, &mut Operation),
) {
    let function = fixture
        .program
        .module_mut(fixture.module)
        .unwrap()
        .function_mut(left.function())
        .unwrap();
    let mut a = function.instruction(left).unwrap().operation.clone();
    let mut b = function.instruction(right).unwrap().operation.clone();
    exchange(&mut a, &mut b);
    function.instructions[left.index()].operation = a;
    function.instructions[right.index()].operation = b;
}

#[test]
#[ignore = "RCB05 staged physical identity mutation prototype; run in serialized gate"]
fn same_layout_wrong_capture_ingress_result_reads_or_drop_rejected_after_normal_verify() {
    // All mutations retain the original source receipt, instruction IDs, and
    // origins. The general verifier must independently accept them.
    for mutation in 0..6 {
        let mut fixture = fixture();
        let [a, b] = fixture.emitted;
        match mutation {
            0 => swap_operations(&mut fixture, a.formation, b.formation, |a, b| {
                let (
                    Operation::ClosureConstruct { captures: a, .. },
                    Operation::ClosureConstruct { captures: b, .. },
                ) = (a, b)
                else {
                    panic!("formations");
                };
                std::mem::swap(a, b);
            }),
            1 => swap_operations(&mut fixture, a.ingress, b.ingress, |a, b| {
                let (
                    Operation::DirectCall { arguments: a, .. },
                    Operation::DirectCall { arguments: b, .. },
                ) = (a, b)
                else {
                    panic!("ingresses");
                };
                std::mem::swap(a, b);
            }),
            2 => swap_operations(&mut fixture, a.ingress, b.ingress, |a, b| {
                let (
                    Operation::DirectCall { callee: a, .. },
                    Operation::DirectCall { callee: b, .. },
                ) = (a, b)
                else {
                    panic!("ingresses");
                };
                std::mem::swap(a, b);
            }),
            3 => swap_operations(&mut fixture, a.reads[0], b.reads[0], |a, b| {
                let (
                    Operation::CallableInvoke { callable: a, .. },
                    Operation::CallableInvoke { callable: b, .. },
                ) = (a, b)
                else {
                    panic!("reads");
                };
                std::mem::swap(a, b);
            }),
            4 => swap_operations(&mut fixture, a.drop, b.drop, |a, b| {
                let (Operation::Drop { owner: a }, Operation::Drop { owner: b }) = (a, b) else {
                    panic!("retirements");
                };
                std::mem::swap(a, b);
            }),
            5 => swap_operations(&mut fixture, a.formation, b.formation, |a, b| {
                let (
                    Operation::ClosureConstruct { thunk: a, .. },
                    Operation::ClosureConstruct { thunk: b, .. },
                ) = (a, b)
                else {
                    panic!("thunks");
                };
                std::mem::swap(a, b);
            }),
            _ => unreachable!(),
        }
        check(&fixture, [false, false]);
    }
}

#[test]
#[ignore = "RCB05 staged physical identity mutation prototype; run in serialized gate"]
fn additional_worker_instruction_and_wrong_emitted_token_are_not_identity_returns() {
    let mut with_extra = fixture();
    let plan = with_extra.plans[0];
    let worker = with_extra
        .program
        .module_mut(with_extra.module)
        .unwrap()
        .function_mut(plan.worker)
        .unwrap();
    let block = worker.entry_block().unwrap();
    let saved = worker.blocks[block.index()].terminator.take().unwrap();
    value(
        worker,
        block,
        Operation::Constant(ScalarConstant::Integer(0)),
        plan.returned_scalar,
        plan.source.returned,
    );
    worker.blocks[block.index()].terminator = Some(saved);
    check(&with_extra, [false, true]);
    let mut fixture = fixture();
    fixture.emitted[0].token = fixture.emitted[1].token;
    check(&fixture, [false, true]);
}

#[test]
#[ignore = "RCB05 staged independently valid same-type alternative return mutation"]
fn worker_replacing_formal_with_new_same_concrete_closure_fails_exact_replay() {
    let mut fixture = fixture();
    let plan = fixture.plans[0];
    let worker = fixture
        .program
        .module_mut(fixture.module)
        .unwrap()
        .function_mut(plan.worker)
        .unwrap();
    let block = worker.entry_block().unwrap();
    let [EntityId::Value(formal)] = worker.block(block).unwrap().parameters.as_slice() else {
        panic!("formal");
    };
    let formal = *formal;
    worker.blocks[block.index()].terminator.take().unwrap();
    worker
        .append_instruction(
            block,
            Operation::Drop { owner: formal },
            vec![],
            Origin::Source(plan.source.returned),
        )
        .unwrap();
    let (_, scalar) = value(
        worker,
        block,
        Operation::Constant(ScalarConstant::Integer(100)),
        plan.returned_scalar,
        plan.source.returned,
    );
    let (_, payload) = value(
        worker,
        block,
        Operation::AggregateConstruct {
            aggregate: plan.captured_payload,
            fields: vec![scalar],
        },
        plan.captured_payload,
        plan.source.returned,
    );
    let (_, owner) = value(
        worker,
        block,
        Operation::HeapAllocate {
            owner: plan.captured_type,
            payload,
        },
        plan.captured_type,
        plan.source.returned,
    );
    let (_, replacement) = value(
        worker,
        block,
        Operation::ClosureConstruct {
            closure: plan.concrete.layout,
            thunk: plan.concrete.thunk,
            captures: vec![ClosureCaptureOperand::Owned(owner)],
        },
        plan.concrete.layout,
        plan.source.returned,
    );
    worker
        .set_terminator(
            block,
            TerminatorKind::Return {
                values: vec![replacement],
            },
            Origin::Source(plan.source.returned),
        )
        .unwrap();
    // Generic SSA must regard this as legal independent ownership, but this
    // worker is not the exact source-authorized identity anymore.
    check(&fixture, [false, true]);
}

#[test]
#[ignore = "RCB05 staged physical lexical retirement mutation prototype"]
fn after_reads_but_before_real_output_drop_is_not_lexical_retirement() {
    let mut fixture = fixture();
    let [a, _] = fixture.emitted;
    let caller = fixture
        .program
        .module_mut(fixture.module)
        .unwrap()
        .function_mut(a.drop.function())
        .unwrap();
    let block = caller.entry_block().unwrap();
    let instructions = &mut caller.blocks[block.index()].instructions;
    let from = instructions.iter().position(|id| *id == a.drop).unwrap();
    let drop = instructions.remove(from);
    let read = instructions
        .iter()
        .position(|id| *id == a.reads[1])
        .unwrap();
    instructions.insert(read + 1, drop);
    // This is legal ordinary linear ownership (both actual calls precede
    // Drop), but observable destruction now precedes the promised line.
    check(&fixture, [false, true]);
}

#[test]
#[ignore = "RCB05 staged invalid SSA negative separate from source-specific mutations"]
fn duplicate_drop_and_drop_before_second_invoke_fail_normal_ownership() {
    for duplicate in [false, true] {
        let mut fixture = fixture();
        let [a, _] = fixture.emitted;
        let caller = fixture
            .program
            .module_mut(fixture.module)
            .unwrap()
            .function_mut(a.drop.function())
            .unwrap();
        let block = caller.entry_block().unwrap();
        if duplicate {
            let saved = caller.blocks[block.index()].terminator.take().unwrap();
            let instruction = caller.instruction(a.drop).unwrap();
            let (operation, origin) = (instruction.operation.clone(), instruction.origin.clone());
            caller
                .append_instruction(block, operation, vec![], origin)
                .unwrap();
            caller.blocks[block.index()].terminator = Some(saved);
        } else {
            let instructions = &mut caller.blocks[block.index()].instructions;
            let from = instructions.iter().position(|id| *id == a.drop).unwrap();
            let drop = instructions.remove(from);
            let read = instructions
                .iter()
                .position(|id| *id == a.reads[1])
                .unwrap();
            instructions.insert(read, drop);
        }
        let failure = verify_program(&fixture.program)
            .expect_err("invalid linear program is refused before identity replay");
        assert!(
            failure
                .errors
                .iter()
                .any(|error| matches!(error.kind, VerifyErrorKind::ValueUnavailable { .. })),
            "normal ownership specifically rejects unavailable owner: {failure:?}"
        );
    }
}
