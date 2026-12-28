//! Preserve the old native method-receiver exit oracle on its *separate*
//! ordinary `legacy` entry, rather than counting the existing default main.
use super::{SymbolKind, UnitSource, observe};
use crate::ssa::{
    map_provider_exits_pipeline_tests::OrdinaryGraph as Graph,
    model::{
        EntityId, EntityType, Function, Instruction, LoanKind, Operation, Origin, ScalarConstant,
        SsaTypeKind, Terminator, TerminatorKind,
    },
    verify::verify_program,
};
use lang_frontend::{
    ownership_checking::{LoanKind as SourceLoanKind, UnitDropPoint, UnitLoanTarget},
    parser::Expression,
    source::Span,
    type_checking::{
        BuiltinType, Copyability, ParameterMode, UnitCallTarget, UnitCallableTarget,
        UnitExpressionId,
    },
};

fn original() -> &'static str {
    include_str!("../../../native_return_control_tests.rs")
        .split_once("fn method_receiver_exit_precedes_callback_argument_evaluation()")
        .unwrap()
        .1
        .split_once("let source = r#\"")
        .unwrap()
        .1
        .split_once("\"#;")
        .unwrap()
        .0
}

fn unique<'a>(
    ops: &[&'a Instruction],
    predicate: impl Fn(&Instruction) -> bool,
) -> (usize, &'a Instruction) {
    let [row] = ops
        .iter()
        .copied()
        .enumerate()
        .filter(|(_, row)| predicate(row))
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual operation among {ops:?}");
    };
    row
}

// The original worker/prefix have no conditional path. Follow their actual
// straight-line CFG instead of inferring order from instruction allocation.
fn linear(function: &Function) -> (Vec<&Instruction>, &Terminator) {
    let mut current = function.entry_block().unwrap();
    let mut seen = std::collections::BTreeSet::new();
    let mut operations = Vec::new();
    loop {
        assert!(
            seen.insert(current),
            "no loop in the authored straight-line body"
        );
        let block = function.block(current).unwrap();
        operations.extend(
            block
                .instructions
                .iter()
                .map(|id| function.instruction(*id).unwrap()),
        );
        let term = block.terminator.as_ref().unwrap();
        match &term.kind {
            TerminatorKind::Branch(edge) => current = edge.target,
            TerminatorKind::Return { .. } => return (operations, term),
            other => panic!("unexpected effect/control in original straight-line body: {other:?}"),
        }
    }
}

fn returned_constant(
    function: &Function,
    ops: &[&Instruction],
    term: &Terminator,
    literal: Span,
    number: i128,
) -> usize {
    let (at, constant) = unique(ops, |row| {
        row.origin == Origin::Source(literal)
            && matches!(row.operation, Operation::Constant(ScalarConstant::Integer(value)) if value == number)
    });
    let [entity @ EntityId::Value(_)] = constant.results.as_slice() else {
        panic!("one real scalar producer");
    };
    let TerminatorKind::Return { values } = &term.kind else {
        unreachable!()
    };
    let [returned] = values.as_slice() else {
        panic!("one actual returned scalar")
    };
    Graph::new(function)
        .unwrap()
        .anchored(EntityId::Value(*returned), &[*entity])
        .unwrap();
    at
}

