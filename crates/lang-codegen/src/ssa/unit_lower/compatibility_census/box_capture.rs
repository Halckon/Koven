//! RCB-04 / SPEC-1383 archived gap, isolated from Result and storage adapters.
//! Opt-in strict observation; an absent route or failed admission is not a pass.
use super::{SymbolKind, UnitSource, observe};
use crate::ssa::{
    model::{
        AbortReason, CheckedArithmeticOperator, ClosureCaptureMode as PhysicalMode,
        ClosureCaptureOperand, EntityId, EntityType, Function, Instruction, LoanId, LoanKind,
        Module, Operation, PlaceAccess, TerminatorKind, ValueId,
    },
    refine::{observe_routing, route_gate_trace},
    refine_subset_tests::from_same_producer,
    verify::verify_program,
};
use lang_frontend::{
    name_resolution::{UnitReferenceTarget, UnitSymbolId},
    ownership_checking::{
        ClosureCaptureEffect, ClosureCaptureMode, UnitClosureCaptureSource, UnitDropPoint,
        UnitDropTarget,
    },
    parser::{BinaryOperator, Expression},
    source::Span,
    type_checking::{
        BuiltinType, IntrinsicTypeConstructor, UnitAggregateProjectionReceiver, UnitCallTarget,
        UnitExpressionId, UnitTypeKind,
    },
};
use std::collections::BTreeSet;

const BODY: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/rcb04-box-capture/main.ko"
));
const LAMBDA: &str = "move { b.value.x }";
const BOX: &str = "Box<P>(P(7))";

fn analyze(
    source: &str,
    rooted: bool,
) -> Result<UnitSource, crate::native_tests::boxed_enum_tests::unit_source::SourceRejection> {
    if rooted {
        UnitSource::analyze_rooted("p/main.ko", source)
    } else {
        UnitSource::analyze("p/main.ko", source)
    }
}

fn expressions(unit: &UnitSource, owner: Span, text: &str) -> Vec<UnitExpressionId> {
    let declared = unit.declaration("readTwice", SymbolKind::Function);
    let source = unit.names().names().index().declarations()[declared.index()].source_unit();
    let mut rows = unit
        .parsed()
        .ast()
        .expressions()
        .iter()
        .filter_map(|(id, node)| {
            let span = node.span();
            (span.source_id() == owner.source_id()
                && owner.start() <= span.start()
                && span.end() <= owner.end()
                && unit.sources().slice(span) == Ok(text))
            .then_some((span.start(), UnitExpressionId::new(source, id)))
        })
        .collect::<Vec<_>>();
    rows.sort_by_key(|(offset, _)| *offset);
    rows.into_iter().map(|(_, id)| id).collect()
}

fn span(unit: &UnitSource, id: UnitExpressionId) -> Span {
    unit.parsed()
        .ast()
        .expressions()
        .get(id.expression())
        .unwrap()
        .span()
}

fn reference(unit: &UnitSource, id: UnitExpressionId) -> UnitSymbolId {
    assert!(matches!(
        unit.parsed()
            .ast()
            .expressions()
            .get(id.expression())
            .unwrap()
            .payload(),
        Expression::Name
    ));
    let [row] = unit
        .names()
        .names()
        .references_at(id.source_unit(), span(unit, id))
    else {
        panic!("one exact source reference");
    };
    let UnitReferenceTarget::Symbol(symbol) = *row.target() else {
        panic!("actual local symbol");
    };
    symbol
}

struct Authored {
    body: Span,
    lambda: Span,
    allocation: Span,
    addition: Span,
    calls: [Span; 2],
    holder_drop_origin: Span,
}

