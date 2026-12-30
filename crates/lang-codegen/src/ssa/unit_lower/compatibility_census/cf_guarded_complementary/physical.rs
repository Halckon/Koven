//! Source-aware oracle for the two real nested complementary owner joins.
//! The generic linear SSA verifier is deliberately not used as a substitute
//! for source polarity or same-type owner identity checks.
pub(super) mod factory;
pub(super) mod third;
use crate::ssa::{
    borrow_memory_test_support::borrowed_cleanup_carrier::{incoming, result},
    model::{
        Block, BlockId, Edge, EntityId, EntityType, Function, FunctionId, Instruction,
        InstructionId, LoanKind, Module, Operation, Origin, PlaceAccess, Program, SsaTypeId,
        SsaTypeKind, TerminatorKind,
    },
    refine_subset_tests::from_same_producer,
};
use lang_frontend::source::Span;
use std::collections::{BTreeMap, BTreeSet};

pub(super) struct Source {
    pub worker: Span,
    pub sinks: [Span; 2],
    pub sink_outputs: [Span; 2],
    pub sink_literals: [Span; 2],
    pub controls: [Span; 2],
    pub conditions: [Span; 2],
    pub formations: [Span; 3],
    pub labels: [Span; 3],
    pub calls: [Span; 2],
    pub output: Span,
    pub join_literal: Span,
    pub returned: Span,
    pub sentinel: Span,
    pub false_local: Option<FalseLocal>,
}

pub(super) struct FalseLocal {
    pub formation: Span,
    pub label: Span,
    pub marker: Span,
    pub output: Span,
    pub output_literal: Span,
}

type Check<T> = Result<T, &'static str>;
fn require(ok: bool, message: &'static str) -> Check<()> {
    if ok { Ok(()) } else { Err(message) }
}
fn one<T>(rows: impl IntoIterator<Item = T>, message: &'static str) -> Check<T> {
    let mut rows = rows.into_iter();
    let first = rows.next().ok_or(message)?;
    require(rows.next().is_none(), message)?;
    Ok(first)
}
fn ordered<'a>(f: &'a Function, block: &'a Block) -> impl Iterator<Item = &'a Instruction> {
    block
        .instructions
        .iter()
        .map(|id| f.instruction(*id).unwrap())
}
fn value(inst: &Instruction) -> Check<EntityId> {
    let [v @ EntityId::Value(_)] = inst.results.as_slice() else {
        return Err("value result");
    };
    Ok(*v)
}
fn exact_type(f: &Function, entity: EntityId, ty: SsaTypeId) -> bool {
    f.entity(entity)
        .is_some_and(|row| row.ty == EntityType::Value(ty))
}
fn exact_join(f: &Function, a: BlockId, b: BlockId, join: BlockId) -> Check<()> {
    let rows = incoming(f, join);
    require(
        a != b
            && ![a, b].contains(&join)
            && rows.len() == 2
            && rows.iter().filter(|(id, _)| *id == a).count() == 1
            && rows.iter().filter(|(id, _)| *id == b).count() == 1,
        "join predecessors",
    )
}
fn branch(f: &Function, block: BlockId) -> Check<&Edge> {
    let Some(term) = f.block(block).and_then(|row| row.terminator.as_ref()) else {
        return Err("branch");
    };
    let TerminatorKind::Branch(edge) = &term.kind else {
        return Err("branch");
    };
    Ok(edge)
}

fn formation(f: &Function, at: Span, literal: Span, bytes: &[u8]) -> Check<EntityId> {
    formation_chain(f, at, literal, bytes).map(|(owner, _)| owner)
}
fn formation_chain(
    f: &Function,
    at: Span,
    literal: Span,
    bytes: &[u8],
) -> Check<(EntityId, [InstructionId; 3])> {
    let owner = one(
        f.instructions.iter().filter(|row| {
            row.origin == Origin::Source(at)
                && matches!(row.operation, Operation::HeapAllocate { .. })
        }),
        "owner formation",
    )?;
    let Operation::HeapAllocate { payload, .. } = owner.operation else {
        unreachable!()
    };
    let payload_inst = result(f, EntityId::Value(payload)).ok_or("payload formation")?;
    let Operation::AggregateConstruct { ref fields, .. } = payload_inst.operation else {
        return Err("payload formation");
    };
    let [field] = fields.as_slice() else {
        return Err("payload field");
    };
    let label = result(f, EntityId::Value(*field)).ok_or("payload label")?;
    require(
        label.origin == Origin::Source(literal)
            && matches!(&label.operation,Operation::StringLiteral{bytes:actual,..} if actual==bytes),
        "payload label",
    )?;
    Ok((value(owner)?, [label.id, payload_inst.id, owner.id]))
}

