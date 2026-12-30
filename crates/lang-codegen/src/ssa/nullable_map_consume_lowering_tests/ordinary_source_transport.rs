//! Ordinary Refine's compact provider exhaustion on exact raw fixtures.
use crate::ssa::{
    lower_frontend_tests::map_result_tests::loop_owner_tests::unit_identity::{
        LoopEdges, column, declaration_span, function_at, transport_roots, transported,
    },
    model::{
        BinaryOperator, BlockId, ComparisonOperator, Definition, EntityId, Function, Instruction,
        Operation, Origin, Program, ScalarConstant, TerminatorKind,
    },
    verify::verify_program,
};
use lang_frontend::source::{SourceMap, Span};
use std::collections::BTreeSet;

pub(super) type Mutations = Vec<Box<dyn FnOnce(&SourceMap, &mut Program)>>;

// Positive physical proofs finish first, then each negative replaces precisely
// one actual function in the same Program, verifies and restores it before reporting.
fn queue(
    mutations: &mut Mutations,
    wrong: Function,
    reject: impl FnOnce(&SourceMap, &Function) -> bool + 'static,
    label: &'static str,
) {
    mutations.push(Box::new(move |sources, program| {
        let id = wrong.id();
        let slot = program
            .module_mut(id.module())
            .unwrap()
            .function_mut(id)
            .unwrap();
        let original = std::mem::replace(slot, wrong);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let verified = verify_program(program);
            let altered = program.module(id.module()).unwrap().function(id).unwrap();
            (verified, reject(sources, altered))
        }));
        *program
            .module_mut(id.module())
            .unwrap()
            .function_mut(id)
            .unwrap() = original;
        let (verified, rejected) = result.unwrap_or_else(|error| std::panic::resume_unwind(error));
        verified.expect(label);
        assert!(rejected, "ordinary physical provenance accepted {label}");
    }));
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
    mutations: &mut Mutations,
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

    // A verifier-valid same-typed step instead of length defeats exact
    // preheader snapshot provenance across real incoming edges.
    let mut altered = function.clone();
    let (back, _) = cfg.backedges.first().unwrap();
    let term = altered.blocks[back.id.index()].terminator.as_mut().unwrap();
    let TerminatorKind::Branch(edge) = &mut term.kind else {
        panic!("actual backedge")
    };
    edge.arguments[length_slot] = edge.arguments[step_slot];
    let stop = BTreeSet::from([cfg.entry.arguments[length_slot]]);
    let header_length = cfg.header.parameters[length_slot];
    queue(
        mutations,
        altered,
        move |_, altered| transport_roots(altered, header_length, &stop) != Some(stop),
        "same-typed wrong length",
    );

    // Swap complete edges, preserving edge shape/type/ownership validity,
    // but the source-qualified comparison no longer selects the real body.
    let mut altered = function.clone();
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
    let header = cfg.header.id;
    queue(
        mutations,
        altered,
        move |_, altered| exact_guard(altered, header, span, slots, step_slot).is_none(),
        "swapped complete guard edges",
    );
    header_step
}

pub(super) fn assert_ordinary_step(
    mutations: &mut Mutations,
    function: &Function,
    increment: &Instruction,
    header_step: EntityId,
    right: EntityId,
) {
    transported(function, right, header_step);
    let mut altered = function.clone();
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
    let stop = BTreeSet::from([header_step]);
    queue(
        mutations,
        altered,
        move |_, altered| transport_roots(altered, wrong, &stop) != Some(stop),
        "same-typed wrong increment operand",
    );
}

