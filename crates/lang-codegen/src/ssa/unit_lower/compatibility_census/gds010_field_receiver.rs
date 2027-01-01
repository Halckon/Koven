//! G-DS-010: actual ordinary route for a borrowed generic heap-field receiver.
//! No new admission, forced path, or DS library dependency.
use super::{Counts, UnitSource, observe};
use crate::ssa::{
    model::{EntityId, EntityType, Function, LoanKind, Operation, Origin, TerminatorKind},
    refine::route_gate_trace,
    verify::verify_program,
};
use lang_frontend::{
    name_resolution::{SymbolKind, UnitSymbolId},
    ownership_checking::{UnitReceiverOwnershipKind, UnitReceiverOwnershipTarget},
    parser::{Item, NameMarker},
    source::Span,
    type_checking::{
        BuiltinType, ParameterMode, UnitCallReceiverOrigin, UnitCallTarget, UnitExpressionId,
        UnitTypeKind,
    },
};

// Minimal semantic analog of the DS Queue<T> over Deque<T>, not that
// library implementation. The actual generic field type is instantiated with
// String; the underlying size reads a scalar field, not the owned item.
const SOURCE: &str = r#"package p
class Deque<T>(val item: T, val len: Int) {
    fun size(): Int = this.len
}
class Queue<T>(var inner: Deque<T>) {
    fun size(): Int = this.inner.size()
}
fun main(): Unit {
    val q = Queue<String>(Deque<String>("item", 3))
    println("${q.size()}")
}
"#;

fn only<T>(rows: impl Iterator<Item = T>) -> T {
    let mut rows = rows;
    let first = rows.next().expect("one actual row");
    assert!(rows.next().is_none(), "unique actual row");
    first
}

fn route(routes: &Counts, function: &Function) {
    let span = function.origin.span();
    let key = (function.name.clone(), span.start(), span.end());
    let matches = routes
        .iter()
        .filter_map(|(&route, rows)| rows.contains(&key).then_some(route))
        .collect::<Vec<_>>();
    // Missing or ambiguous completion is reported as such, never inferred C.
    println!(
        "GDS010 actor={:?} origin={:?} completed={matches:?}",
        function.id(),
        function.origin
    );
}

