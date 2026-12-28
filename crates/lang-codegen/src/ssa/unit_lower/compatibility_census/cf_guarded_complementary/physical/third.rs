//! Exact physical extension of the existing guarded-pair oracle.
use super::*;

pub(in super::super) struct Third {
    pub sink: Span,
    pub sink_output: Span,
    pub sink_literal: Span,
    pub formation: Span,
    pub label: Span,
    pub call: Span,
}

fn check(
    module: &Module,
    f: &Function,
    sinks: [FunctionId; 3],
    source: &Source,
    third: &Third,
    report_actual: bool,
) -> Check<()> {
    let entry = f.block(f.entry_block().ok_or("entry")?).ok_or("entry")?;
    let [flag1 @ EntityId::Loan(_), flag2 @ EntityId::Loan(_)] = entry.parameters.as_slice() else {
        return Err("selector formal");
    };
    let (a, fa) = formation_chain(f, source.formations[0], source.labels[0], b"first")?;
    let (p, fp) = formation_chain(f, source.formations[1], source.labels[1], b"sentinel")?;
    let (b, fb) = formation_chain(f, source.formations[2], source.labels[2], b"second")?;
    let (c, fc) = formation_chain(f, third.formation, third.label, b"third")?;
    let formations = [fa, fp, fb, fc].concat();
    require(
        entry.instructions.len() == 13 && entry.instructions[..12] == formations,
        "exact original formation order before outer selector",
    )?;
    for (i, ids) in [fa, fp, fb, fc].into_iter().enumerate() {
        let at = [
            source.formations[0],
            source.formations[1],
            source.formations[2],
            third.formation,
        ][i];
        require(
            f.instruction(ids[1])
                .is_some_and(|row| row.origin == Origin::Source(at)),
            "exact aggregate formation origin",
        )?;
    }
    let roots = [a, p, b, c];
    require(
        roots.into_iter().collect::<BTreeSet<_>>().len() == 4,
        "four distinct roots",
    )?;
    let Some(EntityType::Value(resource)) = f.entity(a).map(|row| row.ty) else {
        return Err("resource");
    };
    require(
        roots.iter().all(|root| exact_type(f, *root, resource)),
        "nominal resource",
    )?;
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
        "actual nullable type",
    )?;
    require(
        module.type_kind(nullable) == Some(&SsaTypeKind::NullableHandle { inner: resource }),
        "nullable carrier type",
    )?;
    let (outer, enabled, disabled) = guard(f, source, 0, *flag1)?;
    let (inner, when_true, when_false) = guard(f, source, 1, *flag2)?;
    require(
        outer == entry.id && enabled.target == inner,
        "guard polarity",
    )?;
    let yes = f.block(when_true.target).ok_or("yes")?;
    let no = f.block(when_false.target).ok_or("no")?;
    call(f, yes, source.calls[0], sinks[0], a)?;
    call(f, no, source.calls[1], sinks[1], b)?;
    require(
        yes.instructions.len() == 3 && no.instructions.len() == 3,
        "exact inner effects",
    )?;
    let yt = [
        carrier(f, yes, a, nullable, source.controls[1], true)?,
        carrier(f, yes, b, nullable, source.controls[1], false)?,
    ];
    let nt = [
        carrier(f, no, a, nullable, source.controls[1], false)?,
        carrier(f, no, b, nullable, source.controls[1], true)?,
    ];
    let ye = branch(f, yes.id)?;
    let ne = branch(f, no.id)?;
    let inner_join = ye.target;
    exact_join(f, yes.id, no.id, inner_join)?;
    let (ai, am) = column(f, inner_join, ye, ne, yt[0], nt[0], nullable)?;
    let (bi, bm) = column(f, inner_join, ye, ne, yt[1], nt[1], nullable)?;
    require(ai != bi, "distinct inner carrier columns")?;
    let retained = f.block(inner_join).ok_or("retained")?;
    let consumed = f.block(disabled.target).ok_or("consumed")?;
    call(f, consumed, third.call, sinks[2], c)?;
    require(
        consumed.instructions.len() == 4 && retained.instructions.len() == 1,
        "exact outer effects",
    )?;
    let ct = carrier(f, retained, c, nullable, source.controls[0], false)?;
    let cf = carrier(f, consumed, c, nullable, source.controls[0], true)?;
    let af = carrier(f, consumed, a, nullable, source.controls[0], false)?;
    let bf = carrier(f, consumed, b, nullable, source.controls[0], false)?;
    let re = branch(f, inner_join)?;
    let ce = branch(f, consumed.id)?;
    let join = re.target;
    exact_join(f, inner_join, consumed.id, join)?;
    let (aidx, ax) = column(f, join, re, ce, am, af, nullable)?;
    let (bidx, bx) = column(f, join, re, ce, bm, bf, nullable)?;
    let (cidx, cx) = column(f, join, re, ce, ct, cf, nullable)?;
    require(
        [aidx, bidx, cidx]
            .into_iter()
            .collect::<BTreeSet<_>>()
            .len()
            == 3,
        "distinct final carrier columns",
    )?;
    let final_block = f.block(join).ok_or("return block")?;
    let output = literal_output(f, final_block, source.output, source.join_literal, b"join")?;
    require(
        final_block.instructions.len() == 10 && final_block.instructions[..6] == output,
        "exact output before cleanup",
    )?;
    for (rank, (&id, owner, origin)) in final_block.instructions[6..]
        .iter()
        .zip([cx, bx, p, ax])
        .zip([
            source.returned,
            source.returned,
            source.sentinel,
            source.returned,
        ])
        .map(|((id, owner), origin)| (id, owner, origin))
        .enumerate()
    {
        let row = f.instruction(id).ok_or("drop")?;
        let Operation::Drop { owner: actual } = row.operation else {
            return Err("C B P A drop operation");
        };
        let actual = EntityId::Value(actual);
        // A/B/C are the exact final nullable PHI parameters authenticated
        // above from their two physical predecessor columns. Expanding a
        // PHI into concrete producers is correct for the ordinary sentinel,
        // but would replace a unique conditional slot with its Wrap/Null
        // roots and never compare equal to that PHI itself.
        let owner_matches = if rank == 2 {
            from_same_producer(f, actual, owner)
        } else {
            actual == owner
        };
        if report_actual {
            println!(
                "CF-X02 actual final cleanup rank={rank} instruction={id:?} actual={actual:?} expected={owner:?} origin={:?} required_origin={origin:?} matches={owner_matches}",
                row.origin
            );
        }
        require(
            row.origin == Origin::Source(origin) && owner_matches,
            "C B P A drop order and source",
        )?;
    }
    require(
        f.instructions
            .iter()
            .filter(|row| matches!(row.operation, Operation::DirectCall { .. }))
            .count()
            == 3,
        "exact sink calls",
    )?;
    require(
        f.instructions
            .iter()
            .filter(|row| matches!(row.operation, Operation::Drop { .. }))
            .count()
            == 5,
        "exact output and owner retirements",
    )?;
    require(
        final_block.terminator.as_ref().is_some_and(|row| {
            row.origin == Origin::Source(source.returned)
                && matches!(&row.kind,TerminatorKind::Return{values} if values.is_empty())
        }),
        "actual return",
    )?;
    let blocks = [outer, inner, yes.id, no.id, inner_join, consumed.id, join];
    require(
        blocks.into_iter().collect::<BTreeSet<_>>().len() == 7
            && f.blocks.iter().all(|row| blocks.contains(&row.id)),
        "complete physical graph",
    )?;
    Ok(())
}

