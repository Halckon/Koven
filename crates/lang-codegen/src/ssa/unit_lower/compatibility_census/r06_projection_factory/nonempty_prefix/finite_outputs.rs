//! Finite literal-output tapes; authenticate authored occurrence/order, not text uniqueness.
use super::*;
use lang_frontend::parser::Statement;

fn literal_output_sites(
    unit: &UnitSource,
    function: &Function,
    texts: &[&str],
) -> Option<Vec<(UnitExpressionId, UnitExpressionId)>> {
    let scope = function.origin.span();
    let ast = unit.parsed().ast();
    let header = expression(unit, scope, "false");
    let mut loops = ast.statements().iter().filter_map(|(_, node)| {
        let Statement::While {
            condition, body, ..
        } = node.payload()
        else {
            return None;
        };
        let span = node.span();
        (span.source_id() == scope.source_id()
            && scope.start() <= span.start()
            && span.end() <= scope.end()
            && *condition == header.expression())
        .then_some(*body)
    });
    let body = loops.next()?;
    if loops.next().is_some() {
        return None;
    }
    let Statement::Block { elements } = ast.statements().get(body).ok()?.payload() else {
        return None;
    };
    if elements.len() != texts.len() {
        return None;
    }
    let mut previous = None;
    let mut ids = BTreeSet::new();
    let mut sites = Vec::with_capacity(texts.len());
    for (statement, text) in elements.iter().zip(texts) {
        let Statement::Expression { expression: call } =
            ast.statements().get(*statement).ok()?.payload()
        else {
            return None;
        };
        let node = ast.expressions().get(*call).ok()?;
        let Expression::Call { arguments, .. } = node.payload() else {
            return None;
        };
        let [operand] = arguments.as_slice() else {
            return None;
        };
        let literal_node = ast.expressions().get(operand.value).ok()?;
        let span = node.span();
        let literal_span = literal_node.span();
        if span.source_id() != scope.source_id()
            || span.start() < scope.start()
            || span.end() > scope.end()
            || previous.is_some_and(|end| span.start() < end)
            || literal_span.source_id() != span.source_id()
            || literal_span.start() < span.start()
            || literal_span.end() > span.end()
            || unit.sources().slice(span).ok()? != format!("println(\"{text}\")")
            || unit.sources().slice(literal_span).ok()? != format!("\"{text}\"")
            || !matches!(literal_node.payload(), Expression::String { parts } if parts.iter().all(|part| matches!(part, StringPart::Text(_))))
        {
            return None;
        }
        previous = Some(span.end());
        let call = UnitExpressionId::new(header.source_unit(), *call);
        let literal = UnitExpressionId::new(header.source_unit(), operand.value);
        if !ids.insert(call) || !ids.insert(literal) {
            return None;
        }
        sites.push((call, literal));
    }
    Some(sites)
}