fn guard<'a>(
    f: &'a Function,
    source: &Source,
    index: usize,
    formal: EntityId,
) -> Check<(BlockId, &'a Edge, &'a Edge)> {
    let read = one(
        f.instructions.iter().filter(|row| {
            row.origin == Origin::Source(source.conditions[index])
                && matches!(row.operation, Operation::Read { .. })
        }),
        "selector read",
    )?;
    let Operation::Read {
        source: PlaceAccess::Loan(loan),
    } = read.operation
    else {
        return Err("selector source");
    };
    require(
        from_same_producer(f, EntityId::Loan(loan), formal),
        "selector source",
    )?;
    let EntityId::Value(predicate) = value(read)? else {
        unreachable!()
    };
    let block = f.block(read.block).ok_or("selector block")?;
    let term = block.terminator.as_ref().ok_or("selector branch")?;
    let TerminatorKind::Conditional {
        condition,
        when_true,
        when_false,
    } = &term.kind
    else {
        return Err("selector branch");
    };
    require(
        *condition == predicate
            && term.origin == Origin::Source(source.controls[index])
            && when_true.target != when_false.target,
        "selector branch",
    )?;
    for edge in [when_true, when_false] {
        require(
            incoming(f, edge.target) == [(block.id, edge)],
            "selector entry predecessors",
        )?;
    }
    Ok((block.id, when_true, when_false))
}

// Recover the exact caller-side nullable value for each *individual* owner.
// A same-type sibling or a null produced on the wrong edge is not equivalent.
fn carrier(
    f: &Function,
    block: &Block,
    owner: EntityId,
    nullable: SsaTypeId,
    at: Span,
    absent: bool,
) -> Check<EntityId> {
    let mut matches = ordered(f, block).filter(|row| {
        row.origin == Origin::Source(at)
            && if absent {
                matches!(row.operation,Operation::NullableNull{nullable:ty} if ty==nullable)
            } else {
                matches!(row.operation,Operation::NullableWrap{nullable:ty,owner:actual}
                if ty==nullable&&from_same_producer(f,EntityId::Value(actual),owner))
            }
    });
    let row = one(&mut matches, "carrier formation")?;
    let value = value(row)?;
    require(exact_type(f, value, nullable), "carrier type")?;
    Ok(value)
}

fn column(
    f: &Function,
    join: BlockId,
    left: &Edge,
    right: &Edge,
    left_value: EntityId,
    right_value: EntityId,
    ty: SsaTypeId,
) -> Check<(usize, EntityId)> {
    let block = f.block(join).ok_or("join block")?;
    require(
        left.target == join
            && right.target == join
            && left.arguments.len() == block.parameters.len()
            && right.arguments.len() == block.parameters.len(),
        "join columns",
    )?;
    one(
        block
            .parameters
            .iter()
            .copied()
            .enumerate()
            .filter(|(i, param)| {
                exact_type(f, *param, ty)
                    && left.arguments[*i] == left_value
                    && right.arguments[*i] == right_value
            }),
        "owner column",
    )
}

fn call(
    f: &Function,
    block: &Block,
    source: Span,
    sink: FunctionId,
    owner: EntityId,
) -> Check<InstructionId> {
    let row = one(
        ordered(f, block).filter(|row| matches!(row.operation, Operation::DirectCall { .. })),
        "selected call count",
    )?;
    let Operation::DirectCall {
        callee,
        receiver: None,
        ref arguments,
    } = row.operation
    else {
        return Err("selected call");
    };
    require(
        callee == sink
            && row.origin == Origin::Source(source)
            && arguments.len() == 1
            && from_same_producer(f, arguments[0], owner)
            && row.results.is_empty(),
        "selected call",
    )?;
    require(
        block.instructions.first() == Some(&row.id),
        "call before carrier",
    )?;
    Ok(row.id)
}

