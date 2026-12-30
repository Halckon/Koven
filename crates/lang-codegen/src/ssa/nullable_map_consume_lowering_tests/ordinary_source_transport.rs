//! Ordinary Refine's compact provider exhaustion on exact raw fixtures.
use crate::ssa::{
    lower_frontend_tests::map_result_tests::loop_owner_tests::unit_identity::{
        LoopEdges, column, transport_roots, transported,
    },
    model::{
        BinaryOperator, BlockId, ComparisonOperator, Definition, EntityId, Function, Instruction,
        Operation, Origin, Program, ScalarConstant, TerminatorKind,
    },
    verify::verify_program,
};
use lang_frontend::source::Span;
use std::collections::BTreeSet;

pub(super) fn assert_legacy_edges(cfg: &LoopEdges<'_>, slots: [usize; 4]) {
    for edge in [cfg.body, cfg.exhaustion] {
        for slot in slots {
            assert_eq!(edge.arguments[slot], cfg.header.parameters[slot]);
        }
    }
}

pub(super) fn assert_legacy_step(function: &Function, cfg: &LoopEdges<'_>, right: EntityId) {
    let Definition::InstructionResult {
        instruction: step,
        index: 0,
    } = function.entity(right).unwrap().definition
    else {
        panic!("fixed step");
    };
    assert_eq!(
        function.instruction(step).unwrap().operation,
        Operation::Constant(ScalarConstant::Integer(1))
    );
    assert_eq!(function.instruction(step).unwrap().block, cfg.preheader.id);
}

// Exact true edge: all current provider columns; exact false edge: all
// live columns except loop-local length/cursor/step. No arbitrary short edge.
fn exact_guard(
    function: &Function,
    header: BlockId,
    span: Span,
    slots: [usize; 4],
    step_slot: usize,
) -> Option<()> {
    let [owner, loan, length, cursor] = slots;
    if BTreeSet::from([owner, loan, length, cursor, step_slot]).len() != 5 {
        return None;
    }
    let header = function.block(header)?;
    let term = header.terminator.as_ref()?;
    let TerminatorKind::Conditional {
        condition,
        when_true,
        when_false,
    } = &term.kind
    else {
        return None;
    };
    if term.origin != Origin::Source(span)
        || term.abort.is_some()
        || when_true.target == when_false.target
    {
        return None;
    }
    let Definition::InstructionResult {
        instruction,
        index: 0,
    } = function.entity(EntityId::Value(*condition))?.definition
    else {
        return None;
    };
    let compare = function.instruction(instruction)?;
    let Operation::Compare {
        operator: ComparisonOperator::LessThan,
        left,
        right,
    } = compare.operation
    else {
        return None;
    };
    if compare.block != header.id
        || compare.origin != Origin::Source(span)
        || compare.results.as_slice() != [EntityId::Value(*condition)]
        || EntityId::Value(left) != *header.parameters.get(cursor)?
        || EntityId::Value(right) != *header.parameters.get(length)?
        || when_true.arguments != header.parameters
    {
        return None;
    }
    let compact = header
        .parameters
        .iter()
        .enumerate()
        .filter_map(|(index, value)| {
            (![length, cursor, step_slot].contains(&index)).then_some(*value)
        })
        .collect::<Vec<_>>();
    (when_false.arguments == compact
        && when_false.arguments.get(owner) == header.parameters.get(owner)
        && when_false.arguments.get(loan) == header.parameters.get(loan))
    .then_some(())
}

pub(super) fn assert_ordinary_guard(
    program: &Program,
    function: &Function,
    cfg: &LoopEdges<'_>,
    span: Span,
    slots: [usize; 4],
) -> EntityId {
    let [_, _, length_slot, _] = slots;
    let seeds = function
        .instructions
        .iter()
        .filter(|row| {
            row.block == cfg.preheader.id
                && row.origin == Origin::Source(span)
                && row.operation == Operation::Constant(ScalarConstant::Integer(1))
        })
        .collect::<Vec<_>>();
    let [step] = seeds.as_slice() else {
        panic!("one actual provider step seed")
    };
    let [seed @ EntityId::Value(_)] = step.results.as_slice() else {
        panic!("actual step one")
    };
    let step_slot = column(function, cfg.entry, *seed);
    let header_step = cfg.header.parameters[step_slot];
    transported(function, header_step, *seed);
    for (_, edge) in &cfg.backedges {
        transported(function, edge.arguments[step_slot], header_step);
    }
    assert!(
        exact_guard(function, cfg.header.id, span, slots, step_slot).is_some(),
        "actual guard and compact live-owner exhaustion"
    );
    let id = function.id();

    // A verifier-valid same-typed step instead of length defeats exact
    // preheader snapshot provenance across real incoming edges.
    let mut changed = program.clone();
    let altered = changed
        .module_mut(id.module())
        .unwrap()
        .function_mut(id)
        .unwrap();
    let (back, _) = cfg.backedges.first().unwrap();
    let term = altered.blocks[back.id.index()].terminator.as_mut().unwrap();
    let TerminatorKind::Branch(edge) = &mut term.kind else {
        panic!("actual backedge")
    };
    edge.arguments[length_slot] = edge.arguments[step_slot];
    verify_program(&changed).expect("same-typed wrong length remains verifier-valid");
    let altered = changed.module(id.module()).unwrap().function(id).unwrap();
    let stop = BTreeSet::from([cfg.entry.arguments[length_slot]]);
    assert_ne!(
        transport_roots(altered, cfg.header.parameters[length_slot], &stop),
        Some(stop)
    );

    // Swap complete edges, preserving edge shape/type/ownership validity,
    // but the source-qualified comparison no longer selects the real body.
    let mut changed = program.clone();
    let altered = changed
        .module_mut(id.module())
        .unwrap()
        .function_mut(id)
        .unwrap();
    let term = altered.blocks[cfg.header.id.index()]
        .terminator
        .as_mut()
        .unwrap();
    let TerminatorKind::Conditional {
        when_true,
        when_false,
        ..
    } = &mut term.kind
    else {
        panic!("actual condition")
    };
    std::mem::swap(when_true, when_false);
    verify_program(&changed).expect("swapped complete guard edges remain verifier-valid");
    let altered = changed.module(id.module()).unwrap().function(id).unwrap();
    assert!(exact_guard(altered, cfg.header.id, span, slots, step_slot).is_none());
    header_step
}

pub(super) fn assert_ordinary_step(
    program: &Program,
    function: &Function,
    increment: &Instruction,
    header_step: EntityId,
    right: EntityId,
) {
    transported(function, right, header_step);
    let id = function.id();
    let mut changed = program.clone();
    let altered = changed
        .module_mut(id.module())
        .unwrap()
        .function_mut(id)
        .unwrap();
    let row = altered
        .instructions
        .iter_mut()
        .find(|row| row.id == increment.id)
        .unwrap();
    let Operation::Binary {
        operator: BinaryOperator::Add,
        left,
        right,
    } = &mut row.operation
    else {
        panic!("actual increment")
    };
    *right = *left;
    let wrong = EntityId::Value(*right);
    verify_program(&changed).expect("same-typed wrong increment operand remains verifier-valid");
    let altered = changed.module(id.module()).unwrap().function(id).unwrap();
    let stop = BTreeSet::from([header_step]);
    assert_ne!(transport_roots(altered, wrong, &stop), Some(stop));
}