fn exact_continue(
    sources: &lang_frontend::source::SourceMap,
    function: &Function,
    (body, header): (BlockId, BlockId),
    (loop_span, continue_span): (Span, Span),
    element_loan: EntityId,
) -> Option<()> {
    use crate::ssa::model::PlaceAccess;
    let block = function.block(body)?;
    let term = block.terminator.as_ref()?;
    let Origin::Source(if_span) = term.origin else {
        return None;
    };
    if term.abort.is_some() || !crate::ssa::lower_frontend_tests::map_result_tests::loop_owner_tests::unit_identity::within(continue_span, if_span) {
        return None;
    }
    let TerminatorKind::Conditional {
        condition,
        when_true,
        when_false,
    } = &term.kind
    else {
        return None;
    };
    let actual_result = |entity: EntityId| {
        let Definition::InstructionResult {
            instruction,
            index: 0,
        } = function.entity(entity)?.definition
        else {
            return None;
        };
        let row = function.instruction(instruction)?;
        (row.results.as_slice() == [entity] && row.block == block.id).then_some(row)
    };
    let compare = actual_result(EntityId::Value(*condition))?;
    let Operation::Compare {
        operator: ComparisonOperator::Equal,
        left,
        right,
    } = compare.operation
    else {
        return None;
    };
    let Origin::Source(compare_span) = compare.origin else {
        return None;
    };
    if compare_span.source_id() != if_span.source_id()
        || !(if_span.start() <= compare_span.start() && compare_span.end() <= if_span.end())
        || sources.slice(compare_span) != Ok("key == 2")
    {
        return None;
    }
    let read = actual_result(EntityId::Value(left))?;
    let Operation::Read {
        source: PlaceAccess::Loan(actual_loan),
    } = read.operation
    else {
        return None;
    };
    let two = actual_result(EntityId::Value(right))?;
    let (Origin::Source(read_span), Origin::Source(two_span)) = (&read.origin, &two.origin) else {
        return None;
    };
    if read_span.source_id() != compare_span.source_id()
        || read_span.start() != compare_span.start()
        || read_span.end() != compare_span.start() + 3
        || two_span.source_id() != compare_span.source_id()
        || two_span.start() != compare_span.end() - 1
        || two_span.end() != compare_span.end()
        || sources.slice(*read_span) != Ok("key")
        || sources.slice(*two_span) != Ok("2")
        || two.operation != Operation::Constant(ScalarConstant::Integer(2))
        || transport_roots(
            function,
            EntityId::Loan(actual_loan),
            &BTreeSet::from([element_loan]),
        ) != Some(BTreeSet::from([element_loan]))
    {
        return None;
    }
    let branch = |edge: &crate::ssa::model::Edge, expected: Span| {
        let term = function.block(edge.target)?.terminator.as_ref()?;
        let TerminatorKind::Branch(back) = &term.kind else {
            return None;
        };
        (term.abort.is_none() && term.origin == Origin::Source(expected) && back.target == header)
            .then_some(())
    };
    if when_true.target == when_false.target {
        return None;
    }
    branch(when_true, continue_span)?;
    branch(when_false, loop_span)?;
    Some(())
}

