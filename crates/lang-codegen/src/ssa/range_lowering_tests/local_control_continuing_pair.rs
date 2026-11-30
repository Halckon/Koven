//! Only the checked distinct-root lanes: the sibling is not read in either arm.
use super::super::support::{Pipeline, lower, lower_positive};
use crate::{
    native_tests::boxed_enum_tests::{assert_success, run_counted_allocations_in_order},
    ssa::model::{Edge, EntityId, FunctionId, Operation, Program, TerminatorKind},
};

const CONTROL: &str = "if(flag){read(part)}else{read(part)}";

#[test]
fn ordinary_two_root_continuing_branch_keeps_sibling_live_through_merge() {
    let source = format!(
        r#"
    fun read(view:View<String>):Unit{{for (item in view){{println(item)}}}}
    fun consume(own root:List<String>):Unit{{println("consume")}}
    fun scan(flag:Boolean):Unit{{
        val root=listOf("first")
        val other=listOf("second")
        block {{
            borrow val part=take(root,1)
            borrow val sibling=take(other,1)
            {CONTROL}
            read(part)
            read(sibling)
        }}
        consume(root)
        consume(other)
    }}
    fun main():Unit{{scan(true);scan(false)}}
    "#
    );
    for pipeline in [Pipeline::Unit, Pipeline::UnitReversed] {
        let lowered = lower_positive(&source, CONTROL, pipeline);
        let span = lowered.expected_span;
        let (program, entry) = lowered.require_success("actual dual lexical cut");
        verify_edges(&program, entry, span);
        let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        let native = run_counted_allocations_in_order(&llvm, &[0, 1, 2, 3]);
        assert_success(
            &native,
            b"first\nfirst\nsecond\nconsume\nconsume\nfirst\nfirst\nsecond\nconsume\nconsume\n",
        );
        for (text, fragment) in [
            (
                source.replace(CONTROL, "if(flag){read(sibling)}else{read(part)}"),
                "if(flag){read(sibling)}else{read(part)}",
            ),
            (
                source.replace(
                    "read(part)\n            read(sibling)",
                    "read(sibling)\n            read(part)",
                ),
                CONTROL,
            ),
            (
                source.replace(
                    "consume(root)\n        consume(other)",
                    "consume(other)\n        consume(root)",
                ),
                CONTROL,
            ),
        ] {
            let lowered = lower(&text, fragment, pipeline);
            let error = lowered
                .result
                .err()
                .expect("wrong lane or own delivery order");
            assert_eq!(error.kind, crate::ssa::LoweringErrorKind::UnsupportedNode);
            assert_eq!(error.span, Some(lowered.expected_span));
        }
    }
}