pub(in super::super) fn verify(
    program: &Program,
    completed: &BTreeMap<&'static str, BTreeSet<(String, usize, usize)>>,
    source: Source,
    third: Third,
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
    let sinks = [source.sinks[0], source.sinks[1], third.sink].map(function);
    for (sink, span, literal, bytes) in [
        (
            sinks[0],
            source.sink_outputs[0],
            source.sink_literals[0],
            b"take first".as_slice(),
        ),
        (
            sinks[1],
            source.sink_outputs[1],
            source.sink_literals[1],
            b"take second".as_slice(),
        ),
        (
            sinks[2],
            third.sink_output,
            third.sink_literal,
            b"take third".as_slice(),
        ),
    ] {
        let entry = sink.block(sink.entry_block().unwrap()).unwrap();
        let [argument @ EntityId::Value(_)] = entry.parameters.as_slice() else {
            panic!("actual owning sink argument");
        };
        let drop=one(sink.instructions.iter().filter(|row|matches!(row.operation,Operation::Drop{owner} if from_same_producer(sink,EntityId::Value(owner),*argument))),"one actual sink cleanup").unwrap();
        let output =
            literal_output(sink, sink.block(drop.block).unwrap(), span, literal, bytes).unwrap();
        assert!(
            sink.block(drop.block)
                .unwrap()
                .instructions
                .ends_with(&[output[5], drop.id])
        );
    }
    let module = program.module(f.id.module()).unwrap();
    let targets = sinks.map(|sink| sink.id);
    check(module, f, targets, &source, &third, true)
        .expect("actual exact third guarded physical CFG");
    // Mutations of the physically emitted function, not a surrogate SSA.
    let mut wrong = f.clone();
    let row = wrong
        .instructions
        .iter_mut()
        .find(|row| {
            row.origin == Origin::Source(third.label)
                && matches!(row.operation, Operation::StringLiteral { .. })
        })
        .unwrap();
    let Operation::StringLiteral { bytes, .. } = &mut row.operation else {
        unreachable!()
    };
    *bytes = b"wrong".to_vec();
    assert!(check(module, &wrong, targets, &source, &third, false).is_err());
    let mut wrong = f.clone();
    let row = wrong
        .instructions
        .iter_mut()
        .find(|row| {
            row.origin == Origin::Source(third.call)
                && matches!(row.operation, Operation::DirectCall { .. })
        })
        .unwrap();
    let Operation::DirectCall { callee, .. } = &mut row.operation else {
        unreachable!()
    };
    *callee = targets[0];
    assert!(check(module, &wrong, targets, &source, &third, false).is_err());
    // Two distinct final nullable carriers of identical SSA type must not
    // trade their lexical destruction order.
    let mut wrong = f.clone();
    let mut drops = wrong.instructions.iter_mut().filter(|row| {
        row.origin == Origin::Source(source.returned)
            && matches!(row.operation, Operation::Drop { .. })
    });
    let first = drops.next().unwrap();
    let second = drops.next().unwrap();
    std::mem::swap(&mut first.operation, &mut second.operation);
    assert!(check(module, &wrong, targets, &source, &third, false).is_err());
}
