//! TM-X02/R02b actual Long companion route, not a new production contract.
use super::*;
use crate::ssa::{
    model::{
        ComparisonOperator, Function, Instruction, PlaceAccess, SsaTypeId, SsaTypeKind, ValueId,
    },
    refine::route_gate_trace,
    refine_subset_tests::from_same_producer,
};
use lang_frontend::{
    name_resolution::{Namespace, UnitReferenceTarget},
    parser::Expression,
    source::Span,
    type_checking::{
        BuiltinType, CallableResultSource, UnitCallTarget, UnitCallableTarget,
        UnitConstructionTarget,
    },
};

#[test]
#[ignore = "TM-X02 exact Long companion memory route diagnostic; native not inferred"]
fn tm_x02_long_companion_memory() {
    inspect(false);
}
#[test]
#[ignore = "TM-X02 exact Long companion rooted route diagnostic; native not inferred"]
fn tm_x02_long_companion_rooted() {
    inspect(true);
}

fn only<T>(mut rows: impl Iterator<Item = T>) -> T {
    let row = rows.next().expect("one actual row");
    assert!(rows.next().is_none(), "duplicate actual row");
    row
}

fn inspect(rooted: bool) {
    // Preserve the exact original p28 source apart from one field type and
    // its two typed literals. Never use the unrelated V1 free factory case.
    for original in ["x: Int", "P(0)", "p.x == 0"] {
        assert_eq!(ORIGINAL.matches(original).count(), 1);
    }
    let text = ORIGINAL
        .replace("x: Int", "x: Long")
        .replace("P(0)", "P(0L)")
        .replace("p.x == 0", "p.x == 0L");
    assert_eq!(
        text.replace("x: Long", "x: Int")
            .replace("P(0L)", "P(0)")
            .replace("p.x == 0L", "p.x == 0"),
        ORIGINAL
    );
    println!("TM-X02 rooted={rooted} exact source={text:?}");
    let unit = if rooted {
        UnitSource::analyze_rooted("p28_companion.ko", &text)
    } else {
        UnitSource::analyze("p28_companion.ko", &text)
    }
    .expect("ordinary source FE; report actual diagnostic on failure");
    unit.assert_frontend_clean();
    let parsed = unit.parsed();
    let ast = parsed.ast();
    let names = unit.names().names();
    let typed = unit.types();
    assert_eq!(
        unit.sources().source_text(parsed.source_id()),
        Ok(text.as_str())
    );
    let owner = unit.declaration("P", SymbolKind::Classifier);
    let caller_decl = unit.declaration("main", SymbolKind::Function);
    let caller_span = unit.declaration_span(caller_decl);
    let row = &names.index().declarations()[owner.index()];
    let source = row.source_unit();
    let nominal = typed
        .signatures()
        .declaration(owner)
        .unwrap()
        .nominal()
        .unwrap();
    assert_eq!(nominal.declaration(), owner);
    let [field] = nominal.fields() else {
        panic!("one actual field")
    };
    let long = typed.types().builtin(BuiltinType::Long).unwrap();
    assert_eq!(field.ty(), long);
    assert_eq!(field.symbol().source_unit(), source);
    let [member] = nominal.companion_members() else {
        panic!("one actual authored companion member")
    };
    let UnitCallableTarget::Symbol(symbol) = member.target() else {
        panic!("companion function symbol")
    };
    assert_eq!(symbol.source_unit(), source);
    assert_eq!(member.return_type(), nominal.ty());
    assert_eq!(member.result_source(), CallableResultSource::Owned);
    assert!(member.receiver().is_none() && member.parameters().is_empty());
    let Item::Classifier(classifier) = ast.items().get(row.root()).unwrap().payload() else {
        panic!("actual owner classifier")
    };
    let companion = only(
        classifier
            .body
            .as_ref()
            .unwrap()
            .members
            .iter()
            .filter_map(|member| match ast.items().get(*member).unwrap().payload() {
                Item::Companion(companion) => Some(companion),
                _ => None,
            }),
    );
    let factory = only(companion.body.members.iter().filter_map(|member| {
        let node = ast.items().get(*member).unwrap();
        matches!(node.payload(), Item::Function { .. }).then_some(node.span())
    }));
    assert_eq!(factory.source_id(), parsed.source_id());
    assert_eq!(unit.sources().slice(factory), Ok("fun origin(): P = P(0L)"));
    let call = only(
        typed
            .calls()
            .iter()
            .filter(|call| call.target() == UnitCallTarget::Symbol(symbol)),
    );
    assert_eq!(call.expression().source_unit(), source);
    assert_eq!(call.return_type(), nominal.ty());
    assert_eq!(call.result_source(), CallableResultSource::Owned);
    assert!(call.receiver().is_none() && call.arguments().is_empty());
    let call_node = ast
        .expressions()
        .get(call.expression().expression())
        .unwrap();
    assert_eq!(unit.sources().slice(call_node.span()), Ok("P.origin()"));
    let Expression::Call { callee, .. } = call_node.payload() else {
        panic!("actual direct static call")
    };
    let Expression::Member {
        receiver,
        safe: false,
        ..
    } = ast.expressions().get(*callee).unwrap().payload()
    else {
        panic!("actual companion qualifier")
    };
    let qualifier = ast.expressions().get(*receiver).unwrap();
    let reference = only(
        names
            .references_at(source, qualifier.span())
            .iter()
            .filter(|r| r.namespace() == Some(Namespace::Type)),
    );
    assert_eq!(reference.source_unit(), source);
    assert_eq!(reference.target(), &UnitReferenceTarget::Declaration(owner));
    let construction = only(
        typed
            .constructions()
            .iter()
            .filter(|row| row.target() == UnitConstructionTarget::Nominal(owner)),
    );
    assert_eq!(construction.expression().source_unit(), source);
    assert_eq!(construction.result_type(), nominal.ty());
    let [argument] = construction.arguments() else {
        panic!("exact constructor arg")
    };
    assert_eq!(argument.argument().source_unit(), source);
    assert_eq!(typed.expression_type(argument.argument()), Some(long));
    let argument_span = ast
        .expressions()
        .get(argument.argument().expression())
        .unwrap()
        .span();
    assert_eq!(unit.sources().slice(argument_span), Ok("0L"));
    let projection = only(
        typed
            .aggregate_projections()
            .iter()
            .filter(|row| row.field() == field.symbol()),
    );
    assert_eq!(projection.ty(), long);
    assert_eq!(projection.expression().source_unit(), source);
    let field_span = ast
        .expressions()
        .get(projection.expression().expression())
        .unwrap()
        .span();
    assert_eq!(unit.sources().slice(field_span), Ok("p.x"));
    assert!(unit.ownership().call_site_was_entered(call.expression()));
    assert_eq!(
        unit.ownership().call_may_dispatch(call.expression()),
        Some(true)
    );
    println!(
        "TM-X02 FE actual owner={owner:?} member={symbol:?} call={call:?} construction={construction:?} projection={projection:?}"
    );
    let ((lowered, routes), visited) =
        route_gate_trace::observe_partial(&[factory, caller_span], || {
            observe(|| unit.lower_entry(caller_decl))
        });
    let (program, entry) = match lowered {
        Ok(result) => result,
        Err(error) => {
            println!(
                "TM-X02 rooted={rooted} FIRST LOWER ERROR={error:?} source={:?} visited={visited} completed={routes:?}; SSA/LLVM/native NOT REACHED; diagnostic only",
                error.span.map(|span| unit.sources().slice(span))
            );
            panic!("previously successful ordinary Long companion lowering rejected");
        }
    };
    crate::ssa::verify::verify_program(&program).expect("actual ordinary SSA");
    crate::llvm::render_verified_program_with_entry(&program, entry).expect("actual ordinary LLVM");
    let module = program.module(entry.module()).unwrap();
    let caller = module.function(entry).unwrap();
    assert_eq!(caller.origin, Origin::Source(caller_span));
    let worker = only(
        module
            .functions
            .iter()
            .filter(|f| f.origin == Origin::Source(factory)),
    );
    assert_ne!(worker.id(), entry);
    let route = |actor: &Function| {
        let span = actor.origin.span();
        let key = (actor.name.clone(), span.start(), span.end());
        let chosen = only(
            routes
                .iter()
                .filter_map(|(&route, entries)| entries.contains(&key).then_some(route)),
        );
        assert!(matches!(chosen, "refine" | "compatibility"));
        chosen
    };
    let caller_route = route(caller);
    for actor in [worker, caller] {
        let span = actor.origin.span();
        let chosen = route(actor);
        println!(
            "TM-X02 actual actor {:?} route={chosen}, span={span:?}",
            actor.id()
        );
        for block in &actor.blocks {
            println!("TM-X02 block={block:?}");
        }
        for instruction in &actor.instructions {
            println!("TM-X02 instruction={instruction:?}");
        }
    }
    println!(
        "TM-X02 rooted={rooted} completed ordinary SSA/LLVM; native not run; physical identity check next"
    );
    let call_instruction = only(caller.instructions.iter().filter(
        |row| matches!(row.operation, Operation::DirectCall {callee, ..} if callee==worker.id()),
    ));
    assert_eq!(call_instruction.origin, Origin::Source(call_node.span()));
    let Operation::DirectCall {
        receiver: None,
        arguments,
        ..
    } = &call_instruction.operation
    else {
        panic!("exact selected member has no receiver")
    };
    assert!(arguments.is_empty());
    let [EntityId::Value(actual)] = call_instruction.results.as_slice() else {
        panic!("actual returned owner")
    };
    let allocation = only(
        worker
            .instructions
            .iter()
            .filter(|row| matches!(row.operation, Operation::HeapAllocate { .. })),
    );
    let Operation::HeapAllocate {
        payload,
        owner: owner_ty,
    } = allocation.operation
    else {
        unreachable!()
    };
    let [EntityId::Value(allocated)] = allocation.results.as_slice() else {
        panic!("actual heap owner")
    };
    assert_eq!(worker.return_types.as_slice(), [owner_ty]);
    assert_eq!(
        caller
            .entity(EntityId::Value(*actual))
            .unwrap()
            .ty
            .semantic_type(),
        owner_ty
    );
    let aggregate = only(
        worker
            .instructions
            .iter()
            .filter(|row| row.results == [EntityId::Value(payload)]),
    );
    let Operation::AggregateConstruct { fields, .. } = &aggregate.operation else {
        panic!("actual heap payload")
    };
    let [value] = fields.as_slice() else {
        panic!("one field")
    };
    let literal = only(
        worker
            .instructions
            .iter()
            .filter(|row| row.results == [EntityId::Value(*value)]),
    );
    assert_eq!(
        literal.operation,
        Operation::Constant(ScalarConstant::Integer(0))
    );
    assert_eq!(unit.sources().slice(literal.origin.span()), Ok("0L"));
    let field_ty = worker
        .entity(EntityId::Value(*value))
        .unwrap()
        .ty
        .semantic_type();
    assert_eq!(
        module.type_kind(field_ty),
        Some(&SsaTypeKind::Integer {
            bits: 64,
            signed: true
        })
    );
    assert!(
        matches!(&worker.block(allocation.block).unwrap().terminator.as_ref().unwrap().kind, TerminatorKind::Return { values } if values.as_slice()==[*allocated])
    );
    assert!(
        worker
            .instructions
            .iter()
            .all(|r| !matches!(r.operation, Operation::Drop { .. }))
    );
    if caller_route == "compatibility" {
        assert_eq!(
            route(worker),
            "compatibility",
            "only the observed C/C pair has this diagnostic oracle"
        );
        assert_compatibility_field_read(
            caller,
            call_instruction,
            *actual,
            field_ty,
            field_span,
            unit.sources(),
        );
        println!(
            "TM-X02 rooted={rooted} physical i64 Compatibility owner/allocation/call/place read/drop verified; Refine and native not certified"
        );
        return;
    }
    // Refine must retain the actual Shared receiver and ordered End, not a
    // Compatibility place-read substitute.
    let root = only(
        caller
            .instructions
            .iter()
            .filter(|row| row.operation == Operation::RootPlace { owner: *actual }),
    );
    let [EntityId::Place(place)] = root.results.as_slice() else {
        panic!("actual owner storage")
    };
    let borrow = only(caller.instructions.iter().filter(|row| {
        row.operation
            == Operation::BorrowBegin {
                place: *place,
                kind: LoanKind::Shared,
            }
    }));
    let [EntityId::Loan(loan)] = borrow.results.as_slice() else {
        panic!("actual Shared receiver")
    };
    let read = only(caller.instructions.iter().filter(|row| {
        row.operation
            == Operation::HeapFieldRead {
                receiver: *loan,
                field: 0,
            }
    }));
    let [EntityId::Value(read_value)] = read.results.as_slice() else {
        panic!("actual Long field result")
    };
    assert_eq!(
        caller
            .entity(EntityId::Value(*read_value))
            .unwrap()
            .ty
            .semantic_type(),
        field_ty
    );
    let end = only(
        caller
            .instructions
            .iter()
            .filter(|r| r.operation == Operation::BorrowEnd { loan: *loan }),
    );
    assert_eq!(read.block, borrow.block);
    assert_eq!(read.block, end.block);
    let block = caller.block(read.block).unwrap();
    let pos = |id| {
        block
            .instructions
            .iter()
            .position(|&row| row == id)
            .unwrap()
    };
    assert!(pos(borrow.id) < pos(read.id) && pos(read.id) < pos(end.id));
    let same_owner = |v: ValueId| {
        if from_same_producer(caller, EntityId::Value(v), EntityId::Value(*actual)) {
            return true;
        }
        caller.instructions.iter().any(|row| {
            let [result @ EntityId::Value(_)] = row.results.as_slice() else {
                return false;
            };
            matches!(row.operation, Operation::RootPlaceTake { owner, place: actual_place }
                if from_same_producer(caller,EntityId::Place(actual_place),EntityId::Place(*place))
                    && from_same_producer(caller,EntityId::Value(owner),EntityId::Value(*actual)))
                && from_same_producer(caller, EntityId::Value(v), *result)
        })
    };
    assert_owner_retirement(caller, end, same_owner);
    println!(
        "TM-X02 rooted={rooted} physical i64 owner/allocation/call/field/End/drop verified; native not run"
    );
}