// Each actual authored output has its own typed call, Shared temporary loan,
// and exact normal call-return drop. Do not infer these from rendered SSA.
fn literal_output_sources(unit: &UnitSource, function: &Function, texts: &[&str]) {
    let typed = unit.types();
    let owned = unit.ownership();
    let mut calls = BTreeSet::new();
    let mut literals = BTreeSet::new();
    let mut drop_ordinals = BTreeSet::new();
    for (output, literal) in literal_output_sites(unit, function, texts)
        .expect("actual independent output statement occurrence IDs")
    {
        assert!(calls.insert(output) && literals.insert(literal));
        let call = typed.call(output).expect("actual output descriptor");
        let arguments = call.source_arguments(unit.parsed()).unwrap();
        let [argument] = arguments.as_slice() else {
            panic!("one authored output operand")
        };
        let [formal] = call.arguments() else {
            panic!("one actual output formal")
        };
        let loan = owned
            .loans()
            .iter()
            .filter(|row| row.call() == output)
            .collect::<Vec<_>>();
        let [loan] = loan.as_slice() else {
            panic!("one actual output loan")
        };
        let drop = owned
            .drops()
            .iter()
            .enumerate()
            .filter(|(_, row)| row.point() == UnitDropPoint::CallReturn(output))
            .collect::<Vec<_>>();
        let [(ordinal, drop)] = drop.as_slice() else {
            panic!("one exact output temporary drop")
        };
        assert!(
            drop_ordinals.insert(*ordinal),
            "distinct physical drop ordinal"
        );
        let ast = unit.parsed().ast();
        let Expression::Call { callee, .. } = ast
            .expressions()
            .get(output.expression())
            .unwrap()
            .payload()
        else {
            panic!("actual source-qualified call");
        };
        let UnitCallTarget::External(target) = call.target() else {
            panic!("actual external output target");
        };
        let [reference] = unit.names().names().references_at(
            output.source_unit(),
            ast.expressions().get(*callee).unwrap().span(),
        ) else {
            panic!("one actual source-qualified callee reference");
        };
        let exact_reference = match reference.target() {
            UnitReferenceTarget::External(actual) => *actual == target,
            UnitReferenceTarget::ExternalOverloadSet(actual) => {
                actual.iter().filter(|&&id| id == target).count() == 1
            }
            _ => false,
        };
        assert!(exact_reference);
        let literal_span = unit
            .parsed()
            .ast()
            .expressions()
            .get(literal.expression())
            .unwrap()
            .span();
        let call_span = unit
            .parsed()
            .ast()
            .expressions()
            .get(output.expression())
            .unwrap()
            .span();
        assert!(
            call.expression() == output
                && matches!(call.target(), UnitCallTarget::External(_))
                && call.prints_line()
                && call.receiver().is_none()
                && argument.value == literal.expression()
                && formal.argument_index() == 0
                && formal.parameter_index() == 0
                && formal.mode() == ParameterMode::Borrow
                && Some(formal.parameter_type()) == typed.types().builtin(BuiltinType::String)
                && !formal.crosses_thread()
                && loan.argument() == literal
                && loan.kind() == SourceLoanKind::Shared
                && loan.target() == &UnitLoanTarget::Temporary(literal)
                && loan.begin_span() == literal_span
                && loan.end_span() == call_span
                && drop.target() == UnitDropTarget::Temporary(literal)
                && drop.value_origin() == literal_span
                && !drop.is_conditional_temporary()
        );
    }
    assert_eq!(calls.len(), texts.len());
    assert_eq!(literals.len(), texts.len());
    assert_eq!(drop_ordinals.len(), texts.len());
}

fn ordered_output_tapes<'a>(
    unit: &UnitSource,
    function: &'a Function,
    texts: &[&str],
) -> Option<(Vec<&'a crate::ssa::model::Instruction>, usize)> {
    let sites = literal_output_sites(unit, function, texts)?;
    let ast = unit.parsed().ast();
    let span_at = |id: UnitExpressionId| {
        ast.expressions()
            .get(id.expression())
            .ok()
            .map(|node| node.span())
    };
    let ((first, _), rest) = sites.split_first()?;
    let first = span_at(*first)?;
    let tape = prefix_tape_by_origin(unit, function, |span| span == first)?;
    // Match each actual authored occurrence, even when spelling repeats.
    // Authenticate the same structural true arm and false provider partition.
    for (call, _) in rest {
        let call = span_at(*call)?;
        if tape != prefix_tape_by_origin(unit, function, |span| span == call)? {
            return None;
        }
    }
    let cut = 6;
    if tape.len() != texts.len() * cut {
        return None;
    }
    let mut retired = BTreeSet::new();
    for ((rows, &text), (output, operand)) in tape.chunks_exact(cut).zip(texts).zip(sites) {
        exact_literal_tape(unit, rows, text)?;
        let [literal, _, _, print, end, drop] = rows else {
            return None;
        };
        let call_span = span_at(output)?;
        let literal_span = span_at(operand)?;
        // The ordinary call emitter uses the actual call span for short
        // loan end, then Drop emission uses the checked fact's value_origin.
        // The independent FE oracle above authenticates that precise fact.
        if literal.origin != Origin::Source(literal_span)
            || print.origin != Origin::Source(call_span)
            || end.origin != Origin::Source(call_span)
            || drop.origin != Origin::Source(literal_span)
        {
            return None;
        }
        // No retired owner, place or shared view can be reused.
        if rows.iter().any(|row| {
            row.results.iter().any(|id| retired.contains(id))
                || row
                    .operation
                    .entities()
                    .iter()
                    .any(|id| retired.contains(id))
        }) {
            return None;
        }
        retired.extend(rows.iter().flat_map(|row| row.results.iter().copied()));
    }
    Some((tape, cut))
}