fn frontend(unit: &UnitSource) -> Authored {
    unit.assert_frontend_clean();
    let body = unit.declaration_span(unit.declaration("readTwice", SymbolKind::Function));
    let [lambda] = expressions(unit, body, LAMBDA)[..] else {
        panic!("one original move lambda");
    };
    let [allocation] = expressions(unit, body, BOX)[..] else {
        panic!("one authored Box construction");
    };
    let [projection] = expressions(unit, span(unit, lambda), "b.value.x")[..] else {
        panic!("one authored field read");
    };
    let [payload] = expressions(unit, span(unit, projection), "b.value")[..] else {
        panic!("one actual payload read");
    };
    let [root] = expressions(unit, span(unit, payload), "b")[..] else {
        panic!("one actual capture operand");
    };
    let [first, second] = expressions(unit, body, "f()")[..] else {
        panic!("two real call sites");
    };
    let [addition] = expressions(unit, body, "f() + f()")[..] else {
        panic!("one exact authored sum");
    };
    let ast = unit.parsed().ast().expressions();
    assert!(matches!(ast.get(addition.expression()).unwrap().payload(),
        Expression::Binary { left, operator: BinaryOperator::Add, right, .. }
            if *left == first.expression() && *right == second.expression()));

    assert!(matches!(
        ast.get(lambda.expression()).unwrap().payload(),
        Expression::Lambda {
            move_span: Some(_),
            ..
        }
    ));
    assert!(
        matches!(ast.get(projection.expression()).unwrap().payload(),Expression::Member {receiver,safe:false,..} if *receiver==payload.expression())
    );
    assert!(
        matches!(ast.get(payload.expression()).unwrap().payload(),Expression::Member {receiver,safe:false,..} if *receiver==root.expression())
    );
    let typed = unit.types();
    let int = typed.types().builtin(BuiltinType::Int).unwrap();
    let box_ty = typed.expression_type(allocation).unwrap();
    assert!(
        matches!(typed.types().get(box_ty), Some(UnitTypeKind::Intrinsic {constructor:IntrinsicTypeConstructor::Box,arguments}) if arguments.len()==1 && typed.expression_type(payload)==Some(arguments[0]))
    );
    let field = typed
        .aggregate_projection(projection)
        .expect("actual typed x field projection");
    assert_eq!(
        field.receiver(),
        UnitAggregateProjectionReceiver::Expression(payload)
    );
    assert_eq!(field.ty(), int);
    let field_symbol = field.field();
    let declaration = &unit.names().names().source_units()[field_symbol.source_unit().index()]
        .resolution()
        .symbols()[field_symbol.symbol().index()];
    assert_eq!(unit.sources().slice(declaration.span()), Ok("x"));
    assert_eq!(typed.expression_type(projection), Some(int));
    let root_symbol = reference(unit, root);
    let [capture] = unit
        .ownership()
        .captures()
        .iter()
        .filter(|row| row.lambda() == lambda)
        .collect::<Vec<_>>()[..]
    else {
        panic!("exactly one captured root");
    };
    assert_eq!(capture.mode(), ClosureCaptureMode::Owned);
    assert_eq!(capture.effect(), ClosureCaptureEffect::Move);
    assert_eq!(
        capture.source(),
        UnitClosureCaptureSource::Symbol(root_symbol)
    );
    assert_eq!(capture.reference_span(), span(unit, root));
    assert_eq!(capture.ty(), box_ty);
    let local = |id: UnitExpressionId| {
        let Expression::Call {
            callee, arguments, ..
        } = ast.get(id.expression()).unwrap().payload()
        else {
            panic!("actual invoke");
        };
        assert!(arguments.is_empty());
        let call = typed.call(id).unwrap();
        assert_eq!(call.target(), UnitCallTarget::FunctionValue);
        assert_eq!(call.return_type(), int);
        reference(unit, UnitExpressionId::new(id.source_unit(), *callee))
    };
    let callable = local(first);
    assert_eq!(local(second), callable);
    assert_ne!(root_symbol, callable);
    assert!(
        !unit
            .ownership()
            .drops()
            .iter()
            .any(|drop| drop.target() == UnitDropTarget::Named(root_symbol)),
        "captured Box has transferred into the environment, not its former local"
    );
    let holder_drops = unit
        .ownership()
        .drops()
        .iter()
        .filter(|drop| drop.target() == UnitDropTarget::Named(callable))
        .collect::<Vec<_>>();
    let [retirement] = holder_drops.as_slice() else {
        panic!("one actual source holder retirement");
    };
    // The last use of the owned environment is the second call, not the
    // enclosing checked sum. Authenticate the ordinary drop receipt and its
    // named owner before testing physical instruction order.
    assert_eq!(retirement.point(), UnitDropPoint::CallReturn(second));
    assert!(!retirement.is_conditional_temporary());
    let holder = &unit.names().names().source_units()[callable.source_unit().index()]
        .resolution()
        .symbols()[callable.symbol().index()];
    assert_eq!(unit.sources().slice(holder.span()), Ok("f"));
    assert_eq!(retirement.value_origin(), holder.span());
    println!(
        "rcb04 actual FE formation={lambda:?} root={root_symbol:?} capture={capture:?} holder={callable:?} drop={holder_drops:?}"
    );
    Authored {
        body,
        lambda: span(unit, lambda),
        allocation: span(unit, allocation),
        addition: span(unit, addition),
        calls: [span(unit, first), span(unit, second)],
        holder_drop_origin: retirement.value_origin(),
    }
}

