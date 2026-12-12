use super::routing::{routes_from_entry, routes_with_sibling};
use crate::ssa::{
    model::{EntityId, LoanKind, Operation, Program},
    verify::verify_program,
};

const PROVIDER: &str = r#"
fun pick(): Int { println("index"); return 0 }
fun store(inout cell: Int): Unit { cell = 17 }
"#;
const CALLER: &str = r#"
fun edit(inout items: Array<Int>): Unit { store(&items[pick()]) }
fun entry(): Unit {
    var items = arrayOf<Int>(0, 1)
    edit(&items)
    if (items[0] == 17) { println("changed") }
}
"#;

#[test]
fn inout_array_actual_projects_exactly_one_child_loan_in_both_layouts() {
    let single = routes_from_entry(&format!("{PROVIDER}{CALLER}"), "entry");
    let project = routes_with_sibling(
        &format!("import q.pick\nimport q.store\n{CALLER}"),
        PROVIDER,
        false,
    );
    for (result, routes) in [single, project] {
        let program = result.expect("ordinary Unit lowering");
        verify_program(&program).expect("SSA and ownership verification");
        assert_single_child(&program, &routes);
    }
}

fn assert_single_child(program: &Program, routes: &[String]) {
    let module = &program.modules[0];
    let find = |name: &str| {
        let needle = format!(".{name}.d");
        module
            .functions
            .iter()
            .find(|f| f.name.contains(&needle))
            .unwrap()
    };
    let edit = find("edit");
    assert!(routes.contains(&edit.name), "{routes:?}");
    let pick = find("pick").id;
    let store = find("store").id;
    let [EntityId::Loan(parent)] = edit.blocks[0].parameters.as_slice() else {
        panic!("one caller Inout loan");
    };
    let mut index = None;
    let mut place = None;
    let mut child = None;
    let mut dispatched = false;
    let mut ended = false;
    for instruction in &edit.instructions {
        match &instruction.operation {
            Operation::DirectCall {
                callee, arguments, ..
            } if *callee == pick => {
                let [EntityId::Value(value)] = instruction.results.as_slice() else {
                    panic!("index value");
                };
                assert!(arguments.is_empty() && index.replace(*value).is_none());
            }
            Operation::ContainerElementPlace {
                owner,
                index: chosen,
            } => {
                assert_eq!(*owner, EntityId::Loan(*parent));
                assert_eq!(Some(*chosen), index);
                let [EntityId::Place(projected)] = instruction.results.as_slice() else {
                    panic!("projected place");
                };
                assert!(place.replace(*projected).is_none());
            }
            Operation::BorrowBegin {
                place: borrowed,
                kind: LoanKind::Exclusive,
            } => {
                assert_eq!(Some(*borrowed), place);
                let [EntityId::Loan(loan)] = instruction.results.as_slice() else {
                    panic!("projected loan");
                };
                assert_ne!(*loan, *parent);
                assert!(child.replace(*loan).is_none());
            }
            Operation::DirectCall {
                callee,
                receiver,
                arguments,
            } if *callee == store => {
                assert!(receiver.is_none());
                assert_eq!(arguments.as_slice(), [EntityId::Loan(child.unwrap())]);
                assert!(!dispatched && !ended);
                dispatched = true;
            }
            Operation::BorrowEnd { loan } => {
                assert_eq!(Some(*loan), child);
                assert!(dispatched && !ended);
                ended = true;
            }
            _ => {}
        }
    }
    assert!(
        ended,
        "one child is ended after the actual call, not the parent"
    );
}