/// The observed Compatibility caller uses a direct place read, not a created
/// Shared loan. Authenticate the exact same owner and field before retiring it.
fn assert_compatibility_field_read(
    caller: &Function,
    call: &Instruction,
    owner: ValueId,
    field_ty: SsaTypeId,
    span: Span,
    sources: &lang_frontend::source::SourceMap,
) {
    let payload = only(
        caller
            .instructions
            .iter()
            .filter(|row| row.operation == Operation::HeapPayloadPlace { owner }),
    );
    let [EntityId::Place(payload_place)] = payload.results.as_slice() else {
        panic!("actual heap payload place")
    };
    let field = only(caller.instructions.iter().filter(|row| {
        row.operation
            == Operation::FieldPlace {
                base: *payload_place,
                field: 0,
            }
    }));
    let [EntityId::Place(field_place)] = field.results.as_slice() else {
        panic!("actual field zero place")
    };
    let read = only(caller.instructions.iter().filter(|row| {
        row.operation
            == Operation::Read {
                source: PlaceAccess::Place(*field_place),
            }
    }));
    let [EntityId::Value(read_value)] = read.results.as_slice() else {
        panic!("actual Long field result")
    };
    for row in [payload, field, read] {
        assert_eq!(row.origin, Origin::Source(span));
    }
    assert_eq!(sources.slice(span), Ok("p.x"));
    let ty = |value| {
        caller
            .entity(EntityId::Value(value))
            .unwrap()
            .ty
            .semantic_type()
    };
    assert_eq!(ty(*read_value), field_ty);
    assert!(
        !caller.instructions.iter().any(|row| matches!(row.operation,
            Operation::RootPlace { owner: actual } if actual == owner
        ) || matches!(row.operation, Operation::BorrowBegin { place, .. }
        if place == *payload_place || place == *field_place))
    );
    let compare = only(caller.instructions.iter().filter(|row| {
        matches!(row.operation, Operation::Compare { operator: ComparisonOperator::Equal, left, .. }
            if left == *read_value)
    }));
    let Operation::Compare { right, .. } = compare.operation else {
        unreachable!()
    };
    assert_eq!(ty(right), field_ty);
    let zero = only(
        caller
            .instructions
            .iter()
            .filter(|row| row.results == [EntityId::Value(right)]),
    );
    assert_eq!(
        zero.operation,
        Operation::Constant(ScalarConstant::Integer(0))
    );
    assert_eq!(sources.slice(zero.origin.span()), Ok("0L"));
    assert_eq!(sources.slice(compare.origin.span()), Ok("p.x == 0L"));
    let [EntityId::Value(predicate)] = compare.results.as_slice() else {
        panic!("actual comparison predicate")
    };
    let same_owner =
        |value| from_same_producer(caller, EntityId::Value(value), EntityId::Value(owner));
    let drop = only(
        caller
            .instructions
            .iter()
            .filter(|row| matches!(row.operation, Operation::Drop { owner } if same_owner(owner))),
    );
    let block = caller.block(call.block).unwrap();
    let pos = |row: &Instruction| {
        assert_eq!(row.block, call.block);
        block
            .instructions
            .iter()
            .position(|&id| id == row.id)
            .unwrap()
    };
    for pair in [call, payload, field, read, drop, zero, compare].windows(2) {
        assert!(
            pos(pair[0]) < pos(pair[1]),
            "actual Compatibility read and cleanup order"
        );
    }
    assert!(matches!(&block.terminator.as_ref().unwrap().kind,
        TerminatorKind::Conditional { condition, .. } if condition == predicate));
    assert_owner_retirement(caller, read, same_owner);
}

