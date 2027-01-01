//! Exact approved nonempty false-prefix Refine route and physical cleanup.
use super::*;
mod finite_outputs;
use crate::ssa::model::BlockId;
use finite_outputs::{three_outputs_physical, two_outputs_physical};
use lang_frontend::{
    name_resolution::UnitReferenceTarget,
    ownership_checking::{
        LoanKind as SourceLoanKind, UnitDropPoint, UnitDropTarget, UnitLoanTarget,
    },
    parser::{Expression, StringPart},
    type_checking::{BuiltinType, ParameterMode, UnitDisplayTarget, UnitInterpolationPart},
};
use std::collections::BTreeSet;

fn reached(function: &Function, start: BlockId, stop: BlockId) -> BTreeSet<BlockId> {
    let mut pending = vec![start];
    let mut seen = BTreeSet::new();
    while let Some(block) = pending.pop() {
        if !seen.insert(block) || block == stop {
            continue;
        }
        let block = function.block(block).expect("real target block");
        pending.extend(
            block
                .terminator
                .as_ref()
                .expect("real terminator")
                .kind
                .targets(),
        );
    }
    seen
}

fn unique_instruction(
    function: &Function,
    predicate: impl Fn(&crate::ssa::model::Instruction) -> bool,
) -> Option<&crate::ssa::model::Instruction> {
    let mut rows = function.instructions.iter().filter(|row| predicate(row));
    let only = rows.next()?;
    rows.next().is_none().then_some(only)
}

/// Enumerate the complete structural true-arm tape, in execution order, up to
/// its backedge. This bounded body contains no branch, phi, abort, or other
/// effects; the real false header makes the tape unreachable at runtime.
fn true_arm(
    function: &Function,
    mut current: BlockId,
    header: BlockId,
) -> Option<Vec<&crate::ssa::model::Instruction>> {
    let mut seen = BTreeSet::new();
    let mut tape = Vec::new();
    while current != header {
        if !seen.insert(current) {
            return None;
        }
        let block = function.block(current)?;
        if !block.parameters.is_empty() {
            return None;
        }
        for id in &block.instructions {
            tape.push(function.instruction(*id)?);
        }
        let term = block.terminator.as_ref()?;
        let TerminatorKind::Branch(edge) = &term.kind else {
            return None;
        };
        if term.abort.is_some() || !edge.arguments.is_empty() {
            return None;
        }
        current = edge.target;
    }
    Some(tape)
}

fn exact_print_tape(unit: &UnitSource, rows: &[&crate::ssa::model::Instruction]) -> Option<()> {
    exact_literal_tape(unit, rows, "x")
}

fn exact_literal_tape(
    unit: &UnitSource,
    rows: &[&crate::ssa::model::Instruction],
    text: &str,
) -> Option<()> {
    let sources = unit.sources();
    let printed = format!("println(\"{text}\")");
    let quoted = format!("\"{text}\"");
    let line = format!("{text}\n");
    // A future equivalent literal-emission form must still carry the exact
    // bytes and be the entire tape; the ordinary Refine emitter uses six rows.
    if let [print] = rows {
        return (matches!(&print.operation, Operation::PrintLiteral { bytes } if bytes == line.as_bytes())
            && print.results.is_empty()
            && sources.slice(print.origin.span()) == Ok(printed.as_str()))
        .then_some(());
    }
    let [literal, place, begin, print, end, drop] = rows else {
        return None;
    };
    let [EntityId::Value(owner)] = literal.results.as_slice() else {
        return None;
    };
    let [EntityId::Place(root)] = place.results.as_slice() else {
        return None;
    };
    let [EntityId::Loan(loan)] = begin.results.as_slice() else {
        return None;
    };
    (matches!(&literal.operation, Operation::StringLiteral { bytes, .. } if bytes == text.as_bytes())
        && sources.slice(literal.origin.span()) == Ok(quoted.as_str())
        && matches!(place.operation, Operation::RootPlace { owner: actual } if actual == *owner)
        && matches!(begin.operation, Operation::BorrowBegin { place, kind: LoanKind::Shared } if place == *root)
        && matches!(print.operation, Operation::PrintString { value } if value == *loan)
        && sources.slice(print.origin.span()) == Ok(printed.as_str())
        && matches!(end.operation, Operation::BorrowEnd { loan: actual } if actual == *loan)
        && matches!(drop.operation, Operation::Drop { owner: actual } if actual == *owner)
        && print.results.is_empty() && end.results.is_empty() && drop.results.is_empty()).then_some(())
}