// The authored literal output must use the actual String owner and Shared
// loan; verify the local output retirement before any resource Drop.
fn literal_output(
    f: &Function,
    block: &Block,
    call_span: Span,
    literal: Span,
    bytes: &[u8],
) -> Check<[InstructionId; 6]> {
    let print = one(
        ordered(f, block).filter(|row| {
            row.origin == Origin::Source(call_span)
                && matches!(row.operation, Operation::PrintString { .. })
        }),
        "output",
    )?;
    let Operation::PrintString { value: loan } = print.operation else {
        unreachable!()
    };
    let literal=one(ordered(f,block).filter(|row|row.origin==Origin::Source(literal)
        && matches!(&row.operation,Operation::StringLiteral{bytes:actual,..} if actual==bytes)),"output literal")?;
    let literal_owner = value(literal)?;
    let begin = one(
        ordered(f, block).filter(|row| {
            matches!(
                row.operation,
                Operation::BorrowBegin {
                    kind: LoanKind::Shared,
                    ..
                }
            ) && row.results.as_slice() == [EntityId::Loan(loan)]
        }),
        "output loan",
    )?;
    let Operation::BorrowBegin { place, .. } = begin.operation else {
        unreachable!()
    };
    let place = result(f, EntityId::Place(place)).ok_or("output place")?;
    require(
        matches!(place.operation,Operation::RootPlace{owner} if from_same_producer(f,EntityId::Value(owner),literal_owner)),
        "output owner",
    )?;
    let end = one(
        ordered(f, block).filter(|row| row.operation == Operation::BorrowEnd { loan }),
        "output end",
    )?;
    let drop=one(ordered(f,block).filter(|row|
        matches!(row.operation,Operation::Drop{owner} if from_same_producer(f,EntityId::Value(owner),literal_owner))),"output drop")?;
    let expected = [literal.id, place.id, begin.id, print.id, end.id, drop.id];
    let actual = block
        .instructions
        .iter()
        .copied()
        .filter(|id| expected.contains(id))
        .collect::<Vec<_>>();
    require(actual == expected, "output order")?;
    Ok(expected)
}

#[derive(Debug)]
struct Trace {
    outer: BlockId,
    inner: BlockId,
    inner_arms: [BlockId; 2],
    inner_join: BlockId,
    disabled: BlockId,
    final_join: BlockId,
    inner_slots: [usize; 2],
    final_slots: [usize; 2],
    calls: [InstructionId; 2],
    disabled_wraps: [InstructionId; 2],
    drops: [InstructionId; 3],
}

