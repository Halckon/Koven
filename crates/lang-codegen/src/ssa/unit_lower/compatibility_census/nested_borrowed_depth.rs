//! RCB-06: exact historical three-level synchronous Borrow control.
//! Original diagnostic observation plus strict source-qualified route and custody regression.
use super::{SymbolKind, UnitSource, generated_routes, observe};
use crate::native_tests::boxed_enum_tests::unit_source::SourceRejectionKind;
use lang_frontend::{parser::Expression, type_checking::UnitExpressionId};

const CLI: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../lang-cli/tests/native_cli/nested_borrowed_callbacks.rs"
));

fn original_source() -> &'static str {
    let marker = "fn third_direct_callback_reborrows_the_immediate_parent_capture() {";
    assert_eq!(CLI.matches(marker).count(), 1);
    let (_, tests) = CLI.split_once(marker).unwrap();
    let text = tests
        .split(concat!("r#", "\""))
        .nth(1)
        .unwrap()
        .split_once(concat!("\"", "#"))
        .unwrap()
        .0;
    assert_eq!(text.len(), 123);
    assert!(text.contains("apply { x -> apply { y -> apply { z -> x + z } + y } }"));
    text
}

#[test]
#[ignore = "RCB06 actual three-level first gate; observation only"]
fn original_three_nested_borrowed_lambdas_observe_actual_first_gate() {
    let text = original_source();
    println!(
        "RCB06 exact original source bytes={} source={text:?}",
        text.len()
    );
    for rooted in [false, true] {
        let layout = if rooted { "rooted" } else { "memory" };
        let admitted = if rooted {
            UnitSource::analyze_rooted("nested-three.ko", text)
        } else {
            UnitSource::analyze("nested-three.ko", text)
        };
        let unit = match admitted {
            Ok(unit) => unit,
            Err(rejected) => {
                println!(
                    "RCB06 {layout} original frontend refused report={:?}",
                    rejected.report
                );
                if let SourceRejectionKind::IncompleteBasicOwnership(actual) = rejected.kind {
                    println!(
                        "RCB06 {layout} actual incomplete deferred={:?} closures={:?} captures={:?} loans={:?}",
                        actual.owned.deferred(),
                        actual.owned.closures(),
                        actual.owned.captures(),
                        actual.owned.loans()
                    );
                }
                continue;
            }
        };
        unit.assert_frontend_clean();
        let names = unit.names().names();
        let [source] = names.index().source_units() else {
            panic!("one real source Unit");
        };
        assert_eq!(source.source_id(), unit.parsed().source_id());
        let ast = unit.parsed().ast();
        let mut lambdas = ast
            .expressions()
            .iter()
            .filter_map(|(expression, node)| {
                matches!(node.payload(), Expression::Lambda { .. })
                    .then_some((UnitExpressionId::new(source.id(), expression), node.span()))
            })
            .collect::<Vec<_>>();
        lambdas.sort_by_key(|(_, span)| (span.start(), span.end()));
        assert_eq!(lambdas.len(), 3);
        for (child, span) in &lambdas {
            let parents = lambdas
                .iter()
                .filter(|(_, parent)| {
                    parent.source_id() == span.source_id()
                        && parent.start() < span.start()
                        && span.end() < parent.end()
                })
                .collect::<Vec<_>>();
            let calls = unit
                .types()
                .calls()
                .iter()
                .filter(|call| {
                    call.expression().source_unit() == source.id()
                        && ast
                            .expressions()
                            .get(call.expression().expression())
                            .is_ok_and(|row| {
                                matches!(row.payload(), Expression::Call { arguments, .. }
                            if arguments.iter().any(|arg| arg.value == child.expression()))
                            })
                })
                .collect::<Vec<_>>();
            println!(
                "RCB06 {layout} actual lambda={child:?} span={span:?} parents={parents:?} closure={:?} captures={:?} completed={} calls={calls:?}",
                unit.ownership().closure(*child),
                unit.ownership().captures_of(*child).collect::<Vec<_>>(),
                unit.ownership().call_argument_completed(*child)
            );
        }
        println!(
            "RCB06 {layout} actual source loans={:?} contracts={:?}",
            unit.ownership().loans(),
            unit.ownership().call_argument_contracts()
        );
        let main = unit.declaration("main", SymbolKind::Function);
        let (lowered, routes) = observe(|| unit.lower_entry(main));
        match lowered {
            Err(error) => {
                println!(
                    "RCB06 {layout} actual ordinary lowering refusal={error:?} partial_routes={routes:?}"
                );
            }
            Ok((program, entry)) => {
                let verified = crate::ssa::verify::verify_program(&program);
                println!(
                    "RCB06 {layout} actual ordinary SSA result={verified:?} routes={routes:?} entry={entry:?}"
                );
                if verified.is_ok() {
                    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry);
                    println!(
                        "RCB06 {layout} actual LLVM result={:?}",
                        llvm.as_ref().map(String::len)
                    );
                }
            }
        }
    }
}