fn prefix_tape<'a>(
    unit: &UnitSource,
    function: &'a Function,
    printed: &str,
) -> Option<Vec<&'a crate::ssa::model::Instruction>> {
    prefix_tape_by_origin(unit, function, |span| {
        unit.sources().slice(span) == Ok(printed)
    })
}

fn prefix_tape_by_origin<'a>(
    unit: &UnitSource,
    function: &'a Function,
    exact_output: impl Fn(Span) -> bool,
) -> Option<Vec<&'a crate::ssa::model::Instruction>> {
    let sources = unit.sources();
    let prefix = unique_instruction(function, |row| {
        matches!(
            row.operation,
            Operation::Constant(ScalarConstant::Boolean(false))
        ) && sources.slice(row.origin.span()) == Ok("false")
    })?;
    let [EntityId::Value(condition)] = prefix.results.as_slice() else {
        return None;
    };
    let header = function.block(prefix.block)?;
    let TerminatorKind::Conditional {
        condition: actual,
        when_true,
        when_false,
    } = &header.terminator.as_ref()?.kind
    else {
        return None;
    };
    if actual != condition {
        return None;
    }
    let output = unique_instruction(function, |row| {
        matches!(
            row.operation,
            Operation::PrintLiteral { .. } | Operation::PrintString { .. }
        ) && exact_output(row.origin.span())
    })?;
    let tape = true_arm(function, when_true.target, prefix.block)?;
    let false_path = reached(function, when_false.target, prefix.block);
    let provider = unique_instruction(function, |row| {
        matches!(row.operation, Operation::ContainerConstruct { .. })
            && sources.slice(row.origin.span()) == Ok(r#"arrayOf("same")"#)
    })?;
    (!false_path.contains(&output.block)
        && !false_path.contains(&prefix.block)
        && false_path.contains(&provider.block)
        && tape.iter().any(|row| row.id == output.id)
        && tape.iter().all(|row| row.id != provider.id))
    .then_some(tape)
}