#[test]
#[ignore = "RCB-04 actual archived-gap FE/Refine/SSA/LLVM/native gate; not an enabled regression"]
fn owned_box_capture_projection_actual_route_and_retirement() {
    use crate::native_tests::boxed_enum_tests::{assert_success, run_counted_allocations_in_order};
    let source = format!("package p\n{BODY}");
    assert_eq!(BODY.len(), 210);
    let mut failures = Vec::new();
    for rooted in [false, true] {
        let unit = match analyze(&source, rooted) {
            Ok(unit) => unit,
            Err(rejected) => {
                println!(
                    "rcb04 rooted={rooted} UNRESOLVED FE actual={:?}",
                    rejected.report
                );
                failures.push(format!("rooted={rooted}: frontend"));
                continue;
            }
        };
        let authored = frontend(&unit);
        let main = unit.declaration("main", SymbolKind::Function);
        let main_span = unit.declaration_span(main);
        let (((lowered, completed), visited), routes) = observe_routing(|| {
            route_gate_trace::observe_partial(&[main_span, authored.body, authored.lambda], || {
                observe(|| unit.lower_entry(main))
            })
        });
        println!(
            "rcb04 rooted={rooted} actual-stage={visited} completed={completed:?} refined={routes:?}"
        );
        let (program, entry) = match lowered {
            Ok(value) => value,
            Err(error) => {
                println!(
                    "rcb04 rooted={rooted} UNRESOLVED actual-error={error:?} span={:?}",
                    error.span.map(|span| unit.sources().slice(span))
                );
                failures.push(format!("rooted={rooted}: {error:?}"));
                continue;
            }
        };
        verify_program(&program).expect("actual whole-program SSA verifies");
        let llvm = crate::llvm::render_verified_program_with_entry(&program, entry)
            .expect("actual program LLVM");
        let module = program.module(entry.module()).unwrap();
        let entry_body = module.function(entry).unwrap();
        assert_eq!(entry_body.origin.span(), main_span);
        let [body] = module
            .functions
            .iter()
            .filter(|row| row.origin.span() == authored.body)
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual readTwice function");
        };
        let thunk = physical(module, body, &authored);
        for function in [entry_body, body, thunk] {
            assert!(
                routes.contains(&function.name),
                "actual emitted Refine required: {:?}",
                function.origin
            );
        }
        for function in [entry_body, body] {
            let origin = function.origin.span();
            let identity = (function.name.clone(), origin.start(), origin.end());
            let actual = completed
                .iter()
                .filter_map(|(route, rows)| rows.contains(&identity).then_some(*route))
                .collect::<Vec<_>>();
            assert_eq!(actual, ["refine"]);
        }
        // Only the Single layout runs the allocator-interposed native artifact here;
        // rooted is separately verified through LLVM; Project observes its own exact build.
        if !rooted {
            assert_success(&run_counted_allocations_in_order(&llvm, &[0]), b"ok\n");
        }
        println!(
            "rcb04 rooted={rooted} actual verified reader/thunk {:?}/{:?}",
            body.id, thunk.id
        );
    }
    assert!(
        failures.is_empty(),
        "archived gap still unresolved: {failures:?}"
    );
}

