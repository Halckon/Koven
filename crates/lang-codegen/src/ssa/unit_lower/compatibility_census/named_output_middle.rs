//! Original named short Borrow/Move neighbors on the current ordinary Unit.
use super::{SymbolKind, UnitSource, observe};
use crate::ssa::model::{
    EntityId, Function, Instruction, LoanKind, Operation, Origin, TerminatorKind,
};
use lang_frontend::{
    name_resolution::UnitReferenceTarget,
    ownership_checking::{LoanKind as SourceLoanKind, UnitLoanTarget, UnitValueDeliveryKind},
    parser::Expression,
    type_checking::{BuiltinType, CallableResultSource, UnitCallTarget, UnitExpressionId},
};

fn original() -> &'static str {
    include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/src/ssa/refine_subset_tests/named_class_borrow.rs"
    ))
    .split_once(
        "fn ordinary_named_class_short_borrow_then_move_preserves_the_same_actual_owner() {",
    )
    .unwrap()
    .1
    .split_once("let source = r#\"")
    .unwrap()
    .1
    .split_once("\"#;")
    .unwrap()
    .0
}

fn one<'a>(
    ops: &[&'a Instruction],
    matches: impl Fn(&Operation) -> bool,
) -> (usize, &'a Instruction) {
    let [(at, row)] = ops
        .iter()
        .copied()
        .enumerate()
        .filter(|(_, row)| matches(&row.operation))
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual operation: {ops:?}");
    };
    (at, row)
}

pub(super) fn operations(function: &Function) -> Vec<&Instruction> {
    let [block] = function.blocks.as_slice() else {
        panic!("actual straight-line body");
    };
    block
        .instructions
        .iter()
        .map(|id| function.instruction(*id).unwrap())
        .collect()
}

// Exact ordinary nullary Unit helpers must have no other operations or
// branching; an empty successful Return is part of the actual physical proof.
pub(super) fn standalone_operations(function: &Function) -> Vec<&Instruction> {
    let ops = operations(function);
    let block = &function.blocks[0];
    assert!(block.parameters.is_empty());
    assert!(
        matches!(&block.terminator.as_ref().unwrap().kind, TerminatorKind::Return { values } if values.is_empty()),
        "actual straight-line Unit Return"
    );
    ops
}

pub(super) fn standalone_print(unit: &UnitSource, function: &Function) {
    let ops = standalone_operations(function);
    assert_eq!(
        ops.len(),
        6,
        "exact literal/root/Shared/print/end/drop sequence"
    );
    assert_eq!(print_interval(unit, &ops), (0, 5));
}

