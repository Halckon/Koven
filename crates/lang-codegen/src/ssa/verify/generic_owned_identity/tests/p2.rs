//! P2 counterexamples: ordinary valid SSA is not necessarily the approved
//! source-specific concrete identity, payload, thunk or complete output path.
use super::*;

fn allocation(fixture: &Fixture, capture: ValueId) -> InstructionId {
    let caller = fixture
        .program
        .module(fixture.module)
        .unwrap()
        .function(capture.function())
        .unwrap();
    let Definition::InstructionResult {
        instruction,
        index: 0,
    } = caller.entity(EntityId::Value(capture)).unwrap().definition
    else {
        panic!("actual allocation definition");
    };
    instruction
}

#[test]
#[ignore = "RCB05 staged physical payload custody mutation, awaiting serialized validation"]
fn same_type_payload_swap_and_wrong_scalar_are_rejected_after_normal_verify() {
    let mut pair = fixture();
    let [a, b] = pair.emitted;
    let (first, second) = (allocation(&pair, a.capture), allocation(&pair, b.capture));
    swap_operations(&mut pair, first, second, |a, b| {
        let (
            Operation::HeapAllocate { payload: a, .. },
            Operation::HeapAllocate { payload: b, .. },
        ) = (a, b)
        else {
            panic!("allocations");
        };
        std::mem::swap(a, b);
    });
    // Both payloads are formed before either allocation. This is valid
    // ownership, correct types and dominance, but wrong authored resource.
    check(&pair, [false, false]);

    let mut wrong = fixture();
    let first = allocation(&wrong, wrong.emitted[0].capture);
    let caller = wrong
        .program
        .module_mut(wrong.module)
        .unwrap()
        .function_mut(first.function())
        .unwrap();
    let Operation::HeapAllocate { payload, .. } = caller.instruction(first).unwrap().operation
    else {
        panic!("allocate");
    };
    let Definition::InstructionResult { instruction, .. } =
        caller.entity(EntityId::Value(payload)).unwrap().definition
    else {
        panic!("payload");
    };
    let Operation::AggregateConstruct { fields, .. } =
        &caller.instruction(instruction).unwrap().operation
    else {
        panic!("aggregate");
    };
    let [scalar] = fields.as_slice() else {
        panic!("one authored field");
    };
    let Definition::InstructionResult { instruction, .. } =
        caller.entity(EntityId::Value(*scalar)).unwrap().definition
    else {
        panic!("literal");
    };
    caller.instructions[instruction.index()].operation =
        Operation::Constant(ScalarConstant::Integer(99));
    // Even unchanged SSA IDs, span, and layout are insufficient for scalar
    // identity; the source provided the exact literal value.
    check(&wrong, [false, true]);
}

#[test]
#[ignore = "RCB05 staged physical wrong-thunk-return mutation, awaiting serialized validation"]
fn same_thunk_origin_and_signature_with_wrong_int_is_rejected_after_normal_verify() {
    let mut wrong = fixture();
    let thunk = wrong.plans[0].concrete.thunk;
    let body = wrong
        .program
        .module_mut(wrong.module)
        .unwrap()
        .function_mut(thunk)
        .unwrap();
    let [block] = body.blocks.as_slice() else {
        panic!("thunk entry");
    };
    let [_, read, _] = block.instructions.as_slice() else {
        panic!("read body");
    };
    let read = *read;
    assert!(matches!(
        body.instruction(read).unwrap().operation,
        Operation::HeapFieldRead { field: 0, .. }
    ));
    // Preserve origin, signature, return SSA ID and loan/end. An ordinary
    // well-typed constant is not the actual source-owned field read.
    body.instructions[read.index()].operation = Operation::Constant(ScalarConstant::Integer(99));
    check(&wrong, [false, true]);
}

fn insert_after(
    fixture: &mut Fixture,
    anchor: InstructionId,
    operation: Operation,
    origin: Origin,
) {
    let caller = fixture
        .program
        .module_mut(fixture.module)
        .unwrap()
        .function_mut(anchor.function())
        .unwrap();
    let block = caller.entry_block().unwrap();
    let saved = caller.blocks[block.index()].terminator.take().unwrap();
    let (added, results) = caller
        .append_instruction(block, operation, vec![], origin)
        .unwrap();
    assert!(results.is_empty());
    let instructions = &mut caller.blocks[block.index()].instructions;
    assert_eq!(instructions.pop(), Some(added));
    let position = instructions.iter().position(|id| *id == anchor).unwrap();
    instructions.insert(position + 1, added);
    caller.blocks[block.index()].terminator = Some(saved);
}

fn reject_complete(fixture: &Fixture, expected_local: [bool; 2]) {
    let verified = verify_program_for_lowering(&fixture.program)
        .expect("extra output programs must pass ordinary SSA, not fail at its prerequisite");
    let index = PhysicalIndex::from_verified(&verified, fixture.module).unwrap();
    let routes = [
        (fixture.plans[0], fixture.emitted[0]),
        (fixture.plans[1], fixture.emitted[1]),
    ];
    for (i, (signature, receipt)) in routes.into_iter().enumerate() {
        assert_eq!(
            index.authenticate(signature, receipt).is_some(),
            expected_local[i]
        );
    }
    assert!(
        index.authenticate_all(&routes).is_none(),
        "complete source-specific effect cover rejects extra output"
    );
}

#[test]
#[ignore = "RCB05 staged complete caller output-cover mutations, awaiting serialized validation"]
fn extra_output_with_lexical_or_unassigned_origin_and_duplicate_actual_print_rejected() {
    for local_origin in [true, false] {
        let mut extra = fixture();
        let a = extra.emitted[0];
        let span = if local_origin {
            extra.plans[0].source.lexical_exit
        } else {
            extra.plans[0].source.caller
        };
        insert_after(
            &mut extra,
            a.print,
            Operation::PrintLiteral {
                bytes: b"extra\n".to_vec(),
            },
            Origin::Source(span),
        );
        // All selected route operations remain correct; only the complete
        // cover exposes an additional output even with an invented origin.
        reject_complete(&extra, [true, true]);
    }
    let mut duplicate = fixture();
    let a = duplicate.emitted[0];
    let caller = duplicate
        .program
        .module(duplicate.module)
        .unwrap()
        .function(a.print.function())
        .unwrap();
    let actual = caller.instruction(a.print).unwrap();
    let (op, origin) = (actual.operation.clone(), actual.origin.clone());
    assert!(matches!(op, Operation::PrintString { .. }));
    insert_after(&mut duplicate, a.print, op, origin);
    // An active shared string loan permits two normal reads, but source
    // authorizes exactly one print per matched line.
    reject_complete(&duplicate, [false, true]);
}
