//! Exercise only the ordinary checked permission and the actual provider it selects.
use super::super::local_control::support::{Pipeline, lower, lower_positive};
use crate::native_tests::boxed_enum_tests::{assert_success, run_counted_allocations_in_order};

const BRANCH: &str = "if(flag){read(part)}else{read(part)}";

#[test]
fn ordinary_named_range_loop_observers_preserve_provider_and_final_owner() {
    let source = format!(
        r#"
    fun read(part: View<Int>): Unit {{ println("read") }}
    fun other(part: View<Int>): Unit {{ println("other") }}
    fun consume(own root: List<Int>): Unit {{ println("owner") }}
    fun scan(flag:Boolean):Unit {{
        val root=listOf(7,9)
        block {{
            borrow val part=take(root,2)
            for(item in part){{{BRANCH}}}
            read(part)
        }}
        consume(root)
    }}
    fun main():Unit{{scan(true);scan(false)}}
    "#
    );
    for pipeline in [Pipeline::Unit, Pipeline::UnitReversed] {
        for (input, expected) in [
            (
                source.clone(),
                b"read\nread\nread\nowner\nread\nread\nread\nowner\n".as_slice(),
            ),
            (
                source.replace("take(root,2)", "take(root,0)"),
                b"read\nowner\nread\nowner\n".as_slice(),
            ),
        ] {
            let lowered = lower_positive(&input, BRANCH, pipeline);
            let span = lowered.expected_span;
            let (program, entry) =
                lowered.require_success("verified exact named Range provider/branch");
            assert_same_backedge(&program, entry, span);
            let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
            assert_success(&run_counted_allocations_in_order(&llvm, &[0, 1]), expected);
        }
        for wrong in [
            "if(!flag){read(part)}else{read(part)}",
            "if(flag){read(part)}else{other(part)}",
        ] {
            let input = source.replace(BRANCH, wrong);
            let lowered = lower(&input, wrong, pipeline);
            let error = lowered.result.err().expect("unproved guard/observer");
            assert_eq!(error.kind, crate::ssa::LoweringErrorKind::UnsupportedNode);
            assert_eq!(error.span, Some(lowered.expected_span));
        }
    }
}

fn assert_same_backedge(
    program: &crate::ssa::model::Program,
    entry: crate::ssa::model::FunctionId,
    span: lang_frontend::source::Span,
) {
    use crate::ssa::model::{Operation, TerminatorKind};
    let module = program.module(entry.module()).unwrap();
    let (f, selected) = module
        .functions
        .iter()
        .find_map(|f| {
            f.blocks.iter().find_map(|block| {
                let end = block.terminator.as_ref()?;
                if end.origin.span() == span {
                    if let TerminatorKind::Conditional {
                        when_true,
                        when_false,
                        ..
                    } = &end.kind
                    {
                        return Some((f, [when_true, when_false]));
                    }
                }
                None
            })
        })
        .expect("actual source-qualified conditional");
    let [left, right] = selected.map(|edge| {
        let arm = f.block(edge.target).unwrap();
        assert!(arm.instructions.iter().all(|i| !matches!(
            f.instruction(*i).unwrap().operation, Operation::RangeEnd { .. } | Operation::Drop { .. }
        )));
        assert_eq!(arm.instructions.iter().filter(|i| {
            matches!(f.instruction(**i).unwrap().operation,
                Operation::DirectCall { callee, .. } if module.function(callee).unwrap().name.contains("read"))
        }).count(), 1);
        let TerminatorKind::Branch(to) = &arm.terminator.as_ref().unwrap().kind else {
            panic!("both observer arms actually continue");
        };
        to.target
    });
    assert_eq!(
        left, right,
        "both observer arms join before ending the element"
    );
    let join = f.block(left).unwrap();
    let TerminatorKind::Branch(back) = &join.terminator.as_ref().unwrap().kind else {
        panic!("real iteration latch branches back");
    };
    assert!(
        matches!(
            f.block(back.target)
                .unwrap()
                .terminator
                .as_ref()
                .unwrap()
                .kind,
            TerminatorKind::Conditional { .. }
        ),
        "latch returns to the original has-next test"
    );
    assert!(
        join.instructions.iter().any(|i| matches!(
            f.instruction(*i).unwrap().operation,
            Operation::BorrowEnd { .. }
        )),
        "the actual latch ends the current element loan before re-entering"
    );
    assert!(
        join.instructions.iter().all(|i| !matches!(
            f.instruction(*i).unwrap().operation,
            Operation::RangeEnd { .. } | Operation::Drop { .. }
        )),
        "the Range and backing are never disposed on the backedge"
    );
    assert_eq!(
        f.instructions
            .iter()
            .filter(|i| matches!(i.operation, Operation::RangeEnd { .. }))
            .count(),
        1
    );
}

#[path = "named_range_loop_read_continue.rs"]
mod read_continue;