fn validate_two_outputs(unit: &UnitSource, function: &Function) -> Option<()> {
    ordered_output_tapes(unit, function, &["x", "y"]).map(|_| ())
}

fn validate_three_outputs(unit: &UnitSource, function: &Function) -> Option<()> {
    ordered_output_tapes(unit, function, &["x", "y", "z"]).map(|_| ())
}

fn independent_outputs_physical(
    unit: &UnitSource,
    program: &mut Program,
    function: &Function,
    texts: &[&str],
    validate: fn(&UnitSource, &Function) -> Option<()>,
) {
    literal_output_sources(unit, function, texts);
    let (tape, cut) = ordered_output_tapes(unit, function, texts)
        .expect("exact independent output tapes, in source order");
    let mut changed = function.clone();
    // Rotate the authored outputs as complete independent tapes. All internal
    // definitions and lifetimes remain valid, but source ordering is wrong.
    let block = tape[0].block;
    assert!(tape.iter().all(|row| row.block == block));
    let ids = tape.iter().map(|row| row.id).collect::<Vec<_>>();
    let instructions = &mut changed.blocks[block.index()].instructions;
    let start = instructions
        .windows(ids.len())
        .position(|window| window == ids.as_slice())
        .expect("contiguous actual source output tapes");
    instructions[start..start + ids.len()].rotate_left(cut);
    assert_prefix_mutation(
        unit,
        program,
        changed,
        "reordered independent output tapes",
        validate,
    );
    // Even matching text is not proof if it is attributed to the other output.
    let mut changed = function.clone();
    let first = tape[..cut]
        .iter()
        .find(|row| {
            matches!(
                row.operation,
                Operation::PrintLiteral { .. } | Operation::PrintString { .. }
            )
        })
        .unwrap();
    let last = tape[tape.len() - cut..]
        .iter()
        .find(|row| {
            matches!(
                row.operation,
                Operation::PrintLiteral { .. } | Operation::PrintString { .. }
            )
        })
        .unwrap();
    changed
        .instructions
        .iter_mut()
        .find(|row| row.id == last.id)
        .unwrap()
        .origin = first.origin.clone();
    assert_prefix_mutation(
        unit,
        program,
        changed,
        "foreign source output identity",
        validate,
    );
    // Same-typed and verifier-valid owner/loan ends must keep their own
    // source provenance, even when all outputs prove independent drops.
    for (first, second, label) in [
        (
            tape[cut - 2],
            tape[tape.len() - 2],
            "foreign source loan end",
        ),
        (
            tape[cut - 1],
            tape[tape.len() - 1],
            "foreign source owner drop",
        ),
    ] {
        let mut changed = function.clone();
        changed
            .instructions
            .iter_mut()
            .find(|row| row.id == second.id)
            .unwrap()
            .origin = first.origin.clone();
        assert_prefix_mutation(unit, program, changed, label, validate);
    }
    if texts.len() >= 3 {
        let mut flipped = function.clone();
        let header = unique_instruction(function, |row| {
            matches!(
                row.operation,
                Operation::Constant(ScalarConstant::Boolean(false))
            ) && unit.sources().slice(row.origin.span()) == Ok("false")
        })
        .expect("actual authored literal false header")
        .block;
        let TerminatorKind::Conditional {
            when_true,
            when_false,
            ..
        } = &mut flipped.blocks[header.index()]
            .terminator
            .as_mut()
            .unwrap()
            .kind
        else {
            panic!("actual false prefix conditional");
        };
        std::mem::swap(when_true, when_false);
        assert_prefix_mutation(unit, program, flipped, "prefix polarity flip", validate);
        let mut extra = function.clone();
        let saved = extra.blocks[block.index()].terminator.take().unwrap();
        extra
            .append_instruction(
                block,
                Operation::PrintLiteral {
                    bytes: b"extra\n".to_vec(),
                },
                vec![],
                function.origin.clone(),
            )
            .unwrap();
        extra.blocks[block.index()].terminator = Some(saved);
        assert_prefix_mutation(unit, program, extra, "extra true-arm output", validate);
    }
    projection(unit, program, function);
}