#[test]
fn original_method_receiver_exit_selects_legacy_entry_and_only_evaluates_prefix() {
    let source = original();
    let mut failures = Vec::new();
    for rooted in [false, true] {
        let unit = if rooted {
            UnitSource::analyze_rooted("method-receiver-exit.ko", source)
        } else {
            UnitSource::analyze("method-receiver-exit.ko", source)
        }
        .expect("original legal Unit source");
        unit.assert_frontend_clean();
        let declaration = |name| unit.declaration(name, SymbolKind::Function);
        let (driver, worker, prefix, make, argument) = (
            declaration("legacy"),
            declaration("legacyChoose"),
            declaration("receiverPrefix"),
            declaration("make"),
            declaration("argument"),
        );
        let worker_span = unit.declaration_span(worker);
        let prefix_span = unit.declaration_span(prefix);
        let driver_span = unit.declaration_span(driver);
        assert_eq!(
            unit.sources().source_text(worker_span.source_id()),
            Ok(source)
        );
        let source_unit = unit.names().names().index().declarations()[worker.index()].source_unit();
        let ast = unit.parsed().ast();
        let exact = |scope: Span, text: &str| {
            let [(id, span)] = ast
                .expressions()
                .iter()
                .filter_map(|(id, row)| {
                    let span = row.span();
                    (span.source_id() == scope.source_id()
                        && span.start() >= scope.start()
                        && span.end() <= scope.end()
                        && unit.sources().slice(span) == Ok(text))
                    .then_some((id, span))
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one exact authored {text} in {scope:?}")
            };
            (UnitExpressionId::new(source_unit, id), span)
        };
        let (outer, _) = exact(
            worker_span,
            "make(receiverPrefix(), return 7).ack(argument())",
        );
        let (receiver, _) = exact(worker_span, "make(receiverPrefix(), return 7)");
        let (before, before_span) = exact(worker_span, "receiverPrefix()");
        let (jump, jump_span) = exact(worker_span, "return 7");
        let (literal, literal_span) = exact(worker_span, "7");
        let (skipped, _) = exact(worker_span, "argument()");
        let (_, prefix_literal) = exact(prefix_span, "1");
        let (_, prefix_jump) = exact(prefix_span, "return 1");
        let (_, prefix_text) = exact(prefix_span, "\"receiver prefix\"");
        let (_, prefix_print) = exact(prefix_span, "println(\"receiver prefix\")");
        let (_, driver_call) = exact(driver_span, "legacyChoose()");
        let Expression::Call {
            callee, arguments, ..
        } = ast.expressions().get(outer.expression()).unwrap().payload()
        else {
            panic!("authored member call");
        };
        let [arg] = arguments.as_slice() else {
            panic!("one skipped member argument")
        };
        assert_eq!(arg.value, skipped.expression());
        let Expression::Member {
            receiver: actual,
            name_span,
            safe: false,
            ..
        } = ast.expressions().get(*callee).unwrap().payload()
        else {
            panic!("authored ordinary receiver");
        };
        assert_eq!(*actual, receiver.expression());
        assert_eq!(unit.sources().slice(*name_span), Ok("ack"));
        let Expression::Call { arguments, .. } = ast
            .expressions()
            .get(receiver.expression())
            .unwrap()
            .payload()
        else {
            panic!("actual receiver creation call")
        };
        let [first, second] = arguments.as_slice() else {
            panic!("exact receiver argument order")
        };
        assert_eq!(
            (first.value, second.value),
            (before.expression(), jump.expression())
        );
        let Expression::Return {
            value: Some(value), ..
        } = ast.expressions().get(jump.expression()).unwrap().payload()
        else {
            panic!("authored early return")
        };
        assert_eq!(*value, literal.expression());
        let typed = unit.types();
        let owned = unit.ownership();
        let int = typed.types().builtin(BuiltinType::Int).unwrap();
        let prefix_call = typed.call(before).unwrap();
        assert_eq!(prefix_call.target(), UnitCallTarget::Declaration(prefix));
        assert_eq!(prefix_call.return_type(), int);
        assert_eq!(typed.expression_type(before), Some(int));
        assert_eq!(typed.copyability(int), Copyability::Copyable);
        let make_signature = typed
            .signatures()
            .declaration(make)
            .unwrap()
            .callable()
            .unwrap();
        let [formal, _] = make_signature.parameters() else {
            panic!("actual make receiver producer formals")
        };
        assert_eq!(formal.name(), Some("first"));
        assert_eq!(formal.mode(), ParameterMode::Borrow);
        assert_eq!(formal.ty(), int);
        assert!(first.named_prefix.is_none() && first.mode_marker.is_none());
        if let Some(desc) = typed.call(receiver) {
            let [mapping] = desc
                .arguments()
                .iter()
                .filter(|row| row.argument_index() == 0)
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual mapped first receiver operand")
            };
            assert_eq!(
                (
                    mapping.parameter_index(),
                    mapping.mode(),
                    mapping.parameter_type()
                ),
                (0, ParameterMode::Borrow, int)
            );
            assert!(!mapping.crosses_thread());
        }
        // Only authenticate a published FE loan. Diverging evaluation need
        // not publish a normally dispatched call's entire receipt; the
        // actual physical begin/end below remains mandatory.
        let rows = owned
            .loans()
            .iter()
            .filter(|row| row.argument() == before)
            .collect::<Vec<_>>();
        match rows.as_slice() {
            [] => println!(
                "receiver-prefix-exit rooted={rooted} no published loan for exiting receiver prefix"
            ),
            [loan] => {
                assert_eq!(loan.call(), receiver);
                assert_eq!(loan.target(), &UnitLoanTarget::Temporary(before));
                assert_eq!(loan.kind(), SourceLoanKind::Shared);
                assert_eq!(loan.begin_span(), before_span);
            }
            _ => panic!("ambiguous source receiver prefix loan: {rows:?}"),
        }
        assert!(
            !owned
                .direct_call_loan_ends()
                .iter()
                .any(|end| end.loan().argument() == before
                    && end.point() == UnitDropPoint::CallReturn(receiver)),
            "an exiting receiver must not acquire a normal-call end receipt"
        );
        assert_eq!(typed.expression_falls_through(before), Some(true));
        assert_eq!(typed.expression_falls_through(jump), Some(false));
        assert_eq!(typed.expression_falls_through(receiver), Some(false));
        assert_eq!(typed.expression_falls_through(outer), Some(false));
        assert!(owned.call_site_was_entered(before));
        assert_eq!(owned.call_may_dispatch(before), Some(true));
        assert!(owned.call_argument_completed(before));
        assert!(!owned.call_argument_completed(jump));
        assert!(!owned.call_site_was_entered(skipped));
        for (call, target) in [(receiver, make), (skipped, argument)] {
            assert_ne!(owned.call_may_dispatch(call), Some(true));
            if let Some(desc) = typed.call(call) {
                assert_eq!(desc.target(), UnitCallTarget::Declaration(target));
            }
        }
        assert_ne!(owned.call_may_dispatch(outer), Some(true));
        if let Some(desc) = typed.call(outer) {
            let worker_class = unit.declaration("Worker", SymbolKind::Classifier);
            let [member] = typed
                .signatures()
                .declaration(worker_class)
                .unwrap()
                .nominal()
                .unwrap()
                .members()
                .iter()
                .filter(|member| member.name() == "ack")
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual ack member")
            };
            let expected = match member.target() {
                UnitCallableTarget::Declaration(id) => UnitCallTarget::Declaration(id),
                UnitCallableTarget::Symbol(id) => UnitCallTarget::Symbol(id),
            };
            assert_eq!(desc.target(), expected);
        }
        println!(
            "receiver-prefix-exit rooted={rooted} actual FE outer={outer:?} receiver={receiver:?} prefix={before:?} return={jump:?} skipped={skipped:?}; dispatch outer={:?} receiver={:?} skipped={:?}",
            owned.call_may_dispatch(outer),
            owned.call_may_dispatch(receiver),
            owned.call_may_dispatch(skipped)
        );
        let (lowered, routes) = observe(|| unit.lower_entry(driver));
        let (program, entry) = match lowered {
            Ok(result) => result,
            Err(error) => {
                println!(
                    "receiver-prefix-exit rooted={rooted} actual reject={error:?} partial={routes:?}"
                );
                failures.push(format!("rooted={rooted}: {error:?}"));
                continue;
            }
        };
        verify_program(&program).unwrap();
        crate::llvm::render_verified_program(&program).unwrap();
        let module = program.module(entry.module()).unwrap();
        let emitted = |span| {
            let [function] = module
                .functions
                .iter()
                .filter(|f| f.origin == Origin::Source(span))
                .collect::<Vec<_>>()[..]
            else {
                panic!("one real emitted source function {span:?}")
            };
            function
        };
        let (driver, worker, prefix) = (
            emitted(driver_span),
            emitted(worker_span),
            emitted(prefix_span),
        );
        assert_eq!(driver.id, entry, "actual selected legacy entry, not main");
        for function in [driver, worker, prefix] {
            let s = function.origin.span();
            let key = (function.name.clone(), s.start(), s.end());
            let actual = routes
                .iter()
                .filter_map(|(&route, items)| items.contains(&key).then_some(route))
                .collect::<Vec<_>>();
            println!(
                "receiver-prefix-exit rooted={rooted} source={s:?} function={:?} actual route={actual:?}",
                function.id
            );
            if actual != ["refine"] {
                failures.push(format!("rooted={rooted} {key:?}: {actual:?}"));
            }
        }
        let driver_ops = driver.instructions.iter().collect::<Vec<_>>();
        let (_, call) = unique(
            &driver_ops,
            |row| matches!(row.operation, Operation::DirectCall {callee,..} if callee == worker.id),
        );
        assert_eq!(call.origin, Origin::Source(driver_call));
        assert!(
            matches!(&call.operation, Operation::DirectCall { receiver: None, arguments, .. } if arguments.is_empty())
        );
        let (ops, term) = linear(worker);
        let (call_at, call) = unique(&ops, |row| {
            matches!(row.operation, Operation::DirectCall { .. })
        });
        assert!(
            matches!(&call.operation, Operation::DirectCall { callee, receiver: None, arguments } if *callee == prefix.id && arguments.is_empty())
        );
        assert_eq!(call.origin, Origin::Source(before_span));
        assert_eq!(term.origin, Origin::Source(jump_span));
        // The actual verified original retains the first Borrow Int operand
        // until its second operand returns early, with no callee dispatch.
        let [EntityId::Value(value)] = call.results.as_slice() else {
            panic!("actual prefix result")
        };
        let EntityType::Value(int_type) = worker.entity(EntityId::Value(*value)).unwrap().ty else {
            panic!("actual prefix Int value")
        };
        assert_eq!(
            module.type_kind(int_type),
            Some(&SsaTypeKind::Integer {
                bits: 32,
                signed: true
            })
        );
        assert_eq!(prefix.return_types, [int_type]);
        assert_eq!(worker.return_types, [int_type]);
        let (root_at, root) = unique(&ops, |row| {
            row.operation == Operation::RootPlace { owner: *value }
        });
        let [EntityId::Place(place)] = root.results.as_slice() else {
            panic!("actual prefix Int place")
        };
        assert_eq!(root.origin, Origin::Source(before_span));
        assert_eq!(
            worker.entity(EntityId::Place(*place)).unwrap().ty,
            EntityType::Place(int_type)
        );
        let (begin_at, begin) = unique(&ops, |row| {
            row.operation
                == Operation::BorrowBegin {
                    place: *place,
                    kind: LoanKind::Shared,
                }
        });
        let [EntityId::Loan(loan)] = begin.results.as_slice() else {
            panic!("actual current prefix Shared loan")
        };
        assert_eq!(begin.origin, Origin::Source(before_span));
        assert_eq!(
            worker.entity(EntityId::Loan(*loan)).unwrap().ty,
            EntityType::Loan {
                kind: LoanKind::Shared,
                target: int_type
            }
        );
        let (end_at, end) = unique(&ops, |row| {
            row.operation == Operation::BorrowEnd { loan: *loan }
        });
        assert_eq!(end.origin, Origin::Source(jump_span));
        assert!(end.results.is_empty());
        let return_at = returned_constant(worker, &ops, term, literal_span, 7);
        assert_eq!(
            [call_at, root_at, begin_at, return_at, end_at],
            [0, 1, 2, 3, 4]
        );
        // Exhaustive *measured* sequence: no extra calls/views/effects or
        // redundant Drop for the Copyable Int, even in extra emitted blocks.
        assert_eq!(
            ops.len(),
            5,
            "only actual prefix Borrow and authored early return operations"
        );
        assert_eq!(
            worker.instructions.len(),
            ops.len(),
            "no extra emitted worker instructions"
        );
        let (ops, term) = linear(prefix);
        assert_eq!(term.origin, Origin::Source(prefix_jump));
        let (literal_at, string) = unique(&ops, |row| {
            matches!(&row.operation,
            Operation::StringLiteral { bytes, .. } if bytes.as_slice() == b"receiver prefix")
        });
        assert_eq!(string.origin, Origin::Source(prefix_text));
        let [EntityId::Value(owner)] = string.results.as_slice() else {
            panic!("actual prefix String owner")
        };
        let (root_at, root) = unique(&ops, |row| {
            row.operation == Operation::RootPlace { owner: *owner }
        });
        let [EntityId::Place(place)] = root.results.as_slice() else {
            panic!("actual prefix String place")
        };
        let (begin_at, begin) = unique(&ops, |row| {
            row.operation
                == Operation::BorrowBegin {
                    place: *place,
                    kind: LoanKind::Shared,
                }
        });
        let [EntityId::Loan(loan)] = begin.results.as_slice() else {
            panic!("actual prefix String loan")
        };
        let (print_at, print) = unique(&ops, |row| {
            matches!(row.operation, Operation::PrintString { .. })
        });
        assert_eq!(print.operation, Operation::PrintString { value: *loan });
        assert_eq!(print.origin, Origin::Source(prefix_print));
        let (end_at, _) = unique(&ops, |row| {
            row.operation == Operation::BorrowEnd { loan: *loan }
        });
        let (drop_at, _) = unique(&ops, |row| {
            row.operation == Operation::Drop { owner: *owner }
        });
        let return_at = returned_constant(prefix, &ops, term, prefix_literal, 1);
        assert_eq!(
            [
                literal_at, root_at, begin_at, print_at, end_at, drop_at, return_at
            ],
            [0, 1, 2, 3, 4, 5, 6],
            "exact prefix String construction, borrow, output, cleanup and return order"
        );
        assert_eq!(ops.len(), 7, "no extra prefix effects on the actual CFG");
        assert_eq!(
            prefix.instructions.len(),
            ops.len(),
            "no extra emitted prefix instructions"
        );
    }
    assert!(
        failures.is_empty(),
        "actual ordinary original routes must migrate: {failures:?}"
    );
}