pub(super) fn assert_ordinary_continue(
    sources: &lang_frontend::source::SourceMap,
    mutations: &mut Mutations,
    function: &Function,
    cfg: &LoopEdges<'_>,
    spans: (Span, Span),
    element_loan: EntityId,
) {
    let blocks = (cfg.body.target, cfg.header.id);
    assert!(
        exact_continue(sources, function, blocks, spans, element_loan).is_some(),
        "actual key == 2 must select the source continue rather than the natural backedge"
    );
    let mut altered = function.clone();
    let term = altered.blocks[cfg.body.target.index()]
        .terminator
        .as_mut()
        .unwrap();
    let TerminatorKind::Conditional {
        when_true,
        when_false,
        ..
    } = &mut term.kind
    else {
        panic!("actual continue conditional")
    };
    std::mem::swap(when_true, when_false);
    queue(
        mutations,
        altered,
        move |sources, altered| {
            exact_continue(sources, altered, blocks, spans, element_loan).is_none()
        },
        "swapped complete continue edges",
    );
    // Reattach the actual read to the earlier authored loop binding: the
    // text and physical operation are unchanged but this is not the compare operand.
    let TerminatorKind::Conditional { condition, .. } = &function
        .block(blocks.0)
        .unwrap()
        .terminator
        .as_ref()
        .unwrap()
        .kind
    else {
        unreachable!("actual continue conditional");
    };
    let Definition::InstructionResult { instruction, .. } = function
        .entity(EntityId::Value(*condition))
        .unwrap()
        .definition
    else {
        unreachable!("actual condition compare");
    };
    let Operation::Compare { left, .. } = function.instruction(instruction).unwrap().operation
    else {
        unreachable!("actual condition compare");
    };
    let Definition::InstructionResult { instruction, .. } =
        function.entity(EntityId::Value(left)).unwrap().definition
    else {
        unreachable!("actual compare operand");
    };
    let read = function.instruction(instruction).unwrap();
    let Origin::Source(read_span) = &read.origin else {
        unreachable!("actual compare operand source");
    };
    let loop_span = spans.0;
    let earlier = loop_span.start()
        + sources
            .slice(loop_span)
            .unwrap()
            .find("key")
            .expect("authored earlier loop binding");
    let wrong = sources
        .span(loop_span.source_id(), earlier, earlier + 3)
        .unwrap();
    assert!(wrong.end() <= read_span.start());
    assert_eq!(sources.slice(wrong), Ok("key"));
    let mut altered = function.clone();
    altered
        .instructions
        .iter_mut()
        .find(|row| row.id == read.id)
        .unwrap()
        .origin = Origin::Source(wrong);
    queue(
        mutations,
        altered,
        move |sources, altered| {
            exact_continue(sources, altered, blocks, spans, element_loan).is_none()
        },
        "earlier same-text loop binding",
    );
}

pub(super) fn source_cases(
    scenario: super::map_loop_unit_contract::source_contract::SourceScenario,
) -> &'static [(&'static str, bool, bool, bool)] {
    use super::map_loop_unit_contract::source_contract::SourceScenario;
    match scenario {
        SourceScenario::NamedAfterUse => &[("main", true, false, true)],
        SourceScenario::NamedLoopExit => &[("main", false, true, true)],
        SourceScenario::Temporary => &[("main", false, true, false)],
        SourceScenario::Providers => &[
            ("namedArray", true, true, true),
            ("temporaryArray", false, true, false),
            ("namedList", true, true, true),
            ("temporaryList", false, true, false),
            ("namedMutableList", true, true, true),
            ("temporaryMutableList", false, true, false),
        ],
    }
}

// Frozen raw identities are the original four SPEC-0311 default tests, not
// the former synthetic per-family clone-to-concatenation transformation.
pub(super) fn assert_raw_source(
    text: &str,
    scenario: super::map_loop_unit_contract::source_contract::SourceScenario,
    actors: usize,
) {
    use super::map_loop_unit_contract::source_contract::SourceScenario;
    let (bytes, fingerprint, expected) = match scenario {
        SourceScenario::NamedAfterUse => (109, 0x505756d5b18e7774, 1),
        SourceScenario::NamedLoopExit => (220, 0xf415d263924c04ef, 1),
        SourceScenario::Temporary => (203, 0xba973b1075087096, 1),
        SourceScenario::Providers => (2605, 0x2963adfea219092a, 7),
    };
    assert_eq!(text.len(), bytes);
    let actual = text.bytes().fold(0xcbf29ce484222325u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3)
    });
    assert_eq!(actual, fingerprint);
    assert_eq!(actors, expected);
}

pub(super) fn assert_raw_routes(
    unit: &crate::native_tests::boxed_enum_tests::unit_source::UnitSource,
    program: &Program,
    functions: &[&str],
    routes: &crate::ssa::unit_lower::compatibility_census::Counts,
) {
    for &name in functions {
        let span = declaration_span(unit, name);
        let actor = function_at(program, span);
        let key = (actor.name.clone(), span.start(), span.end());
        let completed = routes
            .iter()
            .filter_map(|(&route, rows)| rows.contains(&key).then_some(route))
            .collect::<Vec<_>>();
        println!("original raw Map {name} source={span:?} actual={key:?} routes={completed:?}");
        assert_eq!(
            completed,
            ["refine"],
            "exact original source must emit through Refine"
        );
    }
}