fn assert_owner_retirement(
    caller: &Function,
    last_access: &Instruction,
    same_owner: impl Fn(ValueId) -> bool,
) {
    use std::collections::BTreeSet;
    let mut stack = vec![(
        caller.entry_block().unwrap(),
        false,
        0usize,
        BTreeSet::new(),
    )];
    let mut terminals = 0;
    while let Some((id, mut ended, mut retired, mut path)) = stack.pop() {
        assert!(path.insert(id), "closed original source has no loops");
        let block = caller.block(id).unwrap();
        for instruction in &block.instructions {
            let row = caller.instruction(*instruction).unwrap();
            if row.id == last_access.id {
                ended = true;
            }
            if let Operation::Drop { owner } = row.operation
                && same_owner(owner)
            {
                assert!(ended, "owner drop before actual field read or receiver End");
                retired += 1;
            }
        }
        let term = &block.terminator.as_ref().unwrap().kind;
        match term {
            TerminatorKind::Return { .. } => {
                assert!(ended);
                assert_eq!(retired, 1, "exact returned owner retired once per path");
                terminals += 1;
            }
            TerminatorKind::Branch(_) | TerminatorKind::Conditional { .. } => {
                for target in term.targets() {
                    stack.push((target, ended, retired, path.clone()));
                }
            }
            _ => panic!("unexpected original source exit {term:?}"),
        }
    }
    assert!(terminals > 0);
}
