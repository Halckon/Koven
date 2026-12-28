//! Independent oracle-only mutations, not claims about generic verifier acceptance.
use super::*;

pub(super) fn check(program: &Program, function: &Function, src: &Source, accepted: Acceptance) {
    let mut wrong_flag = function.clone();
    let term = wrong_flag.blocks[accepted.flag.index()]
        .terminator
        .as_mut()
        .unwrap();
    let TerminatorKind::Conditional {
        when_true,
        when_false,
        ..
    } = &mut term.kind
    else {
        unreachable!()
    };
    std::mem::swap(when_true, when_false);
    assert!(oracle(program, &wrong_flag, src).is_err());

    let mut no_end = function.clone();
    let end = function.instruction(accepted.first_action_end).unwrap();
    let instructions = &mut no_end.blocks[end.block.index()].instructions;
    let index = instructions.iter().position(|id| *id == end.id).unwrap();
    instructions.remove(index);
    assert!(oracle(program, &no_end, src).is_err());

    // The selected capture is carried by its closure-owned environment.
    // Mutate a first-site End to target that actual capture before the
    // selected holder is retired; do not claim that generic SSA accepts
    // this mutation or require an explicit capture end on closure Drop.
    let mut premature_capture_end = function.clone();
    premature_capture_end.instructions[accepted.first_action_end.index()].operation =
        Operation::BorrowEnd {
            loan: accepted.first_capture,
        };
    assert!(matches!(
        oracle(program, &premature_capture_end, src),
        Err("capture loan ended while holder live")
    ));

    let mut wrong_action = function.clone();
    let Operation::MapWithValue { action, .. } =
        &mut wrong_action.instructions[accepted.first_map.index()].operation
    else {
        unreachable!()
    };
    assert_ne!(*action, accepted.next_action);
    *action = accepted.next_action;
    assert!(matches!(
        oracle(program, &wrong_action, src),
        Err("wrong Map source, key, holder or cleanup boundary")
    ));

    let mut wrong_key = function.clone();
    wrong_key.instructions[accepted.first_key.index()].operation =
        Operation::Constant(ScalarConstant::Integer(99));
    assert!(matches!(
        oracle(program, &wrong_key, src),
        Err("wrong authored key")
    ));
    // Mutation checks use actual concrete formations, never synthetic IDs.
    let [left, right] = accepted
        .formations
        .map(|id| function.instruction(id).unwrap());
    let Operation::ClosureConstruct {
        thunk: other_thunk,
        ref captures,
        ..
    } = right.operation
    else {
        unreachable!()
    };
    let mut wrong_thunk = function.clone();
    let Operation::ClosureConstruct { thunk, .. } =
        &mut wrong_thunk.instructions[left.id.index()].operation
    else {
        unreachable!()
    };
    assert_ne!(*thunk, other_thunk);
    *thunk = other_thunk;
    assert!(matches!(
        oracle(program, &wrong_thunk, src),
        Err("wrong source-qualified closure thunk")
    ));

    let mut wrong_capture = function.clone();
    let Operation::ClosureConstruct {
        captures: actual, ..
    } = &mut wrong_capture.instructions[left.id.index()].operation
    else {
        unreachable!()
    };
    assert_ne!(actual.as_slice(), captures.as_slice());
    actual.clone_from(captures);
    assert!(matches!(
        oracle(program, &wrong_capture, src),
        Err("formation/capture identity")
    ));

    let mut wrong_hit = function.clone();
    let term = wrong_hit.blocks[accepted.first_result.index()]
        .terminator
        .as_mut()
        .unwrap();
    let TerminatorKind::Conditional {
        when_true,
        when_false,
        ..
    } = &mut term.kind
    else {
        unreachable!()
    };
    std::mem::swap(when_true, when_false);
    assert!(matches!(
        oracle(program, &wrong_hit, src),
        Err("wrong result output polarity" | "wrong cleanup/output on actual exit")
    ));
    // The incoming Shared Map formal is not a call-owned child loan.
    let entry = function.block(function.entry_block().unwrap()).unwrap();
    let EntityId::Loan(table) = entry.parameters[0] else {
        panic!("actual incoming Map loan")
    };
    let mut incoming_end = function.clone();
    incoming_end.instructions[accepted.first_action_end.index()].operation =
        Operation::BorrowEnd { loan: table };
    assert_eq!(
        oracle(program, &incoming_end, src).err(),
        Some("ended imported Map loan")
    );
}