fn linear(function: &Function) -> (Vec<&Instruction>, &[ValueId]) {
    let mut id = function.entry_block().expect("actual entry");
    let mut seen = BTreeSet::new();
    let mut rows = Vec::new();
    loop {
        assert!(
            seen.insert(id),
            "original straight-line source cannot cycle"
        );
        let block = function.block(id).unwrap();
        rows.extend(
            block
                .instructions
                .iter()
                .map(|id| function.instruction(*id).unwrap()),
        );
        match &block.terminator.as_ref().unwrap().kind {
            TerminatorKind::Branch(edge) => id = edge.target,
            TerminatorKind::Return { values } => {
                assert_eq!(
                    seen.len(),
                    function.blocks.len(),
                    "all physical blocks covered"
                );
                return (rows, values);
            }
            other => panic!("unexpected source-body terminator {other:?}"),
        }
    }
}

// The authored checked sum may abort. Enumerate that failure edge separately
// so normal owner retirement and returned value are not inferred from a flat
// instruction list or from stdout.
fn reader_path<'a>(
    body: &'a Function,
    authored: &Authored,
) -> (Vec<&'a Instruction>, &'a Instruction) {
    let [checked] = body
        .instructions
        .iter()
        .filter(|row| matches!(row.operation, Operation::CheckedArithmetic { .. }))
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual checked arithmetic operation");
    };
    assert_eq!(checked.origin.span(), authored.addition);
    let Operation::CheckedArithmetic {
        operator: CheckedArithmeticOperator::Add,
        right,
        ..
    } = checked.operation
    else {
        panic!("actual authored checked Add");
    };
    let [sum @ EntityId::Value(_), EntityId::Value(failed)] = checked.results.as_slice() else {
        panic!("checked Add returns actual sum and failure flag");
    };
    let split = body
        .block(checked.block)
        .unwrap()
        .terminator
        .as_ref()
        .unwrap();
    assert_eq!(split.origin.span(), authored.addition);
    let TerminatorKind::Conditional {
        condition,
        when_true,
        when_false,
    } = &split.kind
    else {
        panic!("actual checked Add failure branch");
    };
    assert_eq!(*condition, *failed);
    assert_ne!(when_true.target, when_false.target);
    let abort = body.block(when_true.target).unwrap();
    let abort_term = abort.terminator.as_ref().unwrap();
    assert_eq!(abort_term.kind, TerminatorKind::Abort);
    assert_eq!(abort_term.origin.span(), authored.addition);
    assert!(matches!(&abort_term.abort,
        Some(AbortReason::CheckedArithmetic { operator: CheckedArithmeticOperator::Add, divisor })
            if from_same_producer(body, EntityId::Value(*divisor), EntityId::Value(right))));
    assert!(
        abort.instructions.is_empty(),
        "actual arithmetic abort has no normal-path cleanup"
    );
    assert_eq!(
        body.blocks
            .iter()
            .filter(|block| matches!(
                block.terminator.as_ref().unwrap().kind,
                TerminatorKind::Abort
            ))
            .count(),
        1,
        "one separately authenticated abort"
    );

    let mut rows = Vec::new();
    let mut seen = BTreeSet::new();
    let mut id = body.entry_block().unwrap();
    let mut success = false;
    loop {
        assert!(
            id != abort.id && seen.insert(id),
            "only acyclic normal path"
        );
        let block = body.block(id).unwrap();
        rows.extend(
            block
                .instructions
                .iter()
                .map(|id| body.instruction(*id).unwrap()),
        );
        match &block.terminator.as_ref().unwrap().kind {
            TerminatorKind::Branch(edge) => id = edge.target,
            TerminatorKind::Conditional {
                condition,
                when_true,
                when_false,
            } => {
                assert!(
                    !success
                        && block.id == checked.block
                        && *condition == *failed
                        && when_true.target == abort.id
                );
                success = true;
                id = when_false.target;
            }
            TerminatorKind::Return { values } => {
                assert!(
                    success && seen.len() + 1 == body.blocks.len(),
                    "normal path and one abort account for every block"
                );
                let [returned] = values.as_slice() else {
                    panic!("one actual returned sum");
                };
                assert!(
                    from_same_producer(body, EntityId::Value(*returned), *sum),
                    "normal return must use actual checked result, not a different constant"
                );
                return (rows, checked);
            }
            other => panic!("unexpected normal terminator {other:?}"),
        }
    }
}