pub(super) fn two_outputs_physical(unit: &UnitSource, program: &mut Program, function: &Function) {
    independent_outputs_physical(unit, program, function, &["x", "y"], validate_two_outputs);
}

pub(super) fn three_outputs_physical(
    unit: &UnitSource,
    program: &mut Program,
    function: &Function,
) {
    independent_outputs_physical(
        unit,
        program,
        function,
        &["x", "y", "z"],
        validate_three_outputs,
    );
}

const FOUR: &[&str] = &["x", "y", "z", "w"];
const REPEATED: &[&str] = &["x", "y", "x", "z", "y", "x", "w"];

fn validate_four_outputs(unit: &UnitSource, function: &Function) -> Option<()> {
    ordered_output_tapes(unit, function, FOUR).map(|_| ())
}
fn validate_repeated_outputs(unit: &UnitSource, function: &Function) -> Option<()> {
    ordered_output_tapes(unit, function, REPEATED).map(|_| ())
}
fn four_outputs_physical(unit: &UnitSource, program: &mut Program, function: &Function) {
    independent_outputs_physical(unit, program, function, FOUR, validate_four_outputs);
}
fn repeated_outputs_physical(unit: &UnitSource, program: &mut Program, function: &Function) {
    independent_outputs_physical(unit, program, function, REPEATED, validate_repeated_outputs);
    // Same bytes do not authenticate the first x's physical origin as the
    // third x. The independently valid same-label mutation must fail.
    let (tape, cut) = ordered_output_tapes(unit, function, REPEATED).unwrap();
    let mut changed = function.clone();
    let first = tape[3];
    let third = tape[2 * cut + 3];
    assert_eq!(
        unit.sources().slice(first.origin.span()),
        unit.sources().slice(third.origin.span())
    );
    assert_ne!(first.origin, third.origin);
    changed
        .instructions
        .iter_mut()
        .find(|row| row.id == third.id)
        .unwrap()
        .origin = first.origin.clone();
    assert_prefix_mutation(
        unit,
        program,
        changed,
        "same-text foreign occurrence",
        validate_repeated_outputs,
    );
}

#[test]
fn four_output_false_prefix_reports_actual_refine_and_cleanup() {
    let [(label, original), _] = originals();
    assert_eq!(label, "prefixed-projection-break");
    assert_eq!(original.matches("{}").count(), 1);
    // Exact preexisting four-output neighbor, same package prefix and raw bytes.
    let source = original.replace(
        "{}",
        r#"{ println("x"); println("y"); println("z"); println("w") }"#,
    );
    assert_eq!(source.len(), 393);
    exact_prefix_refine(&source, "four-output-false-prefix", four_outputs_physical);
}

#[test]
fn repeated_output_false_prefix_reports_distinct_occurrences_and_cleanup() {
    let [(label, original), _] = originals();
    assert_eq!(label, "prefixed-projection-break");
    assert_eq!(original.matches("{}").count(), 1);
    let source = original.replace("{}", r#"{ println("x"); println("y"); println("x"); println("z"); println("y"); println("x"); println("w") }"#);
    exact_prefix_refine(
        &source,
        "repeated-output-false-prefix",
        repeated_outputs_physical,
    );
}