// The actual print must observe this literal's own Shared loan, not another
// String of the same type or merely an instruction with the authored span.
pub(super) fn print_interval(unit: &UnitSource, ops: &[&Instruction]) -> (usize, usize) {
    let (literal_at, literal) = one(ops, |op| matches!(op, Operation::StringLiteral { .. }));
    assert!(
        matches!(&literal.operation, Operation::StringLiteral { bytes, .. } if bytes.as_slice() == b"between")
    );
    let [EntityId::Value(owner)] = literal.results.as_slice() else {
        panic!("literal owner");
    };
    let (root_at, root) = one(ops, |op| *op == Operation::RootPlace { owner: *owner });
    let [EntityId::Place(place)] = root.results.as_slice() else {
        panic!("literal place");
    };
    let (begin_at, begin) = one(ops, |op| {
        *op == Operation::BorrowBegin {
            place: *place,
            kind: LoanKind::Shared,
        }
    });
    let [EntityId::Loan(loan)] = begin.results.as_slice() else {
        panic!("literal loan");
    };
    let (print_at, print) = one(ops, |op| matches!(op, Operation::PrintString { .. }));
    assert_eq!(print.operation, Operation::PrintString { value: *loan });
    assert_eq!(
        unit.sources().slice(print.origin.span()),
        Ok(r#"println("between")"#)
    );
    let (end_at, _) = one(ops, |op| *op == Operation::BorrowEnd { loan: *loan });
    let (drop_at, _) = one(ops, |op| *op == Operation::Drop { owner: *owner });
    assert!(
        literal_at < root_at
            && root_at < begin_at
            && begin_at < print_at
            && print_at < end_at
            && end_at < drop_at
    );
    (literal_at, drop_at)
}

#[test]
#[ignore = "observe actual ordinary route and verify original effect/owner ordering; not native"]
fn original_named_literal_and_nullary_middle_routes() {
    let original = original();
    assert_eq!(original.matches("inspect(n); sink(n)").count(), 1);
    let literal = original.replace(
        "inspect(n); sink(n)",
        r#"inspect(n); println("between"); sink(n)"#,
    );
    let effectful = format!(
        "fun checkpoint(): Unit {{ println(\"between\") }}\n{}",
        original.replace("inspect(n); sink(n)", "inspect(n); checkpoint(); sink(n)")
    );
    assert_ne!(literal, original);
    assert_ne!(effectful, original);
    let negative = effectful.replace(
        "inspect(n); checkpoint(); sink(n)",
        "sink(n); checkpoint(); inspect(n)",
    );
    assert_ne!(negative, effectful);
    let mut verified = 0;
    for (label, source, nullary) in [
        ("literal", literal.as_str(), false),
        ("nullary", effectful.as_str(), true),
    ] {
        for rooted in [false, true] {
            let analyze = |text| {
                if rooted {
                    UnitSource::analyze_rooted("named-output-middle.ko", text)
                } else {
                    UnitSource::analyze("named-output-middle.ko", text)
                }
            };
            let unit = analyze(source).expect("original named control remains frontend-legal");
            unit.assert_frontend_clean();
            assert_eq!(
                unit.sources().source_text(unit.parsed().source_id()),
                Ok(source)
            );
            let declaration = |name| unit.declaration(name, SymbolKind::Function);
            let f = declaration("f");
            let f_span = unit.declaration_span(f);
            let source_unit = unit.names().names().index().declarations()[f.index()].source_unit();
            let expressions = unit.parsed().ast().expressions();
            let exact = |text| {
                let [id] = expressions
                    .iter()
                    .filter_map(|(id, node)| {
                        let span = node.span();
                        (span.source_id() == f_span.source_id()
                            && f_span.start() <= span.start()
                            && span.end() <= f_span.end()
                            && unit.sources().slice(span) == Ok(text))
                        .then_some(id)
                    })
                    .collect::<Vec<_>>()[..]
                else {
                    panic!("one authored f expression: {text}");
                };
                UnitExpressionId::new(source_unit, id)
            };
            let inspect = exact("inspect(n)");
            let sink = exact("sink(n)");
            let argument = |call: UnitExpressionId| {
                let Expression::Call { arguments, .. } =
                    expressions.get(call.expression()).unwrap().payload()
                else {
                    panic!("actual call");
                };
                let [argument] = arguments.as_slice() else {
                    panic!("actual sole argument");
                };
                UnitExpressionId::new(source_unit, argument.value)
            };
            let reference = |argument: UnitExpressionId| {
                let span = expressions.get(argument.expression()).unwrap().span();
                let [row] = unit.names().names().references_at(source_unit, span) else {
                    panic!("one actual argument reference");
                };
                let UnitReferenceTarget::Symbol(symbol) = row.target() else {
                    panic!("actual named owner");
                };
                *symbol
            };
            let (observed, moved) = (argument(inspect), argument(sink));
            let owner = reference(observed);
            assert_eq!(reference(moved), owner);
            let typed = unit.types();
            let owned = unit.ownership();
            assert_eq!(
                typed.call(inspect).unwrap().target(),
                UnitCallTarget::Declaration(declaration("inspect"))
            );
            assert_eq!(
                typed.call(sink).unwrap().target(),
                UnitCallTarget::Declaration(declaration("sink"))
            );
            let [loan] = owned
                .loans()
                .iter()
                .filter(|row| row.call() == inspect && row.argument() == observed)
                .collect::<Vec<_>>()[..]
            else {
                panic!("one source Short Borrow");
            };
            assert_eq!(loan.kind(), SourceLoanKind::Shared);
            assert!(
                matches!(loan.target(), UnitLoanTarget::Place(place) if place.is_root() && place.root() == owner)
            );
            assert_eq!(
                owned
                    .direct_call_loan_ends()
                    .iter()
                    .filter(|row| row.loan() == loan)
                    .count(),
                1
            );
            let [delivery] = owned
                .value_deliveries()
                .iter()
                .filter(|row| row.call() == sink && row.argument() == moved)
                .collect::<Vec<_>>()[..]
            else {
                panic!("one source Move");
            };
            assert_eq!(delivery.kind(), UnitValueDeliveryKind::Move);
            assert!(
                delivery
                    .place()
                    .is_some_and(|place| place.is_root() && place.root() == owner)
            );
            let middle = exact(if nullary {
                "checkpoint()"
            } else {
                r#"println("between")"#
            });
            let call = typed.call(middle).unwrap();
            assert_eq!(typed.expression_falls_through(middle), Some(true));
            assert_eq!(owned.call_may_dispatch(middle), Some(true));
            if nullary {
                assert_eq!(
                    call.target(),
                    UnitCallTarget::Declaration(declaration("checkpoint"))
                );
                assert!(
                    call.arguments().is_empty()
                        && call.instance().type_arguments().is_empty()
                        && call.receiver().is_none()
                        && !call.aborts()
                );
                assert_eq!(call.result_source(), CallableResultSource::Owned);
                assert_eq!(
                    Some(call.return_type()),
                    typed.types().builtin(BuiltinType::Unit)
                );
                assert!(owned.loans().iter().all(|row| row.call() != middle));
            } else {
                assert!(call.prints_line());
                let literal = argument(middle);
                assert_eq!(
                    unit.sources()
                        .slice(expressions.get(literal.expression()).unwrap().span()),
                    Ok(r#""between""#)
                );
                assert!(owned.call_argument_completed(literal));
                let [temporary] = owned
                    .loans()
                    .iter()
                    .filter(|loan| loan.call() == middle)
                    .collect::<Vec<_>>()[..]
                else {
                    panic!("one exact literal argument loan");
                };
                assert_eq!(temporary.argument(), literal);
                assert_eq!(temporary.kind(), SourceLoanKind::Shared);
                assert_eq!(temporary.target(), &UnitLoanTarget::Temporary(literal));
            }

            if nullary {
                let Err(refused) = analyze(&negative) else {
                    panic!("moved owner cannot be read again");
                };
                assert!(
                    refused
                        .report
                        .diagnostics
                        .iter()
                        .any(|(_, diagnostic)| diagnostic.code().to_string() == "L0131"),
                    "{:?}",
                    refused.report
                );
            }

            let (program, entry, route) = crate::ssa::refine::route_gate_trace::observe_refine(
                &[("named-output-middle.ko", f_span.start(), f_span.end())],
                || {
                    let (lowered, completed) = observe(|| unit.lower_entry(declaration("main")));
                    let (program, entry) = lowered.unwrap_or_else(|error| {
                        panic!(
                            "named-output {label} rooted={rooted} actual-rejection={error:?} partial={completed:?}"
                        )
                    });
                    crate::ssa::verify::verify_program(&program).unwrap();
                    crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
                    let module = program.module(entry.module()).unwrap();
                    let [function] = module
                        .functions
                        .iter()
                        .filter(|f| f.origin == Origin::Source(f_span))
                        .collect::<Vec<_>>()[..]
                    else {
                        panic!("one actual authored f");
                    };
                    let key = (function.name.clone(), f_span.start(), f_span.end());
                    let records = completed
                        .iter()
                        .filter_map(|(&route, entries)| entries.contains(&key).then_some(route))
                        .collect::<Vec<_>>();
                    let [route] = records.as_slice() else {
                        panic!("one actual completed route: {completed:?}");
                    };
                    crate::ssa::refine::route_gate_trace::verify(|path, start, end| {
                        assert_eq!(
                            (path, start, end),
                            ("named-output-middle.ko", f_span.start(), f_span.end())
                        );
                        (f_span, *route)
                    });
                    (program, entry, *route)
                },
            );
            let module = program.module(entry.module()).unwrap();
            let emitted = |name| {
                let origin = Origin::Source(unit.declaration_span(declaration(name)));
                let [function] = module
                    .functions
                    .iter()
                    .filter(|f| f.origin == origin)
                    .collect::<Vec<_>>()[..]
                else {
                    panic!("one actual authored function {name}");
                };
                function
            };
            let f = emitted("f");
            println!(
                "named-output {label} rooted={rooted} actual-route={route} f={:?}",
                f.id()
            );

            let [EntityId::Value(owner)] = f.blocks[0].parameters.as_slice() else {
                panic!("real owner parameter");
            };
            let ops = operations(f);
            let (root_at, root) = one(&ops, |op| *op == Operation::RootPlace { owner: *owner });
            let [EntityId::Place(place)] = root.results.as_slice() else {
                panic!("actual same owner place");
            };
            let (begin_at, begin) = one(&ops, |op| {
                *op == Operation::BorrowBegin {
                    place: *place,
                    kind: LoanKind::Shared,
                }
            });
            let [loan @ EntityId::Loan(loan_id)] = begin.results.as_slice() else {
                panic!("one actual Shared loan");
            };
            let (inspect_at, inspect_call) = one(
                &ops,
                |op| matches!(op, Operation::DirectCall { callee, receiver: None, arguments } if *callee == emitted("inspect").id() && arguments.as_slice()==[*loan]),
            );
            let (end_at, _) = one(&ops, |op| *op == Operation::BorrowEnd { loan: *loan_id });
            let (sink_at, sink_call) = one(
                &ops,
                |op| matches!(op, Operation::DirectCall { callee, receiver: None, arguments } if *callee == emitted("sink").id() && arguments.as_slice()==[EntityId::Value(*owner)]),
            );
            let (middle_first, middle_last) = if nullary {
                let checkpoint = emitted("checkpoint");
                let (at, call) = one(
                    &ops,
                    |op| matches!(op, Operation::DirectCall { callee, receiver: None, arguments } if *callee == checkpoint.id() && arguments.is_empty()),
                );
                assert_eq!(unit.sources().slice(call.origin.span()), Ok("checkpoint()"));
                assert!(call.results.is_empty());
                standalone_print(&unit, checkpoint);
                (at, at)
            } else {
                print_interval(&unit, &ops)
            };
            assert!(
                root_at < begin_at
                    && begin_at < inspect_at
                    && inspect_at < end_at
                    && end_at < middle_first
                    && middle_last < sink_at
            );
            assert_eq!(
                unit.sources().slice(inspect_call.origin.span()),
                Ok("inspect(n)")
            );
            assert_eq!(unit.sources().slice(sink_call.origin.span()), Ok("sink(n)"));
            assert_eq!(
                ops.iter()
                    .filter(|row| matches!(row.operation, Operation::DirectCall { .. }))
                    .count(),
                if nullary { 3 } else { 2 }
            );
            assert!(!ops.iter().any(|row| matches!(row.operation, Operation::Drop { owner: dropped } if dropped == *owner)));
            let sink = emitted("sink");
            let [EntityId::Value(received)] = sink.blocks[0].parameters.as_slice() else {
                panic!("actual delivered owner");
            };
            let sink_ops = operations(sink);
            let [drop] = sink_ops.as_slice() else {
                panic!("one owning retirement");
            };
            assert_eq!(drop.operation, Operation::Drop { owner: *received });

            verified += 1;
        }
    }
    assert_eq!(verified, 4);
}