use crate::ssa::model::{
    BlockId, CheckedArithmeticOperator, ClosureCaptureOperand, EntityId, Function, FunctionId,
    Instruction, LoanId, LoanKind, Operation, Origin, PlaceAccess, Program, ValueId,
};
use lang_frontend::{source::Span, type_checking::UnitCallableTarget};
use std::collections::BTreeSet;

fn one(function: &Function, predicate: impl Fn(&Instruction) -> bool) -> Option<&Instruction> {
    let mut found = function.instructions.iter().filter(|row| predicate(row));
    let row = found.next()?;
    found.next().is_none().then_some(row)
}

fn value(row: &Instruction) -> Option<ValueId> {
    let [EntityId::Value(value)] = row.results.as_slice() else {
        return None;
    };
    Some(*value)
}

fn loan(row: &Instruction) -> Option<LoanId> {
    let [EntityId::Loan(loan)] = row.results.as_slice() else {
        return None;
    };
    Some(*loan)
}

fn reachable(
    function: &Function,
    start: BlockId,
    target: BlockId,
    excluded: Option<BlockId>,
) -> bool {
    let mut pending = vec![start];
    let mut seen = BTreeSet::new();
    while let Some(id) = pending.pop() {
        if excluded == Some(id) || !seen.insert(id) {
            continue;
        }
        if id == target {
            return true;
        }
        let Some(terminator) = function
            .block(id)
            .and_then(|block| block.terminator.as_ref())
        else {
            return false;
        };
        pending.extend(terminator.kind.targets());
    }
    false
}

fn ordered(function: &Function, rows: &[&Instruction]) -> bool {
    let Some(entry) = function.entry_block() else {
        return false;
    };
    rows.windows(2).all(|pair| {
        let [before, after] = pair else {
            return false;
        };
        // Verify actual block membership and order; instruction allocation
        // order is not execution order after checked arithmetic branches.
        let position = |row: &Instruction| {
            function
                .block(row.block)?
                .instructions
                .iter()
                .position(|id| *id == row.id)
        };
        let (Some(a), Some(b)) = (position(before), position(after)) else {
            return false;
        };
        if before.block == after.block {
            a < b && reachable(function, entry, before.block, None)
        } else {
            reachable(function, entry, before.block, None)
                && reachable(function, before.block, after.block, None)
                && !reachable(function, entry, after.block, Some(before.block))
        }
    })
}

fn lends(
    function: &Function,
    formed: &Instruction,
    apply: FunctionId,
    call_span: Span,
    concrete: bool,
) -> Option<()> {
    let owner = value(formed)?;
    let root = one(function, |row| {
        row.operation == Operation::RootPlace { owner }
    })?;
    let [EntityId::Place(place)] = root.results.as_slice() else {
        return None;
    };
    let begin = one(function, |row| {
        row.operation
            == Operation::BorrowBegin {
                place: *place,
                kind: LoanKind::Shared,
            }
    })?;
    let base = loan(begin)?;
    let view = one(function, |row| {
        row.operation == Operation::CallableViewOf { source: base }
    })?;
    let view_id = loan(view)?;
    let call = one(function, |row| {
        matches!(&row.operation,
        Operation::DirectCall { callee, receiver: None, arguments }
        if *callee == apply && arguments == &[EntityId::Loan(view_id)]
            && row.origin == Origin::Source(call_span))
    })?;
    let end_view = one(function, |row| {
        row.operation == Operation::BorrowEnd { loan: view_id }
    })?;
    let end_base = one(function, |row| {
        row.operation == Operation::BorrowEnd { loan: base }
    })?;
    let prefix = [formed, root, begin, view, call, end_view, end_base];
    if !ordered(function, &prefix) || prefix.iter().any(|row| row.block != formed.block) {
        return None;
    }
    if concrete {
        let drop = one(function, |row| row.operation == Operation::Drop { owner })?;
        if !ordered(function, &[end_base, drop]) || drop.block != formed.block {
            return None;
        }
    }
    Some(())
}

