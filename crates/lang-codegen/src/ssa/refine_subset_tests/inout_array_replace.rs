use super::routing::{routes_from_entry, routes_with_sibling};
use crate::ssa::{
    model::{EntityId, LoanKind, Operation, PlaceAccess, TerminatorKind},
    verify::verify_program,
};

#[test]
fn inout_array_replace_refines_and_retires_only_the_child() {
    let helper = "fun pick(): Int { println(\"index\"); return 0 }";
    for (replacement, commits) in [("17", true), ("return 23", false)] {
        let source = format!(
            "fun entry(inout items: Array<Int>): Int {{
                 return replace(&items[pick()], {replacement})
             }}"
        );
        let single = routes_from_entry(&format!("{helper}\n{source}"), "entry");
        let project = routes_with_sibling(&format!("import q.pick\n{source}"), helper, false);
        for (result, routes) in [single, project] {
            let program = result.expect("ordinary Unit lower");
            verify_program(&program).expect("ownership and SSA verification");
            let find = |marker: &str| {
                program.modules[0]
                    .functions
                    .iter()
                    .find(|f| f.name.contains(marker))
                    .unwrap()
            };
            let function = find(".entry.d");
            assert!(routes.contains(&function.name), "{routes:?}");
            let pick = find(".pick.d").id;
            let [EntityId::Loan(parent)] = function.blocks[0].parameters.as_slice() else {
                panic!("one incoming loan");
            };
            let mut steps = Vec::new();
            let mut index = None;
            let mut place = None;
            let mut child = None;
            let mut old = None;
            for instruction in &function.instructions {
                match &instruction.operation {
                    Operation::DirectCall { callee, .. } if *callee == pick => {
                        index = instruction.results.first().copied();
                        steps.push("index");
                    }
                    Operation::ContainerElementPlace {
                        owner,
                        index: selected,
                    } => {
                        assert_eq!(*owner, EntityId::Loan(*parent));
                        assert_eq!(index, Some(EntityId::Value(*selected)));
                        let [EntityId::Place(projected)] = instruction.results.as_slice() else {
                            panic!("selected element");
                        };
                        place = Some(*projected);
                        steps.push("place");
                    }
                    Operation::BorrowBegin {
                        place: borrowed,
                        kind: LoanKind::Exclusive,
                    } => {
                        assert_eq!(Some(*borrowed), place);
                        let [EntityId::Loan(loan)] = instruction.results.as_slice() else {
                            panic!("exclusive child");
                        };
                        assert_ne!(*loan, *parent);
                        child = Some(*loan);
                        steps.push("loan");
                    }
                    Operation::Read {
                        source: PlaceAccess::Loan(loan),
                    } if Some(*loan) == child => {
                        let [EntityId::Value(value)] = instruction.results.as_slice() else {
                            panic!("old stored value");
                        };
                        old = Some(*value);
                        steps.push("read old");
                    }
                    Operation::LoanMutate { loan, .. } => {
                        assert_eq!(Some(*loan), child);
                        steps.push("store new");
                    }
                    Operation::BorrowEnd { loan } => {
                        assert_eq!(Some(*loan), child);
                        steps.push("end");
                    }
                    _ => {}
                }
            }
            if commits {
                assert_eq!(
                    steps,
                    ["index", "place", "loan", "read old", "store new", "end"]
                );
                let old = old.expect("old scalar");
                assert!(function.blocks.iter().any(|block| matches!(
                    block.terminator.as_ref().map(|term| &term.kind),
                    Some(TerminatorKind::Return { values }) if values.as_slice() == [old]
                )));
            } else {
                assert_eq!(steps, ["index", "place", "loan", "end"]);
            }
        }
    }
}