fn validate_prefix(unit: &UnitSource, function: &Function) -> Option<()> {
    exact_print_tape(unit, &prefix_tape(unit, function, r#"println("x")"#)?)
}

/// The broader SPEC-1563 route recognizes a real non-Char Format part. The
/// old R06 independent literal-output proof still excludes every non-Text
/// part; authenticate that distinction from the same authored/typed operand.
fn interpolation_source(unit: &UnitSource, function: &Function) -> Option<()> {
    let scope = function.origin.span();
    let scalar = expression(unit, scope, "1");
    let string = expression(unit, scope, r#""${1}""#);
    let output = expression(unit, scope, r#"println("${1}")"#);
    let typed = unit.types();
    let node = unit
        .parsed()
        .ast()
        .expressions()
        .get(string.expression())
        .ok()?;
    let Expression::String { parts } = node.payload() else {
        return None;
    };
    let call = typed.call(output)?;
    let arguments = call.source_arguments(unit.parsed())?;
    let [argument] = arguments.as_slice() else {
        return None;
    };
    let [formal] = call.arguments() else {
        return None;
    };
    let owned = unit.ownership();
    let loans = owned
        .loans()
        .iter()
        .filter(|row| row.call() == output)
        .collect::<Vec<_>>();
    let [loan] = loans.as_slice() else {
        return None;
    };
    let drops = owned
        .drops()
        .iter()
        .filter(|row| row.point() == UnitDropPoint::CallReturn(output))
        .collect::<Vec<_>>();
    let [drop] = drops.as_slice() else {
        return None;
    };
    (matches!(parts.as_slice(), [StringPart::Interpolation { expression, .. }] if *expression == scalar.expression())
        && typed.interpolation_plan(string)
            == Some(&[UnitInterpolationPart::Format {
                operand: scalar,
                target: UnitDisplayTarget::Builtin(BuiltinType::Int),
            }])
        && typed.expression_type(scalar) == typed.types().builtin(BuiltinType::Int)
        && typed.expression_type(string) == typed.types().builtin(BuiltinType::String)
        && call.expression() == output
        && matches!(call.target(), UnitCallTarget::External(_))
        && call.prints_line()
        && call.receiver().is_none()
        && formal.argument_index() == 0
        && formal.parameter_index() == 0
        && formal.mode() == ParameterMode::Borrow
        && Some(formal.parameter_type()) == typed.types().builtin(BuiltinType::String)
        && !formal.crosses_thread()
        && argument.value == string.expression()
        && loan.argument() == string
        && loan.kind() == SourceLoanKind::Shared
        && loan.target() == &UnitLoanTarget::Temporary(string)
        && loan.begin_span() == node.span()
        && loan.end_span() == unit.parsed().ast().expressions().get(output.expression()).ok()?.span()
        && drop.target() == UnitDropTarget::Temporary(string)
        && drop.value_origin() == node.span()
        && !drop.is_conditional_temporary())
    .then_some(())
}

fn validate_interpolation_prefix(unit: &UnitSource, function: &Function) -> Option<()> {
    interpolation_source(unit, function)?;
    let rows = prefix_tape(unit, function, r#"println("${1}")"#)?;
    let [
        constant,
        format,
        empty,
        append,
        drop_fragment,
        root,
        begin,
        print,
        end,
        drop_result,
    ] = rows.as_slice()
    else {
        return None;
    };
    let [EntityId::Value(scalar)] = constant.results.as_slice() else {
        return None;
    };
    let [EntityId::Value(fragment)] = format.results.as_slice() else {
        return None;
    };
    let [EntityId::Value(seed)] = empty.results.as_slice() else {
        return None;
    };
    let [EntityId::Value(result)] = append.results.as_slice() else {
        return None;
    };
    let [EntityId::Place(place)] = root.results.as_slice() else {
        return None;
    };
    let [EntityId::Loan(loan)] = begin.results.as_slice() else {
        return None;
    };
    let sources = unit.sources();
    (matches!(constant.operation, Operation::Constant(ScalarConstant::Integer(1)))
        && sources.slice(constant.origin.span()) == Ok("1")
        && matches!(format.operation, Operation::StringFromScalar { scalar: input } if input == *scalar)
        && sources.slice(format.origin.span()) == Ok("1")
        && matches!(&empty.operation, Operation::StringLiteral { bytes, .. } if bytes.is_empty())
        && sources.slice(empty.origin.span()) == Ok(r#""${1}""#)
        && matches!(append.operation, Operation::StringAppend { owner, fragment: input } if owner == *seed && input == EntityId::Value(*fragment))
        && matches!(drop_fragment.operation, Operation::Drop { owner } if owner == *fragment)
        && matches!(root.operation, Operation::RootPlace { owner } if owner == *result)
        && matches!(begin.operation, Operation::BorrowBegin { place: input, kind: LoanKind::Shared } if input == *place)
        && matches!(print.operation, Operation::PrintString { value } if value == *loan)
        && sources.slice(print.origin.span()) == Ok(r#"println("${1}")"#)
        && matches!(end.operation, Operation::BorrowEnd { loan: input } if input == *loan)
        && matches!(drop_result.operation, Operation::Drop { owner } if owner == *result)
        && [drop_fragment, print, end, drop_result].into_iter().all(|row| row.results.is_empty()))
        .then_some(())
}

fn assert_prefix_mutation(
    unit: &UnitSource,
    program: &mut Program,
    changed: Function,
    label: &str,
    validate: fn(&UnitSource, &Function) -> Option<()>,
) {
    let id = changed.id;
    let slot = program
        .module_mut(id.module())
        .unwrap()
        .function_mut(id)
        .unwrap();
    let saved = std::mem::replace(slot, changed);
    let verified = verify_program(program);
    let rejected = validate(
        unit,
        program.module(id.module()).unwrap().function(id).unwrap(),
    )
    .is_none();
    *program
        .module_mut(id.module())
        .unwrap()
        .function_mut(id)
        .unwrap() = saved;
    verified.unwrap_or_else(|error| panic!("{label} must stay ordinary SSA-valid: {error:?}"));
    assert!(rejected, "source-prefix oracle rejected {label}");
}

fn prefix_physical(unit: &UnitSource, program: &mut Program, function: &Function) {
    validate_prefix(unit, function).expect("exact unreachable true arm and false provider path");
    let sources = unit.sources();
    let mut wrong = function.clone();
    let site = unique_instruction(function, |row| {
        matches!(row.operation, Operation::PrintLiteral { .. })
            && sources.slice(row.origin.span()) == Ok(r#"println("x")"#)
            || matches!(row.operation, Operation::StringLiteral { .. })
                && sources.slice(row.origin.span()) == Ok(r#""x""#)
    })
    .expect("exact prefix literal owner or literal output");
    let changed = wrong
        .instructions
        .iter_mut()
        .find(|row| row.id == site.id)
        .unwrap();
    match &mut changed.operation {
        Operation::StringLiteral { bytes, .. } => *bytes = b"y".to_vec(),
        Operation::PrintLiteral { bytes } => *bytes = b"y\n".to_vec(),
        _ => unreachable!(),
    }
    assert_prefix_mutation(unit, program, wrong, "wrong prefix text", validate_prefix);
    let output = unique_instruction(function, |row| {
        matches!(
            row.operation,
            Operation::PrintLiteral { .. } | Operation::PrintString { .. }
        ) && sources.slice(row.origin.span()) == Ok(r#"println("x")"#)
    })
    .unwrap();
    let mut extra = function.clone();
    let block = output.block;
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
    assert_prefix_mutation(
        unit,
        program,
        extra,
        "extra true-arm output",
        validate_prefix,
    );
}

fn interpolation_physical(unit: &UnitSource, program: &mut Program, function: &Function) {
    assert!(
        interpolation_source(unit, function).is_some(),
        "actual one typed Int format and exact print temporary receipt"
    );
    let tape = prefix_tape(unit, function, r#"println("${1}")"#)
        .expect("literal false structural loop and distinct reachable provider");
    assert!(
        validate_interpolation_prefix(unit, function).is_some(),
        "exact format/cleanup tape: {tape:#?}"
    );
    let mut wrong = function.clone();
    wrong
        .instructions
        .iter_mut()
        .find(|row| row.id == tape[0].id)
        .unwrap()
        .operation = Operation::Constant(ScalarConstant::Integer(2));
    assert_prefix_mutation(
        unit,
        program,
        wrong,
        "wrong formatted scalar",
        validate_interpolation_prefix,
    );
    let block = tape[7].block;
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
    assert_prefix_mutation(
        unit,
        program,
        extra,
        "extra interpolated true-arm output",
        validate_interpolation_prefix,
    );
    projection(unit, program, function);
}

#[test]
fn nonempty_false_prefix_reports_actual_refine_and_cleanup() {
    let [(label, source), _] = originals();
    assert_eq!(label, "prefixed-projection-break");
    assert_eq!(source.matches("{}").count(), 1);
    let source = source.replace("{}", r#"{ println("x") }"#);
    assert_eq!(source.len(), 351);
    exact_prefix_refine(
        &source,
        "nonempty-false-prefix",
        |unit, program, function| {
            prefix_physical(unit, program, function);
            projection(unit, program, function);
        },
    );
}

#[test]
fn three_output_false_prefix_reports_actual_refine_and_cleanup() {
    let [(label, source), _] = originals();
    assert_eq!(label, "prefixed-projection-break");
    assert_eq!(source.matches("{}").count(), 1);
    // Exact previously observed 369-byte raw source, with its ten-byte
    // package prefix. The Project oracle pins the raw bytes independently.
    let source = source.replace("{}", r#"{ println("x"); println("y"); println("z") }"#);
    assert_eq!(source.len(), 379);
    exact_prefix_refine(&source, "three-output-false-prefix", three_outputs_physical);
}

fn exact_prefix_refine(
    source: &str,
    label: &'static str,
    physical: fn(&UnitSource, &mut Program, &Function),
) {
    for analyze in [UnitSource::analyze_rooted, UnitSource::analyze] {
        let unit = analyze("p/main.ko", source).expect("old legal source");
        unit.assert_frontend_clean();
        let decl = unit.declaration("f", SymbolKind::Function);
        let span = unit.declaration_span(decl);
        route_gate_trace::observe(&[(label, span.start(), span.end())], || {
            let (lowered, routes) = observe(|| unit.lower_entry(decl));
            let (mut program, entry) = lowered.expect("actual Refine lowering");
            verify_program(&program).expect("actual verified SSA");
            crate::llvm::render_verified_program(&program).expect("actual LLVM");
            let function = actual_function(&program, &unit, "f").clone();
            assert_eq!(function.id, entry);
            let key = (function.name.clone(), span.start(), span.end());
            let matching = routes
                .iter()
                .filter_map(|(&route, rows)| rows.contains(&key).then_some(route))
                .collect::<Vec<_>>();
            assert_eq!(matching, ["refine"], "actual source-qualified routing");
            physical(&unit, &mut program, &function);
            route_gate_trace::verify(|asset, start, end| {
                assert_eq!((asset, start, end), (label, span.start(), span.end()));
                (span, "refine")
            });
        });
    }
}

#[test]
fn nonempty_false_prefix_wider_neighbors_follow_actual_spec1563_route() {
    let [(label, original), _] = originals();
    assert_eq!(label, "prefixed-projection-break");
    assert_eq!(original.matches("{}").count(), 1);
    let source = original.replace("{}", r#"{ println("x") }"#);
    let variants = [
        (
            "true-header",
            source.replace("while (false)", "while (true)"),
        ),
        (
            "dynamic-header",
            source.replace("while (false)", "while (flag())").replace(
                "fun f(): Unit",
                "fun flag(): Boolean = false\nfun f(): Unit",
            ),
        ),
        (
            "interpolation",
            source.replace(r#"println("x")"#, r#"println("${1}")"#),
        ),
        (
            "two-outputs",
            source.replace(r#"println("x")"#, r#"println("x"); println("y")"#),
        ),
        (
            "three-outputs",
            source.replace(
                r#"println("x")"#,
                r#"println("x"); println("y"); println("z")"#,
            ),
        ),
        (
            "four-outputs",
            source.replace(
                r#"println("x")"#,
                r#"println("x"); println("y"); println("z"); println("w")"#,
            ),
        ),
        (
            "ordinary-call",
            source
                .replace(r#"println("x")"#, r#"ignored("x")"#)
                .replace(
                    "fun f(): Unit",
                    "fun ignored(borrow text: String): Unit {}\nfun f(): Unit",
                ),
        ),
    ];
    // Retain the three distinct old negative global routes. Interpolation
    // remains SPEC-1563; the exact finite four-literal neighbor now requires
    // ordinary Refine, like the two- and three-output cases.
    // Collect all real observations before the stricter physical checks.
    let mut visited = BTreeSet::new();
    let mut failures = Vec::new();
    let mut interpolation = Vec::new();
    let mut two_outputs = Vec::new();
    for (label, source) in variants {
        for (ordinal, analyze) in [UnitSource::analyze_rooted, UnitSource::analyze]
            .into_iter()
            .enumerate()
        {
            let layout = ["rooted", "memory"][ordinal];
            assert!(visited.insert((label, layout)), "duplicate R06 neighbor");
            println!("R06 neighbor={label} layout={layout} source={source:?}");
            let observed = (|| {
                let unit = analyze("p/main.ko", &source)
                    .map_err(|error| format!("frontend: {error:?}"))?;
                unit.assert_frontend_clean();
                let decl = unit.declaration("f", SymbolKind::Function);
                let span = unit.declaration_span(decl);
                let (lowered, routes) = observe(|| unit.lower_entry(decl));
                let (program, entry) =
                    lowered.map_err(|error| format!("lowering: {error:?}; observed={routes:?}"))?;
                // Keep the original product-verification order even if
                // the authored actor cannot be found or the route changes.
                // Never render invalid SSA or count a completed route alone.
                verify_program(&program)
                    .map_err(|error| format!("SSA: {error:?}; observed={routes:?}"))?;
                crate::llvm::render_verified_program(&program).map_err(|error| {
                    format!("LLVM: {error:?}; SSA verified; observed={routes:?}")
                })?;
                // Exactly the same authored function identity required by
                // actual_function(), but a failure here must not hide the
                // remaining neighbor observations.
                let [function] = program
                    .modules
                    .iter()
                    .flat_map(|module| &module.functions)
                    .filter(|function| function.origin == Origin::Source(span))
                    .collect::<Vec<_>>()[..]
                else {
                    return Err(format!(
                        "missing/ambiguous authored f {span:?}; SSA+LLVM verified; observed={routes:?}"
                    ));
                };
                let key = (function.name.clone(), span.start(), span.end());
                let matching = routes
                    .iter()
                    .filter_map(|(&route, rows)| rows.contains(&key).then_some(route))
                    .collect::<Vec<_>>();
                let identity = format!(
                    "source={span:?} name={:?} function={:?} entry={entry:?} routes={matching:?}",
                    function.name, function.id
                );
                if function.id != entry {
                    return Err(format!(
                        "entry identity mismatch; SSA+LLVM verified; {identity}"
                    ));
                }
                println!("R06 neighbor={label} layout={layout} SSA+LLVM verified; {identity}");
                let expected = if matches!(
                    label,
                    "interpolation" | "two-outputs" | "three-outputs" | "four-outputs"
                ) {
                    "refine"
                } else {
                    "compatibility"
                };
                if matching != [expected] {
                    return Err(format!(
                        "expected {expected}; SSA+LLVM verified; {identity}"
                    ));
                }
                if label == "interpolation" {
                    let function = function.clone();
                    interpolation.push((unit, program, function));
                } else if label == "two-outputs" {
                    let function = function.clone();
                    two_outputs.push((unit, program, function));
                }
                Ok(())
            })();
            if let Err(error) = observed {
                println!("R06 neighbor={label} layout={layout} nonpass: {error}");
                failures.push((label, layout, error));
            }
        }
    }
    assert_eq!(
        visited.len(),
        14,
        "all seven original neighbors in both actual layouts"
    );
    assert!(
        failures.is_empty(),
        "R06 wider neighbors require their exact classified routes and valid SSA+LLVM: {failures:#?}"
    );
    assert_eq!(interpolation.len(), 2, "both actual interpolation layouts");
    for (unit, mut program, function) in interpolation {
        interpolation_physical(&unit, &mut program, &function);
    }
    assert_eq!(two_outputs.len(), 2, "both actual two-output layouts");
    for (unit, mut program, function) in two_outputs {
        two_outputs_physical(&unit, &mut program, &function);
    }
}
