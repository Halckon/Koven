//! Exact approved nonempty false-prefix Refine route and physical cleanup.
use super::*;
use crate::ssa::model::BlockId;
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
    let sources = unit.sources();
    // A future equivalent literal-emission form must still carry the exact
    // bytes and be the entire tape; the ordinary Refine emitter uses six rows.
    if let [print] = rows {
        return (matches!(&print.operation, Operation::PrintLiteral { bytes } if bytes == b"x\n")
            && print.results.is_empty()
            && sources.slice(print.origin.span()) == Ok(r#"println("x")"#))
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
    (matches!(&literal.operation, Operation::StringLiteral { bytes, .. } if bytes == b"x")
        && sources.slice(literal.origin.span()) == Ok(r#""x""#)
        && matches!(place.operation, Operation::RootPlace { owner: actual } if actual == *owner)
        && matches!(begin.operation, Operation::BorrowBegin { place, kind: LoanKind::Shared } if place == *root)
        && matches!(print.operation, Operation::PrintString { value } if value == *loan)
        && sources.slice(print.origin.span()) == Ok(r#"println("x")"#)
        && matches!(end.operation, Operation::BorrowEnd { loan: actual } if actual == *loan)
        && matches!(drop.operation, Operation::Drop { owner: actual } if actual == *owner)
        && print.results.is_empty() && end.results.is_empty() && drop.results.is_empty()).then_some(())
}

fn validate_prefix(unit: &UnitSource, function: &Function) -> Option<()> {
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
        ) && sources.slice(row.origin.span()) == Ok(r#"println("x")"#)
    })?;
    let tape = true_arm(function, when_true.target, prefix.block)?;
    exact_print_tape(unit, &tape)?;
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
    .then_some(())
}

fn assert_prefix_mutation(
    unit: &UnitSource,
    program: &mut Program,
    changed: Function,
    label: &str,
) {
    let id = changed.id;
    let slot = program
        .module_mut(id.module())
        .unwrap()
        .function_mut(id)
        .unwrap();
    let saved = std::mem::replace(slot, changed);
    let verified = verify_program(program);
    let rejected = validate_prefix(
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
    assert_prefix_mutation(unit, program, wrong, "wrong prefix text");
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
    assert_prefix_mutation(unit, program, extra, "extra true-arm output");
}

#[test]
fn nonempty_false_prefix_reports_actual_refine_and_cleanup() {
    let [(label, source), _] = originals();
    assert_eq!(label, "prefixed-projection-break");
    assert_eq!(source.matches("{}").count(), 1);
    let source = source.replace("{}", r#"{ println("x") }"#);
    assert_eq!(source.len(), 351);
    let label = "nonempty-false-prefix";
    for analyze in [UnitSource::analyze_rooted, UnitSource::analyze] {
        let unit = analyze("p/main.ko", &source).expect("old legal source");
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
            prefix_physical(&unit, &mut program, &function);
            projection(&unit, &mut program, &function);
            route_gate_trace::verify(|asset, start, end| {
                assert_eq!((asset, start, end), (label, span.start(), span.end()));
                (span, "refine")
            });
        });
    }
}

#[test]
fn nonempty_false_prefix_wider_neighbors_stay_outside_refine() {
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
            "ordinary-call",
            source
                .replace(r#"println("x")"#, r#"ignored("x")"#)
                .replace(
                    "fun f(): Unit",
                    "fun ignored(borrow text: String): Unit {}\nfun f(): Unit",
                ),
        ),
    ];
    for (label, source) in variants {
        for analyze in [UnitSource::analyze_rooted, UnitSource::analyze] {
            let unit = analyze("p/main.ko", &source).expect("legal neighboring source");
            unit.assert_frontend_clean();
            let decl = unit.declaration("f", SymbolKind::Function);
            let span = unit.declaration_span(decl);
            let (lowered, routes) = observe(|| unit.lower_entry(decl));
            let (program, entry) = lowered.expect("legal compatibility neighbor");
            verify_program(&program).expect("verified neighbor SSA");
            crate::llvm::render_verified_program(&program).expect("verified neighbor LLVM");
            let function = actual_function(&program, &unit, "f");
            assert_eq!(function.id, entry);
            let key = (function.name.clone(), span.start(), span.end());
            let matching = routes
                .iter()
                .filter_map(|(&route, rows)| rows.contains(&key).then_some(route))
                .collect::<Vec<_>>();
            assert_eq!(matching, ["compatibility"], "wider neighbor: {label}");
        }
    }
}
