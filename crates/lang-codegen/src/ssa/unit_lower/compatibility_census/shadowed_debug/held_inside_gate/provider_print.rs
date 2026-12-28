//! Authenticate the actual borrowed element, its direct print, and its loop-edge end.
use super::{EntityId, Function, Operation, Origin, Span, SsaLoanKind, from_same_producer};
use crate::ssa::model::{Instruction, InstructionId};

pub(super) fn actual_provider_print(
    function: &Function,
    element: &Instruction,
    call: Span,
) -> (InstructionId, InstructionId) {
    let same = |actual, expected| from_same_producer(function, actual, expected);
    let [place @ EntityId::Place(_)] = element.results.as_slice() else {
        panic!("actual provider element place");
    };
    let [binding] = function.instructions.iter().filter(|row|
        matches!(row.operation, Operation::BorrowBegin { place: actual, kind: SsaLoanKind::Shared }
            if same(EntityId::Place(actual), *place))
    ).collect::<Vec<_>>()[..] else { panic!("one actual Shared element binding") };
    let [binding_loan @ EntityId::Loan(_)] = binding.results.as_slice() else {
        panic!("actual element loan");
    };
    let [print] = function
        .instructions
        .iter()
        .filter(|row| {
            row.origin == Origin::Source(call)
                && matches!(row.operation, Operation::PrintString { .. })
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual authored provider print")
    };
    let Operation::PrintString { value } = print.operation else {
        unreachable!()
    };
    // The MoveOnly Shared binding is lent directly by borrowed_move_only_loan
    // before the generic reborrow path. It remains live until loop fallthrough.
    assert!(same(EntityId::Loan(value), *binding_loan));
    let end = |loan| {
        let [row] = function
            .instructions
            .iter()
            .filter(|row| {
                matches!(row.operation, Operation::BorrowEnd { loan: actual }
                if same(EntityId::Loan(actual), loan))
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual loan end")
        };
        row.id
    };
    (print.id, end(*binding_loan))
}