/// Diagnostic only: inspect actual verified default Unit instructions before any
/// strict effect-sequence comparison. This does not certify the worker or prefix
/// sequence, and the original strict test above remains unchanged.
#[test]
#[ignore = "observe real receiver-prefix physical instructions in both layouts; not the strict effect oracle"]
fn original_method_receiver_exit_observes_physical_operations() {
    let source = original();
    let mut missing = Vec::new();
    for rooted in [false, true] {
        let analyzed = if rooted {
            UnitSource::analyze_rooted("method-receiver-exit.ko", source)
        } else {
            UnitSource::analyze("method-receiver-exit.ko", source)
        };
        let unit = match analyzed {
            Ok(unit) => unit,
            Err(error) => {
                missing.push(format!("rooted={rooted} frontend rejection: {error:?}"));
                continue;
            }
        };
        unit.assert_frontend_clean();
        let driver = unit.declaration("legacy", SymbolKind::Function);
        let driver_span = unit.declaration_span(driver);
        if unit.sources().source_text(driver_span.source_id()) != Ok(source) {
            missing.push(format!(
                "rooted={rooted} source bytes did not authenticate selected legacy: {driver_span:?}"
            ));
            continue;
        }
        let (lowered, routes) = observe(|| unit.lower_entry(driver));
        let (program, entry) = match lowered {
            Ok(result) => result,
            Err(error) => {
                println!(
                    "receiver-prefix-physical rooted={rooted} actual reject={error:?} partial={routes:?}"
                );
                missing.push(format!("rooted={rooted}: {error:?}"));
                continue;
            }
        };
        if let Err(error) = verify_program(&program) {
            missing.push(format!(
                "rooted={rooted} SSA verification failed: {error:?}"
            ));
            continue;
        }
        if let Err(error) = crate::llvm::render_verified_program(&program) {
            missing.push(format!(
                "rooted={rooted} LLVM verification/render failed: {error:?}"
            ));
            continue;
        }
        let Some(module) = program.module(entry.module()) else {
            missing.push(format!(
                "rooted={rooted} absent selected module for entry {entry:?}"
            ));
            continue;
        };
        let Some(actual_entry) = module.function(entry) else {
            missing.push(format!("rooted={rooted} absent selected entry {entry:?}"));
            continue;
        };
        if actual_entry.origin != Origin::Source(driver_span) {
            missing.push(format!("rooted={rooted} wrong selected entry {entry:?}: actual={:?}, expected={driver_span:?}", actual_entry.origin));
            continue;
        }
        for name in ["legacyChoose", "receiverPrefix"] {
            let declaration = unit.declaration(name, SymbolKind::Function);
            let span = unit.declaration_span(declaration);
            let matches = module
                .functions
                .iter()
                .filter(|f| f.origin == Origin::Source(span))
                .collect::<Vec<_>>();
            let [function] = matches.as_slice() else {
                missing.push(format!("rooted={rooted} source function {name} {span:?}: expected one actual emission, found {}", matches.len()));
                continue;
            };
            let key = (function.name.clone(), span.start(), span.end());
            let actual = routes
                .iter()
                .filter_map(|(&route, items)| items.contains(&key).then_some(route))
                .collect::<Vec<_>>();
            println!(
                "receiver-prefix-physical rooted={rooted} authored={name} source={span:?} function={:?} route={actual:?} entry={:?}",
                function.id,
                function.entry_block()
            );
            for block in &function.blocks {
                println!("receiver-prefix-block rooted={rooted} authored={name} {block:?}");
            }
            for inst in &function.instructions {
                println!(
                    "receiver-prefix-inst rooted={rooted} authored={name} {inst:?} text={:?}",
                    unit.sources().slice(inst.origin.span())
                );
            }
            // The typed entity and definition rows make every printed operand's
            // actual storage/loan provenance available without inferring effects.
            for (index, value) in function.values.iter().enumerate() {
                println!(
                    "receiver-prefix-value rooted={rooted} authored={name} index={index} {value:?}"
                );
            }
            for (index, place) in function.places.iter().enumerate() {
                println!(
                    "receiver-prefix-place rooted={rooted} authored={name} index={index} {place:?}"
                );
            }
            for (index, loan) in function.loans.iter().enumerate() {
                println!(
                    "receiver-prefix-loan rooted={rooted} authored={name} index={index} {loan:?}"
                );
            }
            if !matches!(actual.as_slice(), ["refine" | "compatibility"])
                || function.instructions.is_empty()
            {
                missing.push(format!(
                    "rooted={rooted} {key:?}: incomplete physical observation {actual:?}"
                ));
            }
        }
    }
    assert!(
        missing.is_empty(),
        "both actual physical observations required: {missing:?}"
    );
}