fn physical<'a>(module: &'a Module, body: &Function, authored: &Authored) -> &'a Function {
    let (rows, addition) = reader_path(body, authored);
    let [allocation] = rows
        .iter()
        .copied()
        .filter(|row| {
            row.origin.span() == authored.allocation
                && matches!(row.operation, Operation::HeapAllocate { .. })
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual Box allocation");
    };
    let Operation::HeapAllocate { owner: box_ty, .. } = allocation.operation else {
        unreachable!()
    };
    let [box_owner @ EntityId::Value(_)] = allocation.results.as_slice() else {
        panic!("actual Box owner");
    };
    let [form] = rows
        .iter()
        .copied()
        .filter(|row| matches!(row.operation, Operation::ClosureConstruct { .. }))
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual closure formation");
    };
    assert_eq!(form.origin.span(), authored.lambda);
    let Operation::ClosureConstruct {
        closure,
        thunk,
        captures,
    } = &form.operation
    else {
        unreachable!()
    };
    let [ClosureCaptureOperand::Owned(captured)] = captures.as_slice() else {
        panic!("actual owned environment field");
    };
    assert!(from_same_producer(
        body,
        EntityId::Value(*captured),
        *box_owner
    ));
    let (environment, fields) = module
        .concrete_closure(*closure)
        .expect("concrete closure layout");
    assert!(matches!(fields,[field] if field.mode==PhysicalMode::Owned && field.ty==box_ty));
    let [holder @ EntityId::Value(_)] = form.results.as_slice() else {
        panic!("physical environment owner");
    };
    assert_eq!(
        body.entity(*box_owner).unwrap().ty,
        EntityType::Value(box_ty)
    );
    assert_eq!(
        body.entity(*holder).unwrap().ty,
        EntityType::Value(*closure)
    );
    let invokes = rows
        .iter()
        .copied()
        .filter(|row| matches!(row.operation, Operation::CallableInvoke { .. }))
        .collect::<Vec<_>>();
    assert_eq!(invokes.len(), 2);
    let [drop]=rows.iter().copied().filter(|row|matches!(row.operation,Operation::Drop {owner} if from_same_producer(body,EntityId::Value(owner),*holder))).collect::<Vec<_>>()[..] else {panic!("one actual closure retirement");};
    assert_eq!(drop.origin.span(), authored.holder_drop_origin);
    let pos = |path: &[&Instruction], row: &Instruction| {
        path.iter()
            .position(|candidate| candidate.id == row.id)
            .unwrap()
    };
    let ordered = |path: &[&Instruction]| {
        pos(path, allocation) < pos(path, form)
            && pos(path, form) < pos(path, invokes[0])
            && pos(path, invokes[0]) < pos(path, invokes[1])
            && pos(path, invokes[1]) < pos(path, drop)
            && pos(path, drop) < pos(path, addition)
    };
    assert!(
        ordered(&rows),
        "actual last-call retirement must precede the checked arithmetic split: second={:?}, drop={:?}, addition={:?}",
        invokes[1],
        drop,
        addition
    );
    // Exercise this oracle on the actual rows with only retirement ordering
    // mutated: dropping before the second use or after the checked operation
    // must fail even if all values, origins and operations are unchanged.
    for wrong in [invokes[1], addition] {
        let mut reordered = rows.clone();
        reordered.swap(pos(&rows, drop), pos(&rows, wrong));
        assert!(!ordered(&reordered), "wrong retirement order admitted");
    }
    let Operation::CheckedArithmetic { left, right, .. } = addition.operation else {
        unreachable!()
    };
    for (invoke, operand) in invokes.iter().zip([left, right]) {
        let [actual @ EntityId::Value(_)] = invoke.results.as_slice() else {
            panic!("one actual invocation result");
        };
        assert!(
            from_same_producer(body, EntityId::Value(operand), *actual),
            "checked operand must be the corresponding real closure invocation result"
        );
    }
    for (invoke, expected) in invokes.iter().zip(authored.calls) {
        let Operation::CallableInvoke {
            callable,
            arguments,
        } = &invoke.operation
        else {
            unreachable!()
        };
        assert_eq!(invoke.origin.span(), expected);
        assert!(
            arguments.is_empty() && from_same_producer(body, EntityId::Value(*callable), *holder)
        );
    }
    assert!(
        !rows.iter().any(|row| match row.operation {
            Operation::Drop { owner }
            | Operation::BoxUnbox { owner }
            | Operation::Consume { owner } =>
                from_same_producer(body, EntityId::Value(owner), *box_owner),
            _ => false,
        }),
        "the captured allocation has no separate original-owner destruction"
    );
    let thunk = module
        .function(*thunk)
        .expect("actual closure-associated thunk");
    assert_eq!(thunk.origin.span(), authored.lambda);
    let (ops, returns) = linear(thunk);
    let [returned] = returns else {
        panic!("one actual scalar returned");
    };
    let [EntityId::Loan(env)] = thunk
        .block(thunk.entry_block().unwrap())
        .unwrap()
        .parameters
        .as_slice()
    else {
        panic!("one actual borrowed environment formal");
    };
    assert_eq!(
        thunk.entity(EntityId::Loan(*env)).unwrap().ty,
        EntityType::Loan {
            kind: LoanKind::Shared,
            target: environment
        }
    );
    let [slot] = ops
        .iter()
        .copied()
        .filter(
            |row| matches!(row.operation,Operation::SharedFieldLoan {base,field:0} if base==*env),
        )
        .collect::<Vec<_>>()[..]
    else {
        panic!("actual capture field zero borrowed from environment");
    };
    let [EntityId::Loan(capture_loan)] = slot.results.as_slice() else {
        panic!("actual capture field loan");
    };
    assert_eq!(
        thunk.entity(EntityId::Loan(*capture_loan)).unwrap().ty,
        EntityType::Loan {
            kind: LoanKind::Shared,
            target: box_ty
        }
    );
    let [payload]=ops.iter().copied().filter(|row|matches!(row.operation,Operation::SharedHeapPayloadLoan {source} if source==*capture_loan)).collect::<Vec<_>>()[..] else {panic!("actual Box payload borrowed from capture field");};
    let [EntityId::Loan(payload_loan)] = payload.results.as_slice() else {
        panic!("actual Box payload loan");
    };
    let order = |row: &Instruction| {
        ops.iter()
            .position(|candidate| candidate.id == row.id)
            .unwrap()
    };
    let end = |loan: LoanId| {
        let [row] = ops
            .iter()
            .copied()
            .filter(
                |row| matches!(row.operation,Operation::BorrowEnd {loan:actual} if actual==loan),
            )
            .collect::<Vec<_>>()[..]
        else {
            panic!("one exact loan end");
        };
        order(row)
    };
    let read = |loan| {
        let [row]=ops.iter().copied().filter(|row|matches!(row.operation,Operation::Read {source:PlaceAccess::Loan(actual)} if actual==loan)).collect::<Vec<_>>()[..] else {panic!("one actual read of the proved loan");};
        row
    };
    let leaf=ops.iter().copied().filter(|row|matches!(row.operation,Operation::SharedFieldLoan {base,field:0} if base==*payload_loan)).collect::<Vec<_>>();
    let result = if let [leaf] = leaf.as_slice() {
        let [EntityId::Loan(leaf_loan)] = leaf.results.as_slice() else {
            panic!("actual x leaf loan");
        };
        let r = read(*leaf_loan);
        assert!(
            order(payload) < order(leaf)
                && order(leaf) < order(r)
                && order(r) < end(*leaf_loan)
                && end(*leaf_loan) < end(*payload_loan)
        );
        r
    } else {
        assert!(leaf.is_empty());
        // Copyable P may be read by value before projecting x.
        let r = read(*payload_loan);
        let [EntityId::Value(copy)] = r.results.as_slice() else {
            panic!("actual copied payload");
        };
        let [field]=ops.iter().copied().filter(|row|matches!(row.operation,Operation::AggregateProject {aggregate,field:0} if from_same_producer(thunk,EntityId::Value(aggregate),EntityId::Value(*copy)))).collect::<Vec<_>>()[..] else {panic!("x projection from actual copied payload");};
        assert!(
            order(payload) < order(r) && order(r) < order(field) && order(r) < end(*payload_loan)
        );
        field
    };
    let [actual @ EntityId::Value(_)] = result.results.as_slice() else {
        panic!("actual x value");
    };
    assert!(from_same_producer(
        thunk,
        EntityId::Value(*returned),
        *actual
    ));
    assert!(order(slot) < order(payload) && end(*payload_loan) < end(*capture_loan));
    assert!(!ops.iter().any(
        |row| matches!(row.operation,Operation::BorrowEnd {loan} if loan==*env)
            || matches!(
                row.operation,
                Operation::Drop { .. } | Operation::BoxUnbox { .. }
            )
    ));
    thunk
}