fn inspect(rooted: bool) {
    let analyze = if rooted {
        UnitSource::analyze_rooted
    } else {
        UnitSource::analyze
    };
    let unit = match analyze("p/gds010.ko", SOURCE) {
        Ok(unit) => unit,
        Err(error) => {
            println!("GDS010 rooted={rooted} actual FE entry rejection={error:?}");
            return;
        }
    };
    unit.assert_frontend_clean();
    let ast = unit.parsed().ast();
    let names = unit.names().names();
    let [source] = names.index().source_units() else {
        panic!("one authored source")
    };
    let source = source.id();
    let typed = unit.types();
    let owned = unit.ownership();
    let span = |id: UnitExpressionId| {
        assert_eq!(id.source_unit(), source);
        ast.expressions().get(id.expression()).unwrap().span()
    };
    let actual_call = |text: &str| {
        only(typed.calls().iter().filter(|call| {
            call.expression().source_unit() == source
                && unit.sources().slice(span(call.expression())) == Ok(text)
        }))
    };
    let inner = actual_call("this.inner.size()");
    let outer = actual_call("q.size()");
    let resolution = names.source_units()[source.index()].resolution();
    let symbol_span = |id: UnitSymbolId| {
        assert_eq!(id.source_unit(), source);
        only(
            resolution
                .symbols()
                .iter()
                .filter(|row| row.id() == id.symbol() && !row.is_synthetic()),
        )
        .span()
    };
    let member = |call_target: UnitCallTarget| {
        let UnitCallTarget::Symbol(symbol) = call_target else {
            panic!("actual source-qualified member target: {call_target:?}")
        };
        let marker = symbol_span(symbol);
        only(
            ast.items()
                .iter()
                .filter_map(|(_, node)| match node.payload() {
                    Item::Function {
                        name: NameMarker::Present(name),
                        ..
                    } if *name == marker => Some(node.span()),
                    _ => None,
                }),
        )
    };
    let inner_member = member(inner.target());
    let outer_member = member(outer.target());
    assert_ne!(inner_member, outer_member);
    assert_eq!(
        unit.sources().slice(inner_member),
        Ok("fun size(): Int = this.len")
    );
    assert_eq!(
        unit.sources().slice(outer_member),
        Ok("fun size(): Int = this.inner.size()")
    );
    for (call, nominal_name) in [(inner, "Deque"), (outer, "Queue")] {
        let receiver = call.receiver().expect("actual hidden receiver");
        assert_eq!(receiver.mode(), ParameterMode::Borrow);
        assert!(call.arguments().is_empty());
        assert_eq!(
            typed.types().get(call.return_type()),
            Some(&UnitTypeKind::Builtin(BuiltinType::Int))
        );
        let Some(UnitTypeKind::Nominal {
            declaration,
            arguments,
        }) = typed.types().get(receiver.ty())
        else {
            panic!("actual nominal receiver")
        };
        assert_eq!(
            *declaration,
            unit.declaration(nominal_name, SymbolKind::Classifier)
        );
        // The nested method's descriptor may retain the type parameter T;
        // the outer authored call actually instantiates String.
        assert_eq!(arguments.len(), 1);
        if nominal_name == "Queue" {
            assert_eq!(
                typed.types().get(arguments[0]),
                Some(&UnitTypeKind::Builtin(BuiltinType::String))
            );
        }
        let fact = only(
            owned
                .receiver_facts()
                .iter()
                .filter(|row| row.call() == call.expression()),
        );
        assert_eq!(fact.kind(), UnitReceiverOwnershipKind::SharedLoan);
        assert_eq!(fact.source(), receiver.origin());
        assert_eq!(fact.receiver_type(), receiver.ty());
        assert_eq!(owned.call_may_dispatch(call.expression()), Some(true));
        println!("GDS010 actual typed call={call:?} receiver fact={fact:?}");
    }
    let receiver = inner.receiver().unwrap();
    let UnitCallReceiverOrigin::Expression(operand) = receiver.origin() else {
        panic!("actual explicit field receiver");
    };
    let operand_span = span(operand);
    assert_eq!(unit.sources().slice(operand_span), Ok("this.inner"));
    let projection = typed
        .aggregate_projection(operand)
        .expect("actual field descriptor");
    let fact = only(
        owned
            .receiver_facts()
            .iter()
            .filter(|row| row.call() == inner.expression()),
    );
    assert_eq!(
        (fact.begin_span(), fact.end_span()),
        (operand_span, span(inner.expression()))
    );
    let UnitReceiverOwnershipTarget::Place(place) = fact.target() else {
        panic!("actual borrowed field place");
    };
    assert!(place.is_root() && place.root() == projection.field());
    println!(
        "GDS010 actual receiver projection={projection:?} place={place:?}; drops={:?}",
        owned.drops()
    );

    let entry_decl = unit.declaration("main", SymbolKind::Function);
    let entry_span = unit.declaration_span(entry_decl);
    let ((lowered, routes), visited) =
        route_gate_trace::observe_partial(&[entry_span, outer_member, inner_member], || {
            observe(|| unit.lower_entry(entry_decl))
        });
    println!("GDS010 rooted={rooted} visited={visited} completed={routes:?}");
    let (program, entry) = match lowered {
        Ok(product) => product,
        Err(error) => {
            println!("GDS010 rooted={rooted} actual first lowering failure={error:?}");
            return;
        }
    };
    verify_program(&program).expect("actual verified SSA");
    crate::llvm::render_verified_program_with_entry(&program, entry).expect("actual verified LLVM");
    let functions = || program.modules.iter().flat_map(|module| &module.functions);
    let caller =
        only(functions().filter(|f| f.id == entry && f.origin == Origin::Source(entry_span)));
    let outer_worker = only(functions().filter(|f| f.origin == Origin::Source(outer_member)));
    let inner_worker = only(functions().filter(|f| f.origin == Origin::Source(inner_member)));
    for f in [caller, outer_worker, inner_worker] {
        route(&routes, f);
        println!(
            "GDS010 actual actor blocks={:?} operations={:?}",
            f.blocks, f.instructions
        );
    }
    for (worker, target, call) in [
        (caller, outer_worker, outer.expression()),
        (outer_worker, inner_worker, inner.expression()),
    ] {
        let row = only(worker.instructions.iter().filter(|row| row.origin == Origin::Source(span(call))
            && matches!(row.operation, Operation::DirectCall { callee, .. } if callee == target.id)));
        let Operation::DirectCall {
            receiver: Some(entity),
            ref arguments,
            ..
        } = row.operation
        else {
            panic!("actual concrete member dispatch");
        };
        assert!(arguments.is_empty());
        assert!(matches!(
            worker.entity(entity).unwrap().ty,
            EntityType::Loan {
                kind: LoanKind::Shared,
                ..
            }
        ));
        println!(
            "GDS010 actual source dispatch {:?} -> {:?} receiver={entity:?} row={row:?}",
            worker.id(),
            target.id()
        );
    }
    inspect_loan_tape(
        outer_worker,
        inner_worker,
        operand_span,
        span(inner.expression()),
    );
    println!(
        "GDS010 rooted={rooted} SSA/LLVM verified; native execution not run (expected stdout 3 newline)"
    );
}