fn check(module: &Module, f: &Function, sinks: [FunctionId; 2], source: &Source) -> Check<Trace> {
    require(f.origin == Origin::Source(source.worker), "worker source")?;
    let entry = f.block(f.entry_block().ok_or("entry")?).ok_or("entry")?;
    let [flag1 @ EntityId::Loan(_), flag2 @ EntityId::Loan(_)] = entry.parameters.as_slice() else {
        return Err("selector ABI");
    };
    require(flag1 != flag2, "selector ABI")?;
    for formal in [flag1, flag2] {
        let Some(EntityType::Loan {
            kind: LoanKind::Shared,
            target,
        }) = f.entity(*formal).map(|row| row.ty)
        else {
            return Err("selector ABI");
        };
        require(
            module.type_kind(target) == Some(&SsaTypeKind::Boolean),
            "selector type",
        )?;
    }
    let first = formation(f, source.formations[0], source.labels[0], b"first")?;
    let sentinel = formation(f, source.formations[1], source.labels[1], b"sentinel")?;
    let second = formation(f, source.formations[2], source.labels[2], b"second")?;
    require(
        first != second && first != sentinel && second != sentinel,
        "distinct owner roots",
    )?;
    let Some(EntityType::Value(resource)) = f.entity(first).map(|row| row.ty) else {
        return Err("resource type");
    };
    require(
        matches!(
            module.type_kind(resource),
            Some(SsaTypeKind::HeapOwner { .. })
        ) && exact_type(f, second, resource)
            && exact_type(f, sentinel, resource),
        "resource type",
    )?;
    // Determine nullable type from the actual proved null carrier, and
    // verify it represents this exact heap owner type.
    let nullable = one(
        f.instructions
            .iter()
            .filter_map(|row| match row.operation {
                Operation::NullableNull { nullable }
                    if row.origin == Origin::Source(source.controls[1]) =>
                {
                    Some(nullable)
                }
                _ => None,
            })
            .collect::<BTreeSet<_>>(),
        "nullable type",
    )?;
    require(
        module.type_kind(nullable) == Some(&SsaTypeKind::NullableHandle { inner: resource }),
        "nullable type",
    )?;

    let (outer, enabled, disabled) = guard(f, source, 0, *flag1)?;
    let (inner, inner_true, inner_false) = guard(f, source, 1, *flag2)?;
    require(
        outer == entry.id && enabled.target == inner,
        "outer polarity",
    )?;
    let yes = f.block(inner_true.target).ok_or("inner true")?;
    let no = f.block(inner_false.target).ok_or("inner false")?;
    let calls = [
        call(f, yes, source.calls[0], sinks[0], first)?,
        call(f, no, source.calls[1], sinks[1], second)?,
    ];
    require(
        f.instructions
            .iter()
            .filter(|row| matches!(row.operation, Operation::DirectCall { .. }))
            .count()
            == 2,
        "exclusive calls",
    )?;
    for block in [yes, no] {
        require(
            block.instructions.len() == 3
                && ordered(f, block)
                    .filter(|row| {
                        matches!(
                            row.operation,
                            Operation::NullableWrap { .. } | Operation::NullableNull { .. }
                        )
                    })
                    .count()
                    == 2,
            "inner actions",
        )?;
    }
    let true_values = [
        carrier(f, yes, first, nullable, source.controls[1], true)?,
        carrier(f, yes, second, nullable, source.controls[1], false)?,
    ];
    let false_values = [
        carrier(f, no, first, nullable, source.controls[1], false)?,
        carrier(f, no, second, nullable, source.controls[1], true)?,
    ];
    let true_edge = branch(f, yes.id)?;
    let false_edge = branch(f, no.id)?;
    let inner_join = true_edge.target;
    require(false_edge.target == inner_join, "inner join")?;
    exact_join(f, yes.id, no.id, inner_join)?;
    let (i0, first_intermediate) = column(
        f,
        inner_join,
        true_edge,
        false_edge,
        true_values[0],
        false_values[0],
        nullable,
    )?;
    let (i1, second_intermediate) = column(
        f,
        inner_join,
        true_edge,
        false_edge,
        true_values[1],
        false_values[1],
        nullable,
    )?;
    require(
        i0 != i1 && first_intermediate != second_intermediate,
        "inner columns",
    )?;

    // Outer false must retain both distinct original owners; no sink, no
    // hidden retirement, no fabricated null. Outer true transfers *both*
    // authenticated inner columns to the real outer join.
    let disabled_block = f.block(disabled.target).ok_or("disabled block")?;
    if source.false_local.is_none() {
        require(disabled_block.instructions.len() == 2, "disabled actions")?;
    }
    let disabled_values = [
        carrier(
            f,
            disabled_block,
            first,
            nullable,
            source.controls[0],
            false,
        )?,
        carrier(
            f,
            disabled_block,
            second,
            nullable,
            source.controls[0],
            false,
        )?,
    ];
    let disabled_wraps = [
        result(f, disabled_values[0]).ok_or("disabled wrap")?.id,
        result(f, disabled_values[1]).ok_or("disabled wrap")?.id,
    ];
    if let Some(local) = &source.false_local {
        let (local_owner, [ctor_label, ctor_payload, ctor_allocate]) =
            formation_chain(f, local.formation, local.label, b"branch")?;
        require(
            ![first, sentinel, second].contains(&local_owner)
                && exact_type(f, local_owner, resource),
            "distinct lexical false-arm owner",
        )?;
        require(
            f.instruction(ctor_payload).ok_or("local aggregate")?.origin
                == Origin::Source(local.formation),
            "exact authored local payload",
        )?;
        let [
            out_literal,
            out_place,
            out_begin,
            out_print,
            out_end,
            out_drop,
        ] = literal_output(
            f,
            disabled_block,
            local.output,
            local.output_literal,
            b"disabled",
        )?;
        let drop = one(
            f.instructions.iter().filter(|row| matches!(row.operation,
                Operation::Drop { owner } if from_same_producer(f, EntityId::Value(owner), local_owner))),
            "one lexical local retirement",
        )?;
        require(
            drop.block == disabled_block.id && drop.origin == Origin::Source(local.marker),
            "lexical local retirement edge",
        )?;
        // The exact RefinedBody lane has three formation operations, one
        // non-emitting local Alias (statements.rs), the six output operations,
        // one lexical Drop, and finally the two physical outer nullable wraps.
        // Authenticate the entire emitted statement list, not just operation
        // counts: even an extra operand-free PrintLiteral would alter semantics.
        require(
            disabled_block.instructions.as_slice()
                == [
                    ctor_label,
                    ctor_payload,
                    ctor_allocate,
                    out_literal,
                    out_place,
                    out_begin,
                    out_print,
                    out_end,
                    out_drop,
                    drop.id,
                    disabled_wraps[0],
                    disabled_wraps[1],
                ],
            "exact ordered false-arm effects and outer owner transport",
        )?;
        require(
            branch(f, disabled_block.id)?
                .arguments
                .iter()
                .all(|arg| !from_same_producer(f, *arg, local_owner)),
            "branch-local owner must not leave lexical arm",
        )?;
    }
    let enabled_edge = branch(f, inner_join)?;
    let disabled_edge = branch(f, disabled_block.id)?;
    require(
        f.block(inner_join).unwrap().instructions.is_empty(),
        "no intermediate effects",
    )?;
    let final_join = enabled_edge.target;
    require(disabled_edge.target == final_join, "outer join")?;
    exact_join(f, inner_join, disabled_block.id, final_join)?;
    let (f0, first_final) = column(
        f,
        final_join,
        enabled_edge,
        disabled_edge,
        first_intermediate,
        disabled_values[0],
        nullable,
    )?;
    let (f1, second_final) = column(
        f,
        final_join,
        enabled_edge,
        disabled_edge,
        second_intermediate,
        disabled_values[1],
        nullable,
    )?;
    require(f0 != f1 && first_final != second_final, "final columns")?;

    let final_block = f.block(final_join).ok_or("final block")?;
    let [_, _, _, _, _, output_end] =
        literal_output(f, final_block, source.output, source.join_literal, b"join")?;
    let drops = ordered(f, final_block)
        .filter(|row| {
            matches!(row.operation,Operation::Drop{owner} if
        EntityId::Value(owner)==first_final || EntityId::Value(owner)==second_final ||
        from_same_producer(f,EntityId::Value(owner),sentinel))
        })
        .collect::<Vec<_>>();
    let [drop_second, drop_sentinel, drop_first] = drops.as_slice() else {
        return Err("final drops");
    };
    let EntityId::Value(first_owner) = first_final else {
        unreachable!()
    };
    let EntityId::Value(second_owner) = second_final else {
        unreachable!()
    };
    require(
        drop_second.operation
            == Operation::Drop {
                owner: second_owner,
            }
            && drop_first.operation == Operation::Drop { owner: first_owner }
            && matches!(drop_sentinel.operation,Operation::Drop{owner} if from_same_producer(f,EntityId::Value(owner),sentinel)),
        "final cleanup order",
    )?;
    require(
        drop_second.origin == Origin::Source(source.returned)
            && drop_first.origin == Origin::Source(source.returned)
            && drop_sentinel.origin == Origin::Source(source.sentinel),
        "cleanup source markers",
    )?;
    let drop_ids = [drop_second.id, drop_sentinel.id, drop_first.id];
    require(
        final_block
            .instructions
            .ends_with(&[output_end, drop_ids[0], drop_ids[1], drop_ids[2]]),
        "output before final drops",
    )?;
    let end = final_block.terminator.as_ref().ok_or("return")?;
    require(
        end.origin == Origin::Source(source.returned)
            && matches!(&end.kind,TerminatorKind::Return{values} if values.is_empty()),
        "return",
    )?;
    // No original owner may be dropped elsewhere, and no duplicate physical
    // final carrier retirement can be hidden in an unrelated block.
    require(
        f.instructions
            .iter()
            .filter(|row| {
                matches!(row.operation,Operation::Drop{owner} if
        [first_final,second_final].contains(&EntityId::Value(owner))
            ||from_same_producer(f,EntityId::Value(owner),sentinel)
            ||from_same_producer(f,EntityId::Value(owner),first)
            ||from_same_producer(f,EntityId::Value(owner),second))
            })
            .count()
            == 3,
        "unique resource retirement",
    )?;
    let blocks = [
        outer,
        inner,
        yes.id,
        no.id,
        inner_join,
        disabled_block.id,
        final_join,
    ];
    require(
        blocks.into_iter().collect::<BTreeSet<_>>().len() == 7
            && f.blocks.iter().all(|row| blocks.contains(&row.id)),
        "complete physical graph",
    )?;
    Ok(Trace {
        outer,
        inner,
        inner_arms: [yes.id, no.id],
        inner_join,
        disabled: disabled_block.id,
        final_join,
        inner_slots: [i0, i1],
        final_slots: [f0, f1],
        calls,
        disabled_wraps,
        drops: drop_ids,
    })
}

