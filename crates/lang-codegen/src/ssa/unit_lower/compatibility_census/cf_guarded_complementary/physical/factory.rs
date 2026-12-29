//! Exact physical acquisition proof for a factory-born first owner.
//! Initially exercised on the ordinary two-source straight-line control;
//! the partial-resource join remains separately unadmitted.
use super::*;

pub(in super::super) struct FactorySource {
    pub worker: Span,
    pub factory: Span,
    pub construction: Span,
    pub literal: Span,
    pub invocation: Span,
    pub sink: Span,
    pub sink_call: Span,
}

// Reuse the existing owner formation chain instead of treating a layout or
// same-typed result as proof. Bind the exact authored sibling function,
// returned heap owner and first caller slot; reject extra factory effects.
pub(in super::super) fn checked_first(
    worker: &Function,
    factory: &Function,
    sink: &Function,
    source: &FactorySource,
) -> Check<EntityId> {
    require(
        worker.origin == Origin::Source(source.worker)
            && factory.origin == Origin::Source(source.factory)
            && sink.origin == Origin::Source(source.sink)
            && source.worker.source_id() != source.factory.source_id()
            && source.factory.source_id() == source.sink.source_id()
            && source.invocation.source_id() == source.worker.source_id()
            && source.sink_call.source_id() == source.worker.source_id()
            && source.construction.source_id() == source.factory.source_id()
            && source.literal.source_id() == source.factory.source_id()
            && factory.id() != sink.id(),
        "authored sibling source identities",
    )?;
    let (owner, ops) = formation_chain(factory, source.construction, source.literal, b"first")?;
    let block = factory
        .block(factory.entry_block().ok_or("factory entry")?)
        .ok_or("factory entry")?;
    require(
        factory.blocks.len() == 1
            && block.parameters.is_empty()
            && block.instructions == ops
            && factory.instructions.len() == ops.len()
            && factory
                .instruction(ops[1])
                .is_some_and(|row| row.origin == Origin::Source(source.construction)),
        "exact factory operation tape",
    )?;
    let EntityId::Value(returned) = owner else {
        return Err("factory owner value");
    };
    let Some(EntityType::Value(resource)) = factory.entity(owner).map(|row| row.ty) else {
        return Err("factory returned type");
    };
    require(
        factory.return_types.as_slice() == [resource]
            && matches!(&block.terminator.as_ref().ok_or("factory return")?.kind, TerminatorKind::Return { values } if values.as_slice()==[returned]),
        "factory returns actual allocated owner",
    )?;

    let invocation = one(
        worker.instructions.iter().filter(|row| {
            row.origin == Origin::Source(source.invocation)
                && matches!(row.operation, Operation::DirectCall { .. })
        }),
        "actual first acquisition call",
    )?;
    let Operation::DirectCall {
        callee,
        receiver: None,
        ref arguments,
    } = invocation.operation
    else {
        return Err("factory invocation");
    };
    require(
        callee == factory.id() && arguments.is_empty(),
        "exact statically resolved sibling factory",
    )?;
    let caller_entry = worker
        .block(worker.entry_block().ok_or("worker entry")?)
        .ok_or("worker entry")?;
    require(
        caller_entry.instructions.first() == Some(&invocation.id),
        "factory is first actual caller acquisition",
    )?;
    let first = value(invocation)?;
    require(
        exact_type(worker, first, resource),
        "first physical owner type",
    )?;
    let moved = one(
        worker.instructions.iter().filter(|row| {
            row.origin == Origin::Source(source.sink_call)
                && matches!(row.operation, Operation::DirectCall { .. })
        }),
        "actual owner-consuming sink",
    )?;
    let Operation::DirectCall {
        callee,
        receiver: None,
        ref arguments,
    } = moved.operation
    else {
        return Err("first sink dispatch");
    };
    require(
        callee == sink.id()
            && arguments.len() == 1
            && from_same_producer(worker, arguments[0], first)
            && moved.results.is_empty(),
        "factory-born owner delivered to selected sink",
    )?;
    Ok(first)
}

#[cfg(feature = "e2-two-source-test-support")]
pub(in super::super) struct PairSource {
    pub factory: FactorySource,
    pub sentinel_formation: Span,
    pub sentinel_literal: Span,
    pub sentinel: Span,
    pub second_formation: Span,
    pub second_literal: Span,
    pub second_sink: Span,
    pub second_call: Span,
    pub control: Span,
    pub condition: Span,
    pub output: Span,
    pub output_literal: Span,
    pub returned: Span,
}