fn formation(function: &Function, child: FunctionId, span: Span) -> Option<(&Instruction, LoanId)> {
    let row = one(function, |row| {
        matches!(&row.operation,
        Operation::ClosureConstruct { thunk, .. } if *thunk == child)
            && row.origin == Origin::Source(span)
    })?;
    let Operation::ClosureConstruct { captures, .. } = &row.operation else {
        return None;
    };
    let [ClosureCaptureOperand::Shared(captured)] = captures.as_slice() else {
        return None;
    };
    Some((row, *captured))
}

// A checked Add's continuing edge may carry an active loan as a new
// block-parameter entity. Accept only its exact singleton physical producer,
// not a same-typed loan or a single agreeing predecessor.
fn same_loan(function: &Function, actual: LoanId, expected: LoanId) -> bool {
    crate::ssa::refine_subset_tests::from_same_producer(
        function,
        EntityId::Loan(actual),
        EntityId::Loan(expected),
    )
}

fn follows(
    function: &Function,
    env: LoanId,
) -> Option<(LoanId, &Instruction, &Instruction, &Instruction)> {
    let field = one(function, |row| {
        matches!(row.operation, Operation::SharedFieldLoan {base, field:0}
            if same_loan(function, base, env))
    })?;
    let field_loan = loan(field)?;
    let follow = one(function, |row| {
        matches!(row.operation, Operation::SharedReferenceFollow {source}
            if same_loan(function, source, field_loan))
    })?;
    let captured = loan(follow)?;
    let end_follow = one(function, |row| {
        matches!(row.operation, Operation::BorrowEnd {loan}
            if same_loan(function, loan, captured))
    })?;
    let end_field = one(function, |row| {
        matches!(row.operation, Operation::BorrowEnd {loan}
            if same_loan(function, loan, field_loan))
    })?;
    ordered(function, &[field, follow, end_follow, end_field])
        .then_some((captured, follow, end_follow, end_field))
}

fn no_end(function: &Function, incoming: LoanId) -> bool {
    // Negative custody must reject even an ambiguous incoming phi containing
    // the forbidden loan on just one real predecessor. The positive checks
    // above still demand the independent singleton proof.
    use crate::ssa::borrow_memory_test_support::borrowed_cleanup_carrier::{
        incoming as predecessors, parameter,
    };
    let forbidden = EntityId::Loan(incoming);
    !function.instructions.iter().any(|row| {
        let Operation::BorrowEnd { loan } = row.operation else {
            return false;
        };
        let mut pending = vec![EntityId::Loan(loan)];
        let mut seen = BTreeSet::new();
        while let Some(entity) = pending.pop() {
            if entity == forbidden {
                return true;
            }
            if !seen.insert(entity) {
                continue;
            }
            if let Some((block, slot)) = parameter(function, entity)
                && Some(block) != function.entry_block()
            {
                let edges = predecessors(function, block);
                assert!(
                    !edges.is_empty(),
                    "verified transported loan has actual input"
                );
                for (_, edge) in edges {
                    let actual = edge.arguments[slot];
                    assert_eq!(
                        function.entity(entity).unwrap().ty,
                        function.entity(actual).unwrap().ty
                    );
                    pending.push(actual);
                }
            }
        }
        false
    })
}

#[derive(Clone, Copy)]
struct Authored {
    lambdas: [Span; 3],
    calls: [Span; 3],
    apply: Span,
}