fn inspect_loan_tape(worker: &Function, target: &Function, operand_span: Span, call_span: Span) {
    let entry = worker.block(worker.entry_block().unwrap()).unwrap();
    let [EntityId::Loan(parent)] = entry.parameters.as_slice() else {
        panic!("exact incoming Shared receiver");
    };
    assert!(matches!(
        worker.entity(EntityId::Loan(*parent)).unwrap().ty,
        EntityType::Loan {
            kind: LoanKind::Shared,
            ..
        }
    ));
    // Only certify the straight-line tape if it is what was actually emitted.
    let [block] = worker.blocks.as_slice() else {
        println!("GDS010 alternate emitted CFG; parent={parent:?}; no linear tape claim");
        return;
    };
    let ops = block
        .instructions
        .iter()
        .map(|id| worker.instruction(*id).unwrap())
        .collect::<Vec<_>>();
    let children = ops
        .iter()
        .enumerate()
        .filter_map(
            |(index, row)| match (&row.operation, row.results.as_slice()) {
                (Operation::SharedHeapFieldLoan { base, field: 0 }, [EntityId::Loan(child)])
                    if *base == *parent && row.origin == Origin::Source(operand_span) =>
                {
                    Some((index, *child))
                }
                _ => None,
            },
        )
        .collect::<Vec<_>>();
    let [(field_at, child)] = children.as_slice() else {
        println!(
            "GDS010 actual parent={parent:?} field children={children:?}; no direct child tape claim"
        );
        return;
    };
    assert_ne!(parent, child);
    let (call_at, call) = only(ops.iter().enumerate().filter(|(_, row)| row.origin == Origin::Source(call_span)
        && matches!(row.operation, Operation::DirectCall { callee, receiver: Some(EntityId::Loan(actual)), .. } if callee == target.id && actual == *child)));
    let (end_at, _) = only(
        ops.iter()
            .enumerate()
            .filter(|(_, row)| row.operation == Operation::BorrowEnd { loan: *child }),
    );
    assert!(*field_at < call_at && call_at < end_at);
    assert!(ops.iter().all(
        |row| row.operation != (Operation::BorrowEnd { loan: *parent })
            && !matches!(row.operation, Operation::Drop { .. })
    ));
    let [EntityId::Value(result)] = call.results.as_slice() else {
        panic!("actual scalar call result");
    };
    assert!(
        matches!(&block.terminator.as_ref().unwrap().kind, TerminatorKind::Return { values } if values.as_slice() == [*result])
    );
    println!(
        "GDS010 actual direct child tape parent={parent:?} child={child:?} field={field_at} call={call_at} end={end_at} returned={result:?}; incoming parent retained, no local Drop"
    );
}

#[test]
#[ignore = "G-DS-010 actual generic borrowed heap-field receiver route observation"]
fn gds010_borrowed_generic_field_receiver_memory() {
    inspect(false);
}

#[test]
#[ignore = "G-DS-010 actual generic borrowed heap-field receiver route observation"]
fn gds010_borrowed_generic_field_receiver_rooted() {
    inspect(true);
}