#[cfg(feature = "e2-two-source-test-support")]
pub(in super::super) fn checked_pair(module: &Module, source: &PairSource) -> Check<()> {
    let emitted = |at| {
        one(
            module
                .functions
                .iter()
                .filter(|f| f.origin == Origin::Source(at)),
            "actual source actor",
        )
    };
    let f = emitted(source.factory.worker)?;
    let factory = emitted(source.factory.factory)?;
    let yes_sink = emitted(source.factory.sink)?;
    let no_sink = emitted(source.second_sink)?;
    let first = checked_first(f, factory, yes_sink, &source.factory)?;
    let (sentinel, sentinel_ops) = formation_chain(
        f,
        source.sentinel_formation,
        source.sentinel_literal,
        b"sentinel",
    )?;
    let (second, second_ops) =
        formation_chain(f, source.second_formation, source.second_literal, b"second")?;
    require(
        [first, sentinel, second]
            .into_iter()
            .collect::<BTreeSet<_>>()
            .len()
            == 3,
        "three distinct actual roots",
    )?;
    let Some(EntityType::Value(resource)) = f.entity(first).map(|row| row.ty) else {
        return Err("resource");
    };
    require(
        [sentinel, second]
            .iter()
            .all(|root| exact_type(f, *root, resource)),
        "same actual nominal owner type",
    )?;
    let entry = f.block(f.entry_block().ok_or("entry")?).ok_or("entry")?;
    let [formal @ EntityId::Loan(_)] = entry.parameters.as_slice() else {
        return Err("actual selector formal");
    };
    let read = one(
        ordered(f, entry).filter(|row| {
            row.origin == Origin::Source(source.condition)
                && matches!(row.operation, Operation::Read { .. })
        }),
        "actual selector read",
    )?;
    let Operation::Read {
        source: PlaceAccess::Loan(loan),
    } = read.operation
    else {
        return Err("actual selector");
    };
    require(
        from_same_producer(f, EntityId::Loan(loan), *formal),
        "actual selector source",
    )?;
    let EntityId::Value(pred) = value(read)? else {
        return Err("predicate");
    };
    let term = entry.terminator.as_ref().ok_or("branch")?;
    let TerminatorKind::Conditional {
        condition,
        when_true,
        when_false,
    } = &term.kind
    else {
        return Err("conditional");
    };
    require(
        *condition == pred
            && term.origin == Origin::Source(source.control)
            && when_true.target != when_false.target,
        "actual condition polarity",
    )?;
    let factory_call = result(f, first).ok_or("actual first slot call")?;
    let expected_prefix = [
        vec![factory_call.id],
        sentinel_ops.to_vec(),
        second_ops.to_vec(),
        vec![read.id],
    ]
    .concat();
    require(
        entry.instructions == expected_prefix,
        "exact factory/peer formation and selector sequence",
    )?;
    let yes = f.block(when_true.target).ok_or("true arm")?;
    let no = f.block(when_false.target).ok_or("false arm")?;
    let first_call = call(f, yes, source.factory.sink_call, yes_sink.id(), first)?;
    let second_call = call(f, no, source.second_call, no_sink.id(), second)?;
    let nullable = one(
        f.instructions
            .iter()
            .filter_map(|row| match row.operation {
                Operation::NullableNull { nullable }
                    if row.origin == Origin::Source(source.control) =>
                {
                    Some(nullable)
                }
                _ => None,
            })
            .collect::<BTreeSet<_>>(),
        "actual joined carrier type",
    )?;
    require(
        module.type_kind(nullable) == Some(&SsaTypeKind::NullableHandle { inner: resource }),
        "nullable carrier type",
    )?;
    let ay = carrier(f, yes, first, nullable, source.control, true)?;
    let by = carrier(f, yes, second, nullable, source.control, false)?;
    let an = carrier(f, no, first, nullable, source.control, false)?;
    let bn = carrier(f, no, second, nullable, source.control, true)?;
    for (block, call, a, b) in [(yes, first_call, ay, by), (no, second_call, an, bn)] {
        let a = result(f, a).ok_or("carrier")?.id;
        let b = result(f, b).ok_or("carrier")?.id;
        require(
            block.instructions.len() == 3
                && block.instructions.first() == Some(&call)
                && block.instructions[1..].contains(&a)
                && block.instructions[1..].contains(&b)
                && a != b,
            "exact branch effects",
        )?;
    }
    let left = branch(f, yes.id)?;
    let right = branch(f, no.id)?;
    let join = left.target;
    require(right.target == join, "common join")?;
    exact_join(f, yes.id, no.id, join)?;
    let (a_index, a) = column(f, join, left, right, ay, an, nullable)?;
    let (b_index, b) = column(f, join, left, right, by, bn, nullable)?;
    require(
        a_index != b_index && a != b,
        "independent actual owner columns",
    )?;
    let final_block = f.block(join).ok_or("join block")?;
    let output = literal_output(
        f,
        final_block,
        source.output,
        source.output_literal,
        b"join",
    )?;
    let [drop_b,drop_s,drop_a]=ordered(f,final_block).filter(|row|matches!(row.operation,Operation::Drop{owner}
        if [a,b].contains(&EntityId::Value(owner))||from_same_producer(f,EntityId::Value(owner),sentinel))).collect::<Vec<_>>()[..]
    else{return Err("exact three resource retirement")};
    require(
        matches!(drop_b.operation,Operation::Drop{owner} if EntityId::Value(owner)==b)
            && matches!(drop_s.operation,Operation::Drop{owner} if from_same_producer(f,EntityId::Value(owner),sentinel))
            && matches!(drop_a.operation,Operation::Drop{owner} if EntityId::Value(owner)==a)
            && drop_b.origin == Origin::Source(source.returned)
            && drop_a.origin == Origin::Source(source.returned)
            && drop_s.origin == Origin::Source(source.sentinel),
        "actual B sentinel A lexical cleanup and source",
    )?;
    let expected = [output.to_vec(), vec![drop_b.id, drop_s.id, drop_a.id]].concat();
    require(
        final_block.instructions == expected,
        "exact output and cleanup effects",
    )?;
    let end = final_block.terminator.as_ref().ok_or("return")?;
    require(
        end.origin == Origin::Source(source.returned)
            && matches!(&end.kind,TerminatorKind::Return{values} if values.is_empty()),
        "exact common return",
    )?;
    let blocks = [entry.id, yes.id, no.id, join];
    require(
        blocks.into_iter().collect::<BTreeSet<_>>().len() == 4
            && f.blocks.iter().all(|block| blocks.contains(&block.id)),
        "complete actual graph",
    )
}