fn actual_chain(
    program: &Program,
    entry: FunctionId,
    source: Authored,
) -> Option<(FunctionId, crate::ssa::model::InstructionId, LoanId)> {
    let module = program.module(entry.module())?;
    let main = module.function(entry)?;
    let source_function = |span| {
        let mut found = module
            .functions
            .iter()
            .filter(|function| function.origin == Origin::Source(span));
        let function = found.next()?;
        found.next().is_none().then_some(function)
    };
    let [outer, middle, inner] = source.lambdas.map(source_function);
    let (outer, middle, inner) = (outer?, middle?, inner?);
    let apply = source_function(source.apply)?;
    let address = one(main, |row| {
        row.operation == Operation::FunctionAddress { target: outer.id() }
            && row.origin == Origin::Source(source.lambdas[0])
    })?;
    lends(main, address, apply.id(), source.calls[0], false)?;

    let [EntityId::Loan(x)] = outer.blocks.first()?.parameters.as_slice() else {
        return None;
    };
    let (formed_middle, captured_middle) = formation(outer, middle.id(), source.lambdas[1])?;
    let reborrow_x = one(outer, |row| {
        row.operation == Operation::SharedReborrow { source: *x }
            && row.results == [EntityId::Loan(captured_middle)]
    })?;
    if !ordered(outer, &[reborrow_x, formed_middle])
        || reborrow_x.block != formed_middle.block
        || !no_end(outer, *x)
        // A concrete closure Drop releases its owned capture loan.
        || !no_end(outer, captured_middle)
    {
        return None;
    }
    lends(outer, formed_middle, apply.id(), source.calls[1], true)?;

    let [EntityId::Loan(env), EntityId::Loan(y)] = middle.blocks.first()?.parameters.as_slice()
    else {
        return None;
    };
    let (held_x, follow, end_held, end_field) = follows(middle, *env)?;
    let (formed_inner, captured_inner) = formation(middle, inner.id(), source.lambdas[2])?;
    let reborrow_held = one(middle, |row| {
        row.operation == Operation::SharedReborrow { source: held_x }
            && row.results == [EntityId::Loan(captured_inner)]
    })?;
    let inner_owner = value(formed_inner)?;
    let drop_inner = one(middle, |row| {
        row.operation == Operation::Drop { owner: inner_owner }
    })?;
    if held_x == *y
        || !ordered(
            middle,
            &[
                follow,
                reborrow_held,
                formed_inner,
                drop_inner,
                end_held,
                end_field,
            ],
        )
        || [follow, reborrow_held, drop_inner]
            .iter()
            .any(|row| row.block != formed_inner.block)
        || !no_end(middle, *env)
        || !no_end(middle, *y)
        || !no_end(middle, captured_inner)
    {
        return None;
    }
    lends(middle, formed_inner, apply.id(), source.calls[2], true)?;
    let [EntityId::Loan(inner_env), EntityId::Loan(z)] =
        inner.blocks.first()?.parameters.as_slice()
    else {
        return None;
    };
    let (inner_x, _, _, _) = follows(inner, *inner_env)?;
    if inner_x == *z || !no_end(inner, *inner_env) || !no_end(inner, *z) {
        return None;
    }
    let exact_read = |function: &Function, input| {
        one(function, |row| {
            matches!(row.operation, Operation::Read {source: PlaceAccess::Loan(actual)}
                if same_loan(function, actual, input))
        })
        .and_then(value)
    };
    let left = exact_read(inner, inner_x)?;
    let right = exact_read(inner, *z)?;
    one(inner, |row| {
        row.operation
            == Operation::CheckedArithmetic {
                operator: CheckedArithmeticOperator::Add,
                left,
                right,
            }
    })?;
    exact_read(middle, *y)?;
    Some((middle.id(), reborrow_held.id, *y))
}

