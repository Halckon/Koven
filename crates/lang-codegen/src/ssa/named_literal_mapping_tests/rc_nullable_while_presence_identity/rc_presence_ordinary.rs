//! Exact source-qualified ordinary NullableBranch products, distinct from forced controls.
use super::*;
use crate::ssa::model::{LoanId, LoanKind};

struct Split<'a> {
    header: &'a Block,
    current: ValueId,
    null: &'a Block,
    null_owner: ValueId,
    body: &'a Block,
    body_owner: ValueId,
    view: LoanId,
}

fn origin(block: &Block, span: Span) -> bool {
    block.terminator.as_ref().map(|term| &term.origin) == Some(&Origin::Source(span))
}

fn split(
    function: &Function,
    nullable: SsaTypeId,
    inner: SsaTypeId,
    span: Span,
) -> Query<Split<'_>> {
    let header = one(
        function.blocks.iter().filter(|block| {
            origin(block, span) && matches!(term(block), Ok(TerminatorKind::NullableBranch { .. }))
        }),
        "unique source NullableBranch",
    )?;
    let current = parameter(function, header, nullable)?;
    let TerminatorKind::NullableBranch {
        owner,
        when_null,
        when_non_null,
        view,
    } = term(header)?
    else {
        return Err("actual nullable terminator".into());
    };
    require(
        *owner == current
            && when_null.target != when_non_null.target
            && header.instructions.is_empty(),
        "exact current owner and distinct nullable edges",
    )?;
    let null = block(function, when_null.target)?;
    let body = block(function, when_non_null.target)?;
    let null_owner = parameter(function, null, nullable)?;
    let [EntityId::Value(body_owner), EntityId::Loan(body_view)] = body.parameters.as_slice()
    else {
        return Err("nonnull edge owns exact nullable and implicit shared view".into());
    };
    require(
        *body_view == *view && *body_owner != current && *body_owner != null_owner,
        "distinct transported owner and exact view",
    )?;
    let owner_data = function
        .entity(EntityId::Value(*body_owner))
        .ok_or("nonnull owner absent")?;
    let view_data = function
        .entity(EntityId::Loan(*view))
        .ok_or("nonnull view absent")?;
    require(
        owner_data.ty == EntityType::Value(nullable)
            && owner_data.definition
                == Definition::BlockParameter {
                    block: body.id,
                    index: 0,
                }
            && view_data.ty
                == EntityType::Loan {
                    kind: LoanKind::Shared,
                    target: inner,
                }
            && view_data.definition
                == Definition::BlockParameter {
                    block: body.id,
                    index: 1,
                },
        "exact nonnull parameter definitions/types",
    )?;
    exact_incoming(function, null.id, &[(header.id, current)])?;
    exact_incoming(function, body.id, &[(header.id, current)])?;
    Ok(Split {
        header,
        current,
        null,
        null_owner,
        body,
        body_owner: *body_owner,
        view: *view,
    })
}

fn end_view<'a>(
    function: &'a Function,
    body: &Block,
    view: LoanId,
    span: Span,
) -> Query<&'a Instruction> {
    let end = instruction_at(
        function,
        span,
        |op| matches!(op,Operation::BorrowEnd{loan} if *loan==view),
    )?;
    require(
        end.block == body.id && end.results.is_empty(),
        "exact branch view ends in its own body",
    )?;
    Ok(end)
}

fn path_drop<'a>(
    function: &'a Function,
    owner: ValueId,
    body: &Block,
    span: Span,
) -> Query<&'a Instruction> {
    let drop = one(
        function
            .instructions
            .iter()
            .filter(|i| matches!(i.operation,Operation::Drop{owner:actual} if actual==owner)),
        "one drop of actual path owner",
    )?;
    require(
        drop.block == body.id && drop.origin == Origin::Source(span) && drop.results.is_empty(),
        "path drop has exact owner and real source origin",
    )?;
    Ok(drop)
}

fn body_output(
    function: &Function,
    body: &Block,
    case: &str,
    facts: &Facts,
) -> Query<[InstructionId; 6]> {
    let expected = format!(
        "{}-body",
        case.strip_suffix("-presence")
            .ok_or("unknown presence case")?
    );
    let literal = instruction_at(
        function,
        facts.body_print_literal,
        |op| matches!(op,Operation::StringLiteral{bytes,..} if bytes==expected.as_bytes()),
    )?;
    let Operation::StringLiteral { string, .. } = literal.operation else {
        return Err("actual string literal".into());
    };
    let value = result(function, literal, string)?;
    let root = instruction_at(
        function,
        facts.body_print_literal,
        |op| matches!(op,Operation::RootPlace{owner} if *owner==value),
    )?;
    let [EntityId::Place(place)] = root.results.as_slice() else {
        return Err("output literal root".into());
    };
    let begin = instruction_at(
        function,
        facts.body_print_literal,
        |op| matches!(op,Operation::BorrowBegin{place:actual,kind:LoanKind::Shared} if actual==place),
    )?;
    let [EntityId::Loan(loan)] = begin.results.as_slice() else {
        return Err("output literal loan".into());
    };
    let print = instruction_at(
        function,
        facts.body_print,
        |op| matches!(op,Operation::PrintString{value} if value==loan),
    )?;
    let end = end_view(function, body, *loan, facts.body_print)?;
    let drop = path_drop(function, value, body, facts.body_print_literal)?;
    require(
        [literal, root, begin, print, end, drop]
            .iter()
            .all(|i| i.block == body.id),
        "actual body output tape",
    )?;
    Ok([literal.id, root.id, begin.id, print.id, end.id, drop.id])
}

