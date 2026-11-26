//! Exact nearest legal alternative for a child borrowing an owned List field.
use crate::{
    native_tests::boxed_enum_tests::unit_source::UnitSource,
    ssa::model::{
        BlockId, ClosureCaptureOperand, Edge, EntityId, Function, Instruction, Operation,
        TerminatorKind,
    },
};
use lang_frontend::name_resolution::SymbolKind;

const SOURCE: &str = r#"fun read(xs: List<Int>) {}
fun run(own xs: List<Int>) {
            val outer: move () -> Unit = move {
                var f: () -> Unit = { read(xs) }
                for (_ in listOf(1)) {}
                val used = f()
            }
            val used = outer()
        }"#;

#[test]
fn exact_enclosing_owned_list_loop_contract_borrows_same_field_through_exhaustion() {
    for unit in [
        UnitSource::analyze("enclosing-owned-list-loop.ko", SOURCE),
        UnitSource::analyze_rooted("enclosing-owned-list-loop.ko", SOURCE),
    ] {
        let unit = unit.unwrap();
        unit.assert_frontend_clean();
        assert_eq!(unit.ownership().iterations().len(), 1);
        let (program, id) = unit
            .lower_entry(unit.declaration("run", SymbolKind::Function))
            .unwrap_or_else(|e| panic!("{e:?} at {:?}", e.span.map(|s| unit.sources().slice(s))));
        crate::ssa::verify::verify_program(&program).unwrap();
        let module = program.module(id.module()).unwrap();
        let run = module.function(id).unwrap();
        let [EntityId::Value(xs)] = run.blocks[0].parameters.as_slice() else {
            panic!("one owned List input");
        };
        let (outer_form, outer) = run
            .instructions
            .iter()
            .find_map(|op| match &op.operation {
                Operation::ClosureConstruct {
                    captures, thunk, ..
                } if captures.as_slice() == [ClosureCaptureOperand::Owned(*xs)] => {
                    Some((op, module.function(*thunk).unwrap()))
                }
                _ => None,
            })
            .expect("parent owns the actual original argument, not the idle List");
        let [outer_value] = outer_form.results.as_slice() else {
            panic!("physical outer closure");
        };
        assert_eq!(run.instructions.iter().filter(|op| matches!(op.operation,Operation::Drop{owner} if EntityId::Value(owner)==*outer_value)).count(),1);
        assert!(
            !run.instructions
                .iter()
                .any(|op| matches!(op.operation,Operation::Drop{owner} if owner==*xs))
        );
        let [EntityId::Loan(environment)] = outer.blocks[0].parameters.as_slice() else {
            panic!("ordinary readonly parent environment");
        };
        let field = outer
            .instructions
            .iter()
            .find_map(|op| match (&op.operation, op.results.as_slice()) {
                (Operation::SharedFieldLoan { base, field: 0 }, [EntityId::Loan(field)])
                    if base == environment =>
                {
                    Some(*field)
                }
                _ => None,
            })
            .expect("real List field of the parent");
        let (child, child_loan) = outer
            .instructions
            .iter()
            .find_map(|op| match &op.operation {
                Operation::ClosureConstruct { captures, .. } => match captures.as_slice() {
                    [ClosureCaptureOperand::Shared(loan)] => Some((op, *loan)),
                    _ => None,
                },
                _ => None,
            })
            .expect("child borrows, never owns the List");
        assert!(
            outer
                .instructions
                .iter()
                .any(|op| op.results == [EntityId::Loan(child_loan)]
                    && matches!(op.operation,Operation::SharedReborrow{source}if source==field))
        );
        let [child_value] = child.results.as_slice() else {
            panic!("actual child construction");
        };

        let is = |inst: &Instruction, text| unit.sources().slice(inst.origin.span()) == Ok(text);
        let call = outer
            .instructions
            .iter()
            .find(|op| is(op, "f()") && matches!(op.operation, Operation::CallableInvoke { .. }))
            .expect("the actual terminal f call");
        let Operation::CallableInvoke { callable, .. } = call.operation else {
            unreachable!()
        };
        assert!(from_only(outer, EntityId::Value(callable), *child_value));
        let header = outer
            .blocks
            .iter()
            .find(|block| match &block.terminator.as_ref().unwrap().kind {
                TerminatorKind::Conditional { when_true, .. } => {
                    reaches(outer, when_true.target, block.id)
                }
                _ => false,
            })
            .expect("ordinary idle provider loop backedge");
        let TerminatorKind::Conditional { when_false, .. } =
            &header.terminator.as_ref().unwrap().kind
        else {
            unreachable!()
        };
        assert_ne!(child.block, call.block);
        assert!(reaches(outer, child.block, header.id));
        assert!(reaches(outer, when_false.target, call.block));
        assert!(!reaches(outer, when_false.target, child.block));

        let drops:Vec<_>=outer.instructions.iter().filter(|op|matches!(op.operation,Operation::Drop{owner} if from_only(outer,EntityId::Value(owner),*child_value))).collect();
        let [retire] = drops.as_slice() else {
            panic!("exactly one child destruction");
        };
        assert!(ordered(outer, call, retire));
        let field_ends:Vec<_>=outer.instructions.iter().filter(|op| matches!(op.operation,Operation::BorrowEnd{loan} if from_only(outer,EntityId::Loan(loan),EntityId::Loan(field)))).collect();
        let [end] = field_ends.as_slice() else {
            panic!("exactly one retirement of the parent field loan");
        };
        assert!(ordered(outer, retire, end));
    }
}

fn edges(function: &Function, block: BlockId) -> [Option<&Edge>; 2] {
    match &function
        .block(block)
        .unwrap()
        .terminator
        .as_ref()
        .unwrap()
        .kind
    {
        TerminatorKind::Branch(edge) => [Some(edge), None],
        TerminatorKind::Conditional {
            when_true,
            when_false,
            ..
        } => [Some(when_true), Some(when_false)],
        _ => [None, None],
    }
}
fn reaches(function: &Function, start: BlockId, target: BlockId) -> bool {
    let mut work = vec![start];
    let mut seen = std::collections::BTreeSet::new();
    while let Some(block) = work.pop() {
        if block == target {
            return true;
        }
        if seen.insert(block) {
            work.extend(
                edges(function, block)
                    .into_iter()
                    .flatten()
                    .map(|edge| edge.target),
            );
        }
    }
    false
}
fn ordered(function: &Function, before: &Instruction, after: &Instruction) -> bool {
    if before.block == after.block {
        before.id.index() < after.id.index()
    } else {
        reaches(function, before.block, after.block)
            && !reaches(function, after.block, before.block)
    }
}
// Follow only real SSA block arguments. Every predecessor must lead back to
// the requested defining value; a different definition or an unseeded cycle
// does not certify this root.
fn from_only(function: &Function, value: EntityId, root: EntityId) -> bool {
    let mut work = vec![value];
    let mut seen = std::collections::BTreeSet::new();
    let mut founded = false;
    while let Some(value) = work.pop() {
        if value == root {
            founded = true;
            continue;
        }
        if !seen.insert(value) {
            continue;
        }
        let Some((target, index)) = function.blocks.iter().find_map(|block| {
            block
                .parameters
                .iter()
                .position(|id| *id == value)
                .map(|index| (block.id, index))
        }) else {
            return false;
        };
        let mut incoming = function
            .blocks
            .iter()
            .flat_map(|block| edges(function, block.id))
            .flatten()
            .filter(|edge| edge.target == target)
            .peekable();
        if incoming.peek().is_none() {
            return false;
        }
        work.extend(incoming.map(|edge| edge.arguments[index]));
    }
    founded
}
