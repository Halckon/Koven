//! Physical replacements for legacy owner/availability selector assertions.
use super::*;
use crate::ssa::model::{
    Block, ClosureCaptureOperand, Edge, EntityId, EntityType, Function, Instruction, Operation,
    TerminatorKind,
};

#[test]
fn ordinary_direct_shared_preserves_the_initial_and_steady_physical_pairs() {
    check_mixed_source();
    for rooted in [false, true] {
        let unit = analyze(SOURCE, rooted).unwrap();
        let run_id = unit.declaration("run", SymbolKind::Function);
        let (program, function) = unit.lower_entry(run_id).unwrap();
        verify_program(&program).unwrap();
        let run = program
            .module(function.module())
            .unwrap()
            .function(function)
            .unwrap();
        check_pairs(run);
    }
}

fn check_pairs(run: &Function) {
    let entry = run.block(run.entry_block().unwrap()).unwrap();
    let [xs, ys, EntityId::Loan(flags)] = entry.parameters.as_slice() else {
        panic!("actual entry roots and borrowed flags");
    };
    let formations = run
        .instructions
        .iter()
        .filter_map(formed)
        .collect::<Vec<_>>();
    let [
        (initial, x_holder, x_child, x_layout),
        (first, first_holder, first_child, y_layout),
        (repeat, later_holder, later_child, later_layout),
    ] = formations.as_slice()
    else {
        panic!("one initial formation and two actual guarded ys formations");
    };
    assert_eq!(initial.block, entry.id);
    assert_eq!(capture_root(run, *x_child), *xs);
    assert_ne!(x_layout, y_layout);
    assert_eq!(y_layout, later_layout);
    assert_ne!(first_holder, later_holder);
    assert_ne!(first_child, later_child);
    let protecting = run
        .instructions
        .iter()
        .find_map(|op| {
            matches!(op.operation, Operation::SharedReborrow { source } if source == *flags)
                .then(|| op.results[0])
        })
        .expect("actual guard provider");
    let entry_edge = goto(entry);
    let first_guard = run.block(entry_edge.target).unwrap();
    let (taken, empty) = branch(first_guard);
    assert_eq!(taken.target, first.block);
    assert_eq!(
        map(run, taken, map(run, entry_edge, *ys)),
        capture_root(run, *first_child)
    );
    let original = map(run, entry_edge, *x_holder);
    let child = map(run, entry_edge, *x_child);
    let source = map(run, entry_edge, protecting);
    let exit_x = map(run, empty, original);
    assert!(empty.arguments.contains(&child));
    assert!(
        !empty.arguments.iter().any(|entity| {
            run.entity(*entity)
                .is_some_and(|row| row.ty == EntityType::Value(*y_layout))
        }),
        "zero path has no ys holder or ys child"
    );
    check_terminal(run, empty, exit_x, map(run, empty, source));

    let first_edge = goto(run.block(first.block).unwrap());
    let repeat_edge = goto(run.block(repeat.block).unwrap());
    assert_eq!(first_edge.target, repeat_edge.target);
    let header = run.block(first_edge.target).unwrap();
    let (taken, exhausted) = branch(header);
    assert_eq!(taken.target, repeat.block);
    let current = map(run, first_edge, *first_holder);
    let current_child = map(run, first_edge, *first_child);
    assert_eq!(map(run, repeat_edge, *later_holder), current);
    assert_eq!(map(run, repeat_edge, *later_child), current_child);
    let current_root = map(run, first_edge, capture_root(run, *first_child));
    assert_eq!(
        map(run, taken, current_root),
        capture_root(run, *later_child)
    );
    assert!(exhausted.arguments.contains(&current_child));
    // Trace the same original provider through actual first and steady edges.
    let source = map(
        run,
        taken,
        map(
            run,
            first_edge,
            capture_origin(run, first_guard, source, first.block),
        ),
    );
    let steady_source = map(run, repeat_edge, source);
    check_terminal(
        run,
        exhausted,
        map(run, exhausted, current),
        map(run, exhausted, steady_source),
    );
}

fn capture_origin(
    run: &Function,
    guard: &Block,
    source: EntityId,
    target: crate::ssa::model::BlockId,
) -> EntityId {
    let (edge, _) = branch(guard);
    assert_eq!(edge.target, target);
    map(run, edge, source)
}

fn formed(
    op: &Instruction,
) -> Option<(
    &Instruction,
    EntityId,
    EntityId,
    crate::ssa::model::SsaTypeId,
)> {
    let Operation::ClosureConstruct {
        closure, captures, ..
    } = &op.operation
    else {
        return None;
    };
    let [ClosureCaptureOperand::Shared(child)] = captures.as_slice() else {
        return None;
    };
    let [holder] = op.results.as_slice() else {
        return None;
    };
    Some((op, *holder, EntityId::Loan(*child), *closure))
}

fn capture_root(run: &Function, child: EntityId) -> EntityId {
    let begin = run
        .instructions
        .iter()
        .find(|op| op.results == [child])
        .unwrap();
    let Operation::BorrowBegin { place, .. } = begin.operation else {
        panic!("actual child formation");
    };
    let root = run
        .instructions
        .iter()
        .find(|op| op.results == [EntityId::Place(place)])
        .unwrap();
    let Operation::RootPlace { owner } = root.operation else {
        panic!("exact captured owned root");
    };
    EntityId::Value(owner)
}

fn map(run: &Function, edge: &Edge, argument: EntityId) -> EntityId {
    let mut columns = edge
        .arguments
        .iter()
        .enumerate()
        .filter_map(|(index, entity)| (*entity == argument).then_some(index));
    let column = columns
        .next()
        .unwrap_or_else(|| panic!("missing physical edge column for {argument:?}"));
    assert!(
        columns.next().is_none(),
        "duplicate physical edge column for {argument:?}"
    );
    run.block(edge.target).unwrap().parameters[column]
}

fn goto(block: &Block) -> &Edge {
    let TerminatorKind::Branch(edge) = &block.terminator.as_ref().unwrap().kind else {
        panic!("real unconditional edge");
    };
    edge
}

fn branch(block: &Block) -> (&Edge, &Edge) {
    let TerminatorKind::Conditional {
        when_true,
        when_false,
        ..
    } = &block.terminator.as_ref().unwrap().kind
    else {
        panic!("real guard");
    };
    (when_true, when_false)
}

fn check_terminal(run: &Function, edge: &Edge, holder: EntityId, provider: EntityId) {
    let (EntityId::Value(holder), EntityId::Loan(source)) = (holder, provider) else {
        panic!("exact terminal ABI");
    };
    let block = run.block(edge.target).unwrap();
    let ops = block
        .instructions
        .iter()
        .map(|id| &run.instruction(*id).unwrap().operation)
        .collect::<Vec<_>>();
    let [Operation::BorrowEnd { loan }, ..] = ops.as_slice() else {
        panic!("actual provider ends before any terminal work");
    };
    assert_eq!(*loan, source);
    assert!(
        !ops.iter()
            .any(|op| matches!(op, Operation::ClosureConstruct { .. }))
    );
    let [
        Operation::CallableInvoke {
            callable,
            arguments,
        },
        Operation::Drop { owner },
        Operation::Drop { .. },
    ] = &ops[ops.len() - 3..]
    else {
        panic!("exact terminal invoke/holder Drop/root Drop");
    };
    assert_eq!((*callable, *owner), (holder, holder));
    assert!(arguments.is_empty());
}

mod skipped;

mod continued;

mod broken;