pub(super) fn inspect(
    function: &Function,
    nullable: SsaTypeId,
    inner: SsaTypeId,
    case: &str,
    facts: &Facts,
) -> Query<()> {
    owned_function(function, &[nullable])?;
    let entry = first(function)?;
    let seed = parameter(function, entry, nullable)?;
    let s = split(function, nullable, inner, facts.guard)?;
    exact_incoming(function, entry.id, &[])?;
    require(
        s.null.instructions.is_empty(),
        "null edge preserves whole nullable owner",
    )?;
    let output = body_output(function, s.body, case, facts)?;
    let end_span = if case == "break-presence" {
        facts.body_break
    } else if case == "return-presence" {
        facts.body_return
    } else {
        facts.inspect_drop_origin
    }
    .ok_or("source view-end origin absent")?;
    let end = end_view(function, s.body, s.view, end_span)?;
    let mut tape = output.to_vec();
    let mut allowed = vec![end.id];
    if case == "break-presence" {
        require(
            s.header.id == entry.id
                && s.current == seed
                && facts.inspect_drop_origin.is_none()
                && facts.body_null.is_none(),
            "break moves unchanged same-iteration owner",
        )?;
        tape.push(end.id);
        let joined = block(function, branch(s.body)?.target)?;
        require(
            branch(s.null)?.target == joined.id
                && origin(s.body, end_span)
                && origin(s.null, facts.while_span)
                && joined.instructions.is_empty(),
            "break and null paths join at original source exits",
        )?;
        exact_incoming(
            function,
            joined.id,
            &[(s.body.id, s.body_owner), (s.null.id, s.null_owner)],
        )?;
        returned(
            joined,
            parameter(function, joined, nullable)?,
            facts.tail_return,
        )?;
        block_set(function, &[entry.id, s.null.id, s.body.id, joined.id])?;
    } else {
        let null = instruction_at(
            function,
            facts.body_null.ok_or("body null absent")?,
            |op| matches!(op,Operation::NullableNull{nullable:actual} if *actual==nullable),
        )?;
        let replacement = result(function, null, nullable)?;
        let drop = path_drop(
            function,
            s.body_owner,
            s.body,
            facts
                .inspect_drop_origin
                .ok_or("actual inspect drop fact absent")?,
        )?;
        require(
            null.block == s.body.id && replacement != s.body_owner,
            "fresh replacement is distinct from consumed owner",
        )?;
        tape.extend([null.id, end.id, drop.id]);
        allowed.extend([null.id, drop.id]);
        returned(s.null, s.null_owner, facts.tail_return)?;
        if case == "return-presence" {
            require(
                s.header.id == entry.id && s.current == seed,
                "return guard is actual entry owner",
            )?;
            returned(
                s.body,
                replacement,
                facts.body_return.ok_or("body return absent")?,
            )?;
            block_set(function, &[entry.id, s.null.id, s.body.id])?;
        } else {
            require(
                matches!(case, "normal-presence" | "continue-presence")
                    && s.header.id != entry.id
                    && entry.instructions.is_empty()
                    && branch(entry)?.target == s.header.id
                    && origin(entry, facts.while_span),
                "actual preheader transports sole initial owner",
            )?;
            require(
                branch(s.body)?.target == s.header.id
                    && origin(s.body, facts.backedge_origin.ok_or("backedge span absent")?),
                "normal/continue actual replacement backedge",
            )?;
            exact_incoming(
                function,
                s.header.id,
                &[(entry.id, seed), (s.body.id, replacement)],
            )?;
            block_set(function, &[entry.id, s.header.id, s.null.id, s.body.id])?;
        }
    }
    require(
        s.body.instructions == tape,
        "exact body output, view end and drop ordering",
    )?;
    owner_operations(function, nullable, inner, &allowed)
}