fn verify_edges(program: &Program, entry: FunctionId, span: lang_frontend::source::Span) {
    use std::collections::{BTreeMap, BTreeSet};
    let module = program.module(entry.module()).unwrap();
    let (f, selected) = module
        .functions
        .iter()
        .find_map(|f| {
            f.blocks.iter().find_map(|block| {
                let end = block.terminator.as_ref()?;
                if end.origin.span() == span
                    && let TerminatorKind::Conditional {
                        when_true,
                        when_false,
                        ..
                    } = &end.kind
                {
                    return Some((f, [when_true, when_false]));
                }
                None
            })
        })
        .unwrap();
    let producer = |id| f.instructions.iter().find(|i| i.results.contains(&id));
    let place_owner = |id| {
        let Operation::RootPlace { owner } = producer(id).unwrap().operation else {
            panic!("canonical source place");
        };
        EntityId::Value(owner)
    };
    let loan_place = |id| {
        let Operation::BorrowBegin { place, .. } = producer(id).unwrap().operation else {
            panic!("actual shared call borrow");
        };
        EntityId::Place(place)
    };
    let rows: Vec<_> = f
        .instructions
        .iter()
        .filter_map(|i| {
            let Operation::RangeCall { source, .. } = i.operation else {
                return None;
            };
            let [view @ EntityId::Value(_), protecting @ EntityId::Loan(_)] = i.results.as_slice()
            else {
                panic!("verified Range and protection");
            };
            Some((
                place_owner(loan_place(EntityId::Loan(source))),
                *view,
                *protecting,
                EntityId::Loan(source),
            ))
        })
        .collect();
    let [left, right] = rows.as_slice() else {
        panic!("two real descriptors");
    };
    assert_ne!(left.0, right.0);
    assert_ne!(left.1, right.1);
    assert_ne!(left.2, right.2);
    assert_ne!(left.3, right.3);
    let trace = |edge: &Edge| {
        let mut edge = edge.clone();
        let mut seen = BTreeSet::new();
        let mut aliases = BTreeMap::new();
        let mut events = Vec::new();
        let actual = |id, aliases: &BTreeMap<_, _>| aliases.get(&id).copied().unwrap_or(id);
        while seen.insert(edge.target) {
            let block = f.block(edge.target).unwrap();
            for (&param, &arg) in block.parameters.iter().zip(&edge.arguments) {
                aliases.insert(param, actual(arg, &aliases));
            }
            for instruction in block
                .instructions
                .iter()
                .map(|id| f.instruction(*id).unwrap())
            {
                let event = match &instruction.operation {
                    Operation::DirectCall {
                        callee, arguments, ..
                    } if module.function(*callee).unwrap().name.contains("read") => {
                        let [arg] = arguments.as_slice() else {
                            panic!("one observer");
                        };
                        let place = actual(loan_place(actual(*arg, &aliases)), &aliases);
                        let view = actual(place_owner(place), &aliases);
                        ("read", rows.iter().position(|row| row.1 == view).unwrap())
                    }
                    Operation::RangeEnd { view, source } => {
                        let view = actual(EntityId::Value(*view), &aliases);
                        let lane = rows.iter().position(|row| row.1 == view).unwrap();
                        assert_eq!(actual(EntityId::Loan(*source), &aliases), rows[lane].2);
                        ("range-end", lane)
                    }
                    Operation::BorrowEnd { loan } => {
                        let Some(lane) = rows
                            .iter()
                            .position(|row| row.3 == actual(EntityId::Loan(*loan), &aliases))
                        else {
                            continue;
                        };
                        ("source-end", lane)
                    }
                    Operation::DirectCall {
                        callee, arguments, ..
                    } if module.function(*callee).unwrap().name.contains("consume") => {
                        let [arg] = arguments.as_slice() else {
                            panic!("one own delivery");
                        };
                        (
                            "move",
                            rows.iter()
                                .position(|row| row.0 == actual(*arg, &aliases))
                                .unwrap(),
                        )
                    }
                    Operation::Drop { owner } => {
                        assert!(
                            rows.iter()
                                .all(|row| row.0 != actual(EntityId::Value(*owner), &aliases))
                        );
                        continue;
                    }
                    _ => continue,
                };
                events.push((block.id, event));
            }
            match &block.terminator.as_ref().unwrap().kind {
                TerminatorKind::Branch(next) => edge = next.clone(),
                TerminatorKind::Return { .. } => return (seen, events),
                _ => panic!("bounded lexical branch must continue"),
            }
        }
        panic!("unexpected cycle");
    };
    let (yes_blocks, yes) = trace(selected[0]);
    let (no_blocks, no) = trace(selected[1]);
    for events in [&yes, &no] {
        assert_eq!(
            events.iter().map(|row| row.1).collect::<Vec<_>>(),
            [
                ("read", 0),
                ("read", 0),
                ("read", 1),
                ("range-end", 1),
                ("source-end", 1),
                ("range-end", 0),
                ("source-end", 0),
                ("move", 0),
                ("move", 1)
            ]
        );
        assert!(
            yes_blocks.contains(&events[2].0) && no_blocks.contains(&events[2].0),
            "sibling only observed at real shared continuation"
        );
    }
    assert_ne!(yes[0].0, no[0].0);
}