pub(super) fn verify(
    program: &Program,
    completed: &BTreeMap<&'static str, BTreeSet<(String, usize, usize)>>,
    source: Source,
) {
    let function = |span| {
        one(
            program
                .modules
                .iter()
                .flat_map(|module| module.functions.iter())
                .filter(|f| f.origin == Origin::Source(span)),
            "actual source function",
        )
        .unwrap()
    };
    let f = function(source.worker);
    let key = (f.name.clone(), source.worker.start(), source.worker.end());
    assert_eq!(
        completed
            .iter()
            .filter_map(|(&route, rows)| rows.contains(&key).then_some(route))
            .collect::<Vec<_>>(),
        ["refine"]
    );
    let sinks = source.sinks.map(function);
    for (ordinal, (sink, expected)) in sinks
        .into_iter()
        .zip([b"take first".as_slice(), b"take second".as_slice()])
        .enumerate()
    {
        let entry = sink.block(sink.entry_block().unwrap()).unwrap();
        let [argument @ EntityId::Value(_)] = entry.parameters.as_slice() else {
            panic!("one actual owning sink argument");
        };
        let [drop] = sink.instructions.iter().filter(|row|
            matches!(row.operation,Operation::Drop{owner} if from_same_producer(sink,EntityId::Value(owner),*argument))).collect::<Vec<_>>()[..]
        else { panic!("exact owning sink cleanup"); };
        let [print] = sink
            .instructions
            .iter()
            .filter(|row| {
                row.origin == Origin::Source(source.sink_outputs[ordinal])
                    && matches!(row.operation, Operation::PrintString { .. })
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("exact authored sibling output");
        };
        let [_, _, _, _, _, after] = literal_output(
            sink,
            sink.block(print.block).unwrap(),
            source.sink_outputs[ordinal],
            source.sink_literals[ordinal],
            expected,
        )
        .unwrap();
        assert_eq!(print.block, drop.block);
        let instructions = &sink.block(drop.block).unwrap().instructions;
        assert!(
            instructions.iter().position(|id| *id == after).unwrap()
                < instructions.iter().position(|id| *id == drop.id).unwrap()
        );
    }
    let module = program.module(f.id.module()).unwrap();
    let sink_ids = sinks.map(|sink| sink.id);
    let trace =
        check(module, f, sink_ids, &source).expect("exact physical guarded owner transport");
    println!("SPEC1437 actual physical {trace:?}");

    // Source-aware oracle controls of the same emitted program. Some owner
    // swaps are still structurally legal SSA; rejection here is not a claim
    // that the generic SSA verifier must reject them.
    for fault in 0..12 {
        let mut changed = f.clone();
        match fault {
            0 | 1 => {
                let block = if fault == 0 { trace.outer } else { trace.inner };
                let TerminatorKind::Conditional {
                    when_true,
                    when_false,
                    ..
                } = &mut changed.blocks[block.index()]
                    .terminator
                    .as_mut()
                    .unwrap()
                    .kind
                else {
                    unreachable!()
                };
                std::mem::swap(when_true, when_false);
            }
            2 => {
                let TerminatorKind::Branch(edge) = &mut changed.blocks[trace.inner_arms[0].index()]
                    .terminator
                    .as_mut()
                    .unwrap()
                    .kind
                else {
                    unreachable!()
                };
                edge.arguments
                    .swap(trace.inner_slots[0], trace.inner_slots[1]);
            }
            3 => {
                let [first, second] = trace.disabled_wraps.map(|id| id.index());
                let [first, second] = changed
                    .instructions
                    .get_disjoint_mut([first, second])
                    .unwrap();
                let (
                    Operation::NullableWrap { owner: a, .. },
                    Operation::NullableWrap { owner: b, .. },
                ) = (&mut first.operation, &mut second.operation)
                else {
                    unreachable!()
                };
                std::mem::swap(a, b);
            }
            4 => {
                let TerminatorKind::Branch(edge) = &mut changed.blocks[trace.inner_join.index()]
                    .terminator
                    .as_mut()
                    .unwrap()
                    .kind
                else {
                    unreachable!()
                };
                edge.arguments
                    .swap(trace.final_slots[0], trace.final_slots[1]);
            }
            5 => {
                changed.instructions[trace.calls[0].index()].origin =
                    Origin::Source(source.calls[1])
            }
            6 => {
                let Operation::DirectCall { callee, .. } =
                    &mut changed.instructions[trace.calls[0].index()].operation
                else {
                    unreachable!()
                };
                *callee = sink_ids[1];
            }
            7 => {
                let row = &mut changed.instructions[trace.drops[0].index()];
                let Operation::Drop { owner } = row.operation else {
                    unreachable!()
                };
                row.operation = Operation::Consume { owner };
            }
            8 => {
                let ids = &mut changed.blocks[trace.final_join.index()].instructions;
                let first = ids.iter().position(|id| *id == trace.drops[0]).unwrap();
                let last = ids.iter().position(|id| *id == trace.drops[2]).unwrap();
                ids.swap(first, last);
            }
            9 => {
                let TerminatorKind::Branch(edge) = &mut changed.blocks[trace.disabled.index()]
                    .terminator
                    .as_mut()
                    .unwrap()
                    .kind
                else {
                    unreachable!()
                };
                edge.arguments
                    .swap(trace.final_slots[0], trace.final_slots[1]);
            }
            10 => {
                changed.instructions[trace.drops[0].index()].origin =
                    Origin::Source(source.sentinel)
            }
            11 => {
                let entry = changed.block(changed.entry_block().unwrap()).unwrap();
                let [_, EntityId::Loan(other)] = entry.parameters.as_slice() else {
                    unreachable!()
                };
                let other = *other;
                let read = one(
                    changed.instructions.iter_mut().filter(|row| {
                        row.origin == Origin::Source(source.conditions[0])
                            && matches!(row.operation, Operation::Read { .. })
                    }),
                    "mutation selector read",
                )
                .unwrap();
                read.operation = Operation::Read {
                    source: PlaceAccess::Loan(other),
                };
            }
            _ => unreachable!(),
        }
        assert!(
            check(module, &changed, sink_ids, &source).is_err(),
            "source-aware mutation {fault} must not authenticate"
        );
    }
    if let Some(local) = &source.false_local {
        let drop = one(
            f.instructions.iter().filter(|row| {
                row.origin == Origin::Source(local.marker)
                    && matches!(row.operation, Operation::Drop { .. })
            }),
            "actual local drop mutation",
        )
        .unwrap();
        let literal = one(
            f.instructions.iter().filter(|row| {
                row.origin == Origin::Source(local.output_literal)
                    && matches!(row.operation, Operation::StringLiteral { .. })
            }),
            "actual local output mutation",
        )
        .unwrap();
        let mut changed = f.clone();
        changed.instructions[drop.id.index()].origin = Origin::Source(source.sentinel);
        assert!(
            check(module, &changed, sink_ids, &source).is_err(),
            "wrong lexical local origin"
        );

        let mut changed = f.clone();
        let Operation::StringLiteral { bytes, .. } =
            &mut changed.instructions[literal.id.index()].operation
        else {
            unreachable!()
        };
        bytes.clear();
        assert!(
            check(module, &changed, sink_ids, &source).is_err(),
            "wrong disabled literal"
        );

        let mut changed = f.clone();
        let ids = &mut changed.blocks[trace.disabled.index()].instructions;
        let drop_index = ids.iter().position(|id| *id == drop.id).unwrap();
        let print_index = ids.iter().position(|id| *id == literal.id).unwrap();
        ids.swap(drop_index, print_index);
        assert!(
            check(module, &changed, sink_ids, &source).is_err(),
            "early lexical drop"
        );

        let mut changed = f.clone();
        let block = trace.disabled;
        let terminator = changed.blocks[block.index()].terminator.take().unwrap();
        changed
            .append_instruction(
                block,
                Operation::PrintLiteral {
                    bytes: b"unexpected\n".to_vec(),
                },
                Vec::new(),
                Origin::Source(local.output),
            )
            .unwrap();
        changed.blocks[block.index()].terminator = Some(terminator);
        assert!(
            check(module, &changed, sink_ids, &source).is_err(),
            "unexpected false-arm effect"
        );
    }
}
