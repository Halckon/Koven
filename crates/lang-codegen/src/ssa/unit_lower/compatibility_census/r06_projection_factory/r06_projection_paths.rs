//! Actual SSA CFG/path oracle for the exact migrated terminal-Break provider.
use crate::ssa::model::{
    BlockId, ComparisonOperator, EntityId, Function, InstructionId, LoanKind, Operation, Origin,
    Program, ScalarConstant, TerminatorKind, ValueId,
};
use lang_frontend::source::SourceMap;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy)]
struct Sites {
    prefix: InstructionId,
    prefix_value: ValueId,
    provider: InstructionId,
    projected: ValueId,
    has_element: ValueId,
}

fn unique_instruction(
    function: &Function,
    predicate: impl Fn(&crate::ssa::model::Instruction) -> bool,
) -> Option<&crate::ssa::model::Instruction> {
    let mut rows = function.instructions.iter().filter(|row| predicate(row));
    let first = rows.next()?;
    rows.next().is_none().then_some(first)
}

fn sites(function: &Function, sources: &SourceMap) -> Option<Sites> {
    let prefix = unique_instruction(function, |row| {
        matches!(
            row.operation,
            Operation::Constant(ScalarConstant::Boolean(false))
        ) && matches!(row.origin, Origin::Source(span) if span.source_id()==function.origin.span().source_id() && sources.slice(span)==Ok("false"))
    })?;
    let [EntityId::Value(prefix_value)] = prefix.results.as_slice() else {
        return None;
    };
    // Source while-loop lowering emits the actual ordinary conditional; it
    // does not use the literal-selector folding option. Require its real
    // false edge, not merely an unused false constant.
    let header = function.block(prefix.block)?;
    if !matches!(header.terminator.as_ref()?.kind,TerminatorKind::Conditional{condition,..} if condition==*prefix_value)
    {
        return None;
    }
    let provider = unique_instruction(function, |row| {
        matches!(row.operation, Operation::ContainerConstruct { .. })
            && sources.slice(row.origin.span()) == Ok(r#"arrayOf("same")"#)
    })?;
    let literal = unique_instruction(function, |row| {
        matches!(&row.operation,Operation::StringLiteral{bytes,..} if bytes==b"same")
            && sources.slice(row.origin.span()) == Ok(r#""same""#)
    })?;
    let [EntityId::Value(value)] = literal.results.as_slice() else {
        return None;
    };
    if !matches!(&provider.operation,Operation::ContainerConstruct{elements,..} if elements.as_slice()==[*value])
    {
        return None;
    }
    let projection = unique_instruction(function, |row| {
        matches!(row.operation, Operation::NullableLoanIsNull { .. })
    })?;
    let compare = unique_instruction(function, |row| {
        matches!(
            row.operation,
            Operation::Compare {
                operator: ComparisonOperator::LessThan,
                ..
            }
        ) && sources
            .slice(row.origin.span())
            .is_ok_and(|text| text.starts_with("for (label in "))
    })?;
    let [EntityId::Value(projected)] = projection.results.as_slice() else {
        return None;
    };
    let [EntityId::Value(has_element)] = compare.results.as_slice() else {
        return None;
    };
    Some(Sites {
        prefix: prefix.id,
        prefix_value: *prefix_value,
        provider: provider.id,
        projected: *projected,
        has_element: *has_element,
    })
}

fn path(
    function: &Function,
    sources: &SourceMap,
    sites: Sites,
    has_element: bool,
    projected: bool,
) -> Option<()> {
    let mut block = function.entry_block()?;
    let mut visited = BTreeSet::<BlockId>::new();
    let mut values = BTreeMap::from([
        (sites.projected, projected),
        (sites.has_element, has_element),
    ]);
    let mut owner = None;
    let mut owner_place = None;
    let mut source_loan = None;
    let mut element_place = None;
    let mut element_loan = None;
    let mut source_ended = false;
    let mut element_ended = false;
    let (mut created, mut drops, mut printed, mut compared) = (0, 0, 0, 0);
    let (mut prefix_seen, mut prefix_exited) = (false, false);
    let (mut make_calls, mut missing_calls, mut make_drops) = (0, 0, 0);
    loop {
        if !visited.insert(block) {
            return None;
        }
        let current = function.block(block)?;
        for &id in &current.instructions {
            let row = function.instruction(id)?;
            if id == sites.prefix {
                if prefix_seen || created != 0 {
                    return None;
                }
                prefix_seen = true;
            }
            if id == sites.provider {
                if !prefix_exited {
                    return None;
                }

                let [entity @ EntityId::Value(_)] = row.results.as_slice() else {
                    return None;
                };
                if owner.replace(*entity).is_some() {
                    return None;
                }
                created += 1;
            }
            match row.operation {
                Operation::Constant(ScalarConstant::Boolean(value)) => {
                    let [EntityId::Value(result)] = row.results.as_slice() else {
                        return None;
                    };
                    values.insert(*result, value);
                }
                Operation::RootPlace { owner: actual }
                    if owner == Some(EntityId::Value(actual)) =>
                {
                    let [entity @ EntityId::Place(_)] = row.results.as_slice() else {
                        return None;
                    };
                    owner_place = Some(*entity);
                }
                Operation::BorrowBegin {
                    place,
                    kind: LoanKind::Shared,
                } if owner_place == Some(EntityId::Place(place)) => {
                    let [entity @ EntityId::Loan(_)] = row.results.as_slice() else {
                        return None;
                    };
                    source_loan = Some(*entity);
                }
                Operation::ContainerElementPlace {
                    owner: EntityId::Loan(loan),
                    ..
                } if source_loan == Some(EntityId::Loan(loan)) => {
                    let [entity @ EntityId::Place(_)] = row.results.as_slice() else {
                        return None;
                    };
                    element_place = Some(*entity);
                }
                Operation::BorrowBegin {
                    place,
                    kind: LoanKind::Shared,
                } if element_place == Some(EntityId::Place(place)) => {
                    let [entity @ EntityId::Loan(_)] = row.results.as_slice() else {
                        return None;
                    };
                    element_loan = Some(*entity);
                }
                Operation::NullableLoanIsNull { .. } => {
                    compared += 1;
                }
                Operation::PrintString { value } => {
                    if sources.slice(row.origin.span()) != Ok("println(label)")
                        || element_loan != Some(EntityId::Loan(value))
                        || element_ended
                        || source_ended
                    {
                        return None;
                    }
                    printed += 1;
                }
                Operation::BorrowEnd { loan } if element_loan == Some(EntityId::Loan(loan)) => {
                    if element_ended || source_ended {
                        return None;
                    }
                    element_ended = true;
                }
                Operation::BorrowEnd { loan } if source_loan == Some(EntityId::Loan(loan)) => {
                    if source_ended || (has_element && !element_ended) {
                        return None;
                    }
                    source_ended = true;
                }
                Operation::Drop { owner: actual }
                    if sources.slice(row.origin.span()) == Ok(r#"arrayOf("same")"#) =>
                {
                    if owner != Some(EntityId::Value(actual))
                        || !source_ended
                        || (has_element && !element_ended)
                    {
                        return None;
                    }
                    drops += 1;
                }
                Operation::DirectCall { .. }
                    if sources.slice(row.origin.span()) == Ok("make()") =>
                {
                    make_calls += 1;
                }
                Operation::DirectCall { .. }
                    if sources.slice(row.origin.span()) == Ok("missing()") =>
                {
                    missing_calls += 1;
                }
                Operation::Drop { .. } if sources.slice(row.origin.span()) == Ok("make()") => {
                    make_drops += 1;
                }
                // No other output or callable effects are part of this
                // authored shape. Remaining mechanical operations have
                // source identity restricted to exact provider/projection
                // expressions rather than being silently accepted.
                Operation::PrintLiteral { .. }
                | Operation::DirectCall { .. }
                | Operation::Drop { .. } => return None,
                Operation::ContainerConstruct { .. } if id == sites.provider => {}
                Operation::StringLiteral { .. }
                    if sources.slice(row.origin.span()) == Ok(r#""same""#) => {}
                Operation::Compare { .. }
                | Operation::ContainerLength { .. }
                | Operation::Constant(ScalarConstant::Integer(_))
                    if sources
                        .slice(row.origin.span())
                        .is_ok_and(|text| text.starts_with("for (label in ")) => {}
                Operation::RootPlace { .. }
                | Operation::HeapPayloadPlace { .. }
                | Operation::FieldPlace { .. }
                | Operation::SharedHeapFieldLoan { .. }
                | Operation::BorrowBegin { .. }
                | Operation::BorrowEnd { .. }
                    if sources.slice(row.origin.span()).is_ok_and(|text| {
                        text == "make()" || text.starts_with("make().middle") || text == "missing()"
                    }) => {}
                _ => return None,
            }
        }
        let term = current.terminator.as_ref()?;
        if term.abort.is_some() {
            return None;
        }
        let edge = match &term.kind {
            TerminatorKind::Branch(edge) => edge,
            TerminatorKind::Conditional {
                condition,
                when_true,
                when_false,
            } => {
                if *condition == sites.prefix_value {
                    if !prefix_seen || prefix_exited || *values.get(condition)? || created != 0 {
                        return None;
                    }
                    prefix_exited = true;
                }
                if *values.get(condition)? {
                    when_true
                } else {
                    when_false
                }
            }
            TerminatorKind::Return { values } if values.is_empty() => break,
            _ => return None,
        };
        let target = function.block(edge.target)?;
        if target.parameters.len() != edge.arguments.len() {
            return None;
        }
        for active in [&mut owner, &mut source_loan, &mut element_loan] {
            if let Some(entity) = *active {
                let mut positions = edge
                    .arguments
                    .iter()
                    .enumerate()
                    .filter_map(|(i, arg)| (*arg == entity).then_some(i));
                if let Some(position) = positions.next() {
                    if positions.next().is_some() {
                        return None;
                    }
                    *active = Some(target.parameters[position]);
                }
            }
        }
        // Boolean phi parameters must inherit their actual predecessor value.
        let mut transferred = Vec::new();
        for (argument, parameter) in edge.arguments.iter().zip(&target.parameters) {
            if let (EntityId::Value(a), EntityId::Value(p)) = (*argument, *parameter)
                && let Some(value) = values.get(&a)
            {
                transferred.push((p, *value));
            }
        }
        values.extend(transferred);
        block = edge.target;
    }
    (prefix_exited
        && created == 1
        && drops == 1
        && source_ended
        && compared == usize::from(has_element)
        && make_calls == usize::from(has_element)
        && missing_calls == usize::from(has_element)
        && make_drops == usize::from(has_element)
        && printed == usize::from(has_element && projected)
        && element_ended == has_element)
        .then_some(())
}

fn validate(function: &Function, sources: &SourceMap) -> Option<()> {
    let observed = sites(function, sources)?;
    for has_element in [false, true] {
        for projected in [false, true] {
            path(function, sources, observed, has_element, projected)?;
        }
    }
    Some(())
}

pub(super) fn assert_provider_paths(
    program: &mut Program,
    function: &Function,
    sources: &SourceMap,
) {
    validate(function,sources).expect("actual exhaustion and terminal Break retire the same provider once; print only on true projection");
    // Valid ordinary SSA with an extra reachable literal output is not
    // a valid replay of this source. Preserve the actual block and term.
    let mut extra = function.clone();
    let entry = extra.entry_block().unwrap();
    let saved = extra.blocks[entry.index()].terminator.take().unwrap();
    extra
        .append_instruction(
            entry,
            Operation::PrintLiteral {
                bytes: b"extra\n".to_vec(),
            },
            vec![],
            function.origin.clone(),
        )
        .unwrap();
    extra.blocks[entry.index()].terminator = Some(saved);
    assert_valid_mutation_rejected(program, extra, sources, "extra output");
    let mut true_header = function.clone();
    let prefix = sites(function, sources).unwrap().prefix;
    true_header
        .instructions
        .iter_mut()
        .find(|row| row.id == prefix)
        .unwrap()
        .operation = Operation::Constant(ScalarConstant::Boolean(true));
    assert_valid_mutation_rejected(
        program,
        true_header,
        sources,
        "changed literal false header",
    );
    let mut flipped = function.clone();
    let prefix = sites(function, sources).unwrap().prefix;
    let b = flipped.instruction(prefix).unwrap().block;
    let TerminatorKind::Conditional {
        when_true,
        when_false,
        ..
    } = &mut flipped.blocks[b.index()].terminator.as_mut().unwrap().kind
    else {
        panic!("actual ordinary prefix split")
    };
    std::mem::swap(when_true, when_false);
    assert_valid_mutation_rejected(program, flipped, sources, "prefix edge flip");
    let observed = sites(function, sources).unwrap();
    let mut wrong = function.clone();
    let term=wrong.blocks.iter_mut().filter_map(|block|block.terminator.as_mut()).find(|term|
        matches!(term.kind,TerminatorKind::Conditional{condition,..} if condition==observed.projected)).expect("actual projection polarity");
    let TerminatorKind::Conditional {
        when_true,
        when_false,
        ..
    } = &mut term.kind
    else {
        unreachable!()
    };
    std::mem::swap(when_true, when_false);
    assert!(
        validate(&wrong, sources).is_none(),
        "wrong projected condition polarity"
    );
    let mut wrong = function.clone();
    let drop = wrong
        .instructions
        .iter_mut()
        .find(|row| {
            matches!(row.operation, Operation::Drop { .. })
                && sources.slice(row.origin.span()) == Ok(r#"arrayOf("same")"#)
        })
        .unwrap();
    drop.operation = Operation::PrintLiteral {
        bytes: b"bad".to_vec(),
    };
    assert!(
        validate(&wrong, sources).is_none(),
        "missing provider retirement"
    );
}

fn assert_valid_mutation_rejected(
    program: &mut Program,
    changed: Function,
    sources: &SourceMap,
    label: &str,
) {
    let id = changed.id;
    let slot = program
        .module_mut(id.module())
        .unwrap()
        .function_mut(id)
        .unwrap();
    let saved = std::mem::replace(slot, changed);
    let verified = crate::ssa::verify::verify_program(program);
    let rejected = validate(
        program.module(id.module()).unwrap().function(id).unwrap(),
        sources,
    )
    .is_none();
    *program
        .module_mut(id.module())
        .unwrap()
        .function_mut(id)
        .unwrap() = saved;
    verified.unwrap_or_else(|error| panic!("{label} must stay ordinary-valid: {error:?}"));
    assert!(rejected, "{label}: source-specific path rejection");
}