#[test]
fn third_direct_borrow_lambda_reborrows_exact_immediate_capture_and_retires_children() {
    let text = original_source();
    for rooted in [false, true] {
        let unit = if rooted {
            UnitSource::analyze_rooted("nested-three.ko", text)
        } else {
            UnitSource::analyze("nested-three.ko", text)
        }
        .unwrap();
        unit.assert_frontend_clean();
        let source = unit.names().names().index().source_units()[0].id();
        let ast = unit.parsed().ast();
        let mut lambdas = ast
            .expressions()
            .iter()
            .filter_map(|(id, node)| {
                matches!(node.payload(), Expression::Lambda { .. }).then_some((id, node.span()))
            })
            .collect::<Vec<_>>();
        lambdas.sort_by_key(|(_, span)| span.start());
        let [a, b, c] = lambdas.as_slice() else {
            panic!("three actual authored lambda literals");
        };
        let target = unit.declaration("apply", SymbolKind::Function);
        let declared = &unit.names().names().index().declarations()[target.index()];
        let apply_span = ast.items().get(declared.root()).unwrap().span();
        let calls = [a, b, c].map(|(id, _)| {
            let found = unit
                .types()
                .calls()
                .iter()
                .filter_map(|call| {
                    let span = ast.expressions().get(call.expression().expression()).ok()?;
                    (call.expression().source_unit() == source
                        && call.target()
                            == lang_frontend::type_checking::UnitCallTarget::Declaration(target)
                        && matches!(span.payload(), Expression::Call { arguments, .. }
                        if matches!(arguments.as_slice(), [arg] if arg.value == *id)))
                    .then_some(span.span())
                })
                .collect::<Vec<_>>();
            let [span] = found.as_slice() else {
                panic!("one actual call for each authored child");
            };
            *span
        });
        let authored = Authored {
            lambdas: [a.1, b.1, c.1],
            calls,
            apply: apply_span,
        };
        let main = unit.declaration("main", SymbolKind::Function);
        let main_root = unit.names().names().index().declarations()[main.index()].root();
        let main_span = ast.items().get(main_root).unwrap().span();
        let ((lowered, routes), generated) =
            generated_routes::observe(|| observe(|| unit.lower_entry(main)));
        let (mut program, entry) = lowered.expect("three exact synchronous Borrow layers");
        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        // Authenticate each actual completion against one retained function
        // and its full source identity, not a generated naming convention.
        let module = program.module(entry.module()).unwrap();
        let ordinary = [main_span, apply_span].map(|span| {
            let found = module
                .functions
                .iter()
                .filter(|function| function.origin == Origin::Source(span))
                .collect::<Vec<_>>();
            let [function] = found.as_slice() else {
                panic!("one actual ordinary source identity");
            };
            *function
        });
        assert_eq!(ordinary[0].id(), entry);
        assert_eq!(
            ordinary[0].origin.span().source_id(),
            unit.parsed().source_id()
        );
        let expected = ordinary
            .iter()
            .map(|function| {
                let span = function.origin.span();
                (function.name.clone(), span.start(), span.end())
            })
            .collect::<BTreeSet<_>>();
        assert_eq!(expected.len(), 2);
        assert_eq!(
            routes.len(),
            1,
            "no Compatibility or other ordinary route: {routes:?}"
        );
        assert_eq!(routes.get("refine"), Some(&expected));
        let mut ids = ordinary
            .iter()
            .map(|function| function.id())
            .collect::<BTreeSet<_>>();
        assert_eq!(generated.len(), 3);
        let source_token = generated[0].source_token;
        for ((expression, span), authored_span) in [a, b, c].into_iter().zip(authored.lambdas) {
            assert_eq!(*span, authored_span);
            let lambda = UnitExpressionId::new(source, *expression);
            let events = generated
                .iter()
                .filter(|event| event.source_evidence.lambda == Some((lambda, *span)))
                .collect::<Vec<_>>();
            let [event] = events.as_slice() else {
                panic!("one actual PlannedThunk for the exact source lambda");
            };
            assert_eq!(event.kind, generated_routes::Kind::PlannedThunk);
            assert_eq!(event.source_unit, source);
            assert_eq!(event.source_token, source_token);
            assert_eq!(event.origin, Origin::Source(*span));
            assert_eq!(event.lowering_span, *span);
            assert_eq!(
                event.source_evidence.owner,
                UnitCallableTarget::Declaration(main)
            );
            assert_eq!(event.source_evidence.owner_root, main_root);
            assert_eq!(event.source_evidence.owner_item, main_root);
            assert_eq!(event.source_evidence.owner_span, main_span);
            let function = module
                .function(event.id)
                .expect("actual emitted generated function");
            assert_eq!(function.origin, event.origin);
            assert_eq!(function.name, event.name);
            assert!(ids.insert(function.id()), "unique actual route identity");
        }
        let actual = program
            .modules
            .iter()
            .flat_map(|module| module.functions.iter().map(|function| function.id()))
            .collect::<BTreeSet<_>>();
        assert_eq!(ids.len(), 5);
        assert_eq!(
            ids, actual,
            "every actual retained function has a source-qualified Refine completion"
        );
        println!(
            "RCB06 actual strict layout rooted={rooted} routes={routes:?} planned-thunks={generated:?} total-refine={}",
            ids.len()
        );
        let (middle, reborrow, y) = actual_chain(&program, entry, authored).unwrap_or_else(|| {
            for function in &module.functions {
                eprintln!(
                    "RCB06 exact physical chain failed: {} {:?}\nblocks={:#?}\ninstructions={:#?}",
                    function.name, function.origin, function.blocks, function.instructions
                );
            }
            panic!("exact physical chain")
        });
        // Same-typed middle formal is not the outer invocation's captured identity.
        let function = program
            .module_mut(middle.module())
            .unwrap()
            .function_mut(middle)
            .unwrap();
        let row = function
            .instructions
            .iter_mut()
            .find(|row| row.id == reborrow)
            .unwrap();
        row.operation = Operation::SharedReborrow { source: y };
        crate::ssa::verify::verify_program(&program)
            .expect("same-typed wrong capture remains structurally well formed");
        assert!(actual_chain(&program, entry, authored).is_none());
    }
}
