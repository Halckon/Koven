use super::route;
use crate::ssa::{
    model::{EntityId, LoanKind, Operation},
    verify::verify_program,
};

#[test]
fn inout_array_assignment_refine_projects_one_child_of_the_caller_loan() {
    for (element, index, replacement, completes) in [
        ("Int", "0", "2", true),
        ("UByte", "0", "2u", true),
        ("Int", "return", "2", false),
        ("UByte", "return", "makeByte(19)", false),
        ("Int", "0", "return", false),
    ] {
        let source = format!(
            "fun makeByte(n: Int): UByte = n.toUByte()\n\
             fun f(inout xs: Array<{element}>): Unit {{ xs[{index}] = {replacement} }}"
        );
        let (result, refined) = route(&source);
        assert!(refined, "{source}");
        let program = result.unwrap_or_else(|error| panic!("{source}: {error:?}"));
        verify_program(&program).expect("ordinary ownership and SSA verification");
        let f = program.modules[0]
            .functions
            .iter()
            .find(|f| f.name.starts_with("koven.p.f.d"))
            .unwrap();
        let [EntityId::Loan(parent)] = f.blocks[0].parameters.as_slice() else {
            panic!("expected the caller's Inout loan");
        };
        let selects = f
            .instructions
            .iter()
            .filter_map(|instruction| match instruction.operation {
                Operation::ContainerElementPlace { owner, .. } => {
                    Some((owner, instruction.results.as_slice()))
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        let writes = f
            .instructions
            .iter()
            .filter_map(|instruction| match instruction.operation {
                Operation::LoanMutate { loan, .. } => Some(loan),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert!(!f.instructions.iter().any(|instruction| matches!(
            instruction.operation,
            Operation::BorrowEnd { loan } if loan == *parent
        )));
        if !completes {
            assert!(selects.is_empty() && writes.is_empty(), "{source}");
            continue;
        }
        let [(EntityId::Loan(owner), [EntityId::Place(place)])] = selects.as_slice() else {
            panic!("expected one caller-rooted element projection: {selects:?}");
        };
        assert_eq!(*owner, *parent);
        let [child] = writes.as_slice() else {
            panic!("expected one element write: {writes:?}");
        };
        assert_ne!(*child, *parent);
        let begin = f
            .instructions
            .iter()
            .position(|instruction| {
                matches!(
                    instruction.operation,
                    Operation::BorrowBegin { place: borrowed, kind: LoanKind::Exclusive }
                        if borrowed == *place
                ) && instruction.results.as_slice() == [EntityId::Loan(*child)]
            })
            .expect("child loan of the projected place");
        let write = f
            .instructions
            .iter()
            .position(|instruction| {
                matches!(
                    instruction.operation,
                    Operation::LoanMutate { loan, .. } if loan == *child
                )
            })
            .unwrap();
        let ends = f
            .instructions
            .iter()
            .enumerate()
            .filter_map(|(i, instruction)| {
                matches!(
                    instruction.operation,
                    Operation::BorrowEnd { loan } if loan == *child
                )
                .then_some(i)
            })
            .collect::<Vec<_>>();
        let [end] = ends.as_slice() else {
            panic!("expected one end of the child loan: {ends:?}");
        };
        assert!(begin < write && write < *end);
    }
}