pub(super) fn reader(
    function: &Function,
    nullable: SsaTypeId,
    inner: SsaTypeId,
    boolean: SsaTypeId,
    facts: &Facts,
) -> Query<()> {
    owned_function(function, &[boolean])?;
    let entry = first(function)?;
    let s = split(function, nullable, inner, facts.reader_comparison)?;
    require(
        s.header.id == entry.id && s.current == parameter(function, entry, nullable)?,
        "reader splits exact input owner",
    )?;
    exact_incoming(function, entry.id, &[])?;
    let end = end_view(function, s.body, s.view, facts.reader_comparison)?;
    let joined = block(function, branch(s.null)?.target)?;
    require(
        branch(s.body)?.target == joined.id && joined.instructions.is_empty(),
        "reader paths join only Boolean result",
    )?;
    let mut allowed = vec![end.id];
    let mut incoming_values = Vec::new();
    for (path, owner, expected) in [(s.null, s.null_owner, true), (s.body, s.body_owner, false)] {
        let drop = path_drop(function, owner, path, facts.reader_drop_origin)?;
        let constant=one(function.instructions.iter().filter(|i| i.block==path.id && i.origin==Origin::Source(facts.reader_comparison) && matches!(i.operation,Operation::Constant(ScalarConstant::Boolean(actual)) if actual==expected)),"exact path comparison Boolean")?;
        let value = result(function, constant, boolean)?;
        let mut tape = vec![];
        if !expected {
            tape.push(end.id);
        }
        tape.extend([drop.id, constant.id]);
        require(
            path.instructions == tape && origin(path, facts.reader_comparison),
            "reader path exact owner retirement and polarity",
        )?;
        allowed.push(drop.id);
        incoming_values.push((path.id, value));
    }
    exact_incoming(function, joined.id, &incoming_values)?;
    returned(
        joined,
        parameter(function, joined, boolean)?,
        facts.reader_return,
    )?;
    block_set(function, &[entry.id, s.null.id, s.body.id, joined.id])?;
    owner_operations(function, nullable, inner, &allowed)
}

fn mutation(
    program: &mut Program,
    selected: FunctionId,
    case: &str,
    facts: &Facts,
    span: Span,
    label: &str,
    change: impl FnOnce(&mut Function),
) {
    let module = program.module(selected.module()).unwrap();
    let original = source_function(module, span).unwrap().clone();
    let id = original.id;
    change(
        program
            .module_mut(id.module())
            .unwrap()
            .function_mut(id)
            .unwrap(),
    );
    let verified = crate::ssa::verify::verify_program(program);
    let rejected = inspect_program_with_route(program, selected, case, facts, true);
    *program
        .module_mut(id.module())
        .unwrap()
        .function_mut(id)
        .unwrap() = original;
    verified
        .unwrap_or_else(|error| panic!("{case}: {label} must remain verifier-valid: {error:?}"));
    assert!(
        rejected.is_err(),
        "{case}: strict ordinary oracle accepted {label}"
    );
    crate::ssa::verify::verify_program(program).unwrap();
    inspect_program_with_route(program, selected, case, facts, true).unwrap();
}

pub(in crate::ssa) fn assert_ordinary_program(
    program: &mut Program,
    selected: FunctionId,
    case: &str,
    facts: &Facts,
) {
    crate::ssa::verify::verify_program(program).unwrap();
    inspect_program_with_route(program, selected, case, facts, true)
        .unwrap_or_else(|error| panic!("{case}: strict ordinary physical contract: {error}"));
    mutation(
        program,
        selected,
        case,
        facts,
        facts.inspect,
        "wrong guard source",
        |function| {
            let header = function
                .blocks
                .iter_mut()
                .find(|b| origin(b, facts.guard))
                .unwrap();
            header.terminator.as_mut().unwrap().origin = Origin::Source(facts.while_span);
        },
    );
    mutation(
        program,
        selected,
        case,
        facts,
        facts.reader,
        "swapped reader polarity",
        |function| {
            let mut changed = 0;
            for instr in &mut function.instructions {
                if let Operation::Constant(ScalarConstant::Boolean(value)) = &mut instr.operation {
                    *value = !*value;
                    changed += 1;
                }
            }
            assert_eq!(changed, 2);
        },
    );
    if case != "break-presence" {
        mutation(
            program,
            selected,
            case,
            facts,
            facts.inspect,
            "wrong replacement/end order",
            |function| {
                let null = function
                    .instructions
                    .iter()
                    .find(|i| matches!(i.operation, Operation::NullableNull { .. }))
                    .unwrap();
                let null_id = null.id;
                let block = function
                    .blocks
                    .iter_mut()
                    .find(|b| b.id == null.block)
                    .unwrap();
                let index = block
                    .instructions
                    .iter()
                    .position(|id| *id == null_id)
                    .unwrap();
                block.instructions.swap(index, index + 1);
            },
        );
    }
}