#[test]
#[ignore = "RCB-04 exact negative source controls; not production enablement"]
fn owned_box_capture_rejects_moved_root_and_mutation() {
    let base = format!("package p\n{BODY}");
    // The capture already owns the unique Box. A second value binding
    // attempts to move that exact Box again without a text conversion.
    let moved = base.replace(
        "    return f() + f()",
        "    val moved: Box<P> = b\n    return f() + f()",
    );
    let changed = base.replace("val b =", "var b =").replace(
        LAMBDA,
        "move { val before = b.value.x; b = Box<P>(P(9)); before }",
    );
    for rooted in [false, true] {
        for (text, code, fragment) in [
            (&moved, "L0131", "val moved: Box<P> = b"),
            (&changed, "L0135", "b = Box<P>(P(9))"),
        ] {
            let Err(rejected) = analyze(text, rooted) else {
                panic!("illegal source was admitted: {code}");
            };
            println!(
                "rcb04 rooted={rooted} negative {code} actual={:?}",
                rejected.report
            );
            let [(stage, diagnostic)] = rejected.report.diagnostics.as_slice() else {
                panic!("one actual specific rejection");
            };
            assert_eq!(*stage, "ownership");
            assert_eq!(diagnostic.code().to_string(), code);
            let (start, end) = (
                text.find(fragment).unwrap(),
                text.find(fragment).unwrap() + fragment.len(),
            );
            let primary = diagnostic.primary_span();
            assert!(
                start <= primary.start() && primary.end() <= end && primary.start() < primary.end(),
                "actual span {primary:?} must be the illegal operation"
            );
        }
    }
}
