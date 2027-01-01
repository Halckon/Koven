//! Unmeasured narrow SPEC-1387 sibling-place boundary; no ordinary admission.
use super::{UnitSource, observe};
use crate::ssa::{
    model::{EntityId, EntityType, LoanKind, Operation, Origin},
    refine::route_gate_trace::observe_partial,
    verify::verify_program,
};
use lang_frontend::{
    name_resolution::SymbolKind,
    ownership_checking::{LoanKind as SourceLoan, UnitCallArgumentOwnershipKind, UnitLoanTarget},
    source::Span,
    type_checking::{
        BuiltinType, ParameterMode, UnitAggregateProjectionReceiver, UnitCallTarget,
        UnitExpressionId, UnitTypeKind,
    },
};

// The archived SPEC describes the nested call but does not provide complete
// original code. This is a minimal representative, not the original V1 program.
// Existing narrowed_inout_field native positive and refusal fixtures are unchanged.
const SOURCE: &str = r#"package p
class P(val id: Int)
class H(val p: P, var k: Int)
fun make(n: Int): H? {
    if (n == 0) { return null }
    return H(P(n), n)
}
fun bump(inout k: Int): Int { k += 1; return k }
fun g(first: Int, second: Int): Int = first + second
fun f(n: Int): Int {
    val x = make(n)
    if (x == null) { return -1 }
    val result = g(x.p.id, bump(&x.k))
    return result * 10 + x.k
}
fun main(): Unit { if (f(3) == 74) { println("ok") } }
"#;

fn span(unit: &UnitSource, id: UnitExpressionId) -> Span {
    let [source] = unit.names().names().index().source_units() else {
        panic!("one authored source");
    };
    assert_eq!(source.id(), id.source_unit());
    unit.parsed()
        .ast()
        .expressions()
        .get(id.expression())
        .unwrap()
        .span()
}

fn inspect(rooted: bool) {
    let unit = if rooted {
        UnitSource::analyze_rooted("p/narrowed-sibling.ko", SOURCE)
    } else {
        UnitSource::analyze("p/narrowed-sibling.ko", SOURCE)
    };
    let unit = unit.unwrap_or_else(|error| {
        panic!("SPEC1387 actual frontend rejection rooted={rooted}: {error:?}")
    });
    unit.assert_frontend_clean();
    assert!(unit.ownership().deferred().is_empty());
    let typed = unit.types();
    let owned = unit.ownership();
    let f = unit.declaration("f", SymbolKind::Function);
    let g = unit.declaration("g", SymbolKind::Function);
    let bump = unit.declaration("bump", SymbolKind::Function);
    let f_span = unit.declaration_span(f);
    let call = |target| {
        let [call] = typed
            .calls()
            .iter()
            .filter(|call| {
                call.target() == UnitCallTarget::Declaration(target) && {
                    let actual = span(&unit, call.expression());
                    actual.source_id() == f_span.source_id()
                        && f_span.start() <= actual.start()
                        && actual.end() <= f_span.end()
                }
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one real call in the authored worker")
        };
        call
    };
    let outer = call(g);
    let inner = call(bump);
    let outer_span = span(&unit, outer.expression());
    let inner_span = span(&unit, inner.expression());
    assert_eq!(
        unit.sources().slice(outer_span),
        Ok("g(x.p.id, bump(&x.k))")
    );
    assert_eq!(unit.sources().slice(inner_span), Ok("bump(&x.k)"));
    let outer_args = outer.source_arguments(unit.parsed()).unwrap();
    let inner_args = inner.source_arguments(unit.parsed()).unwrap();
    let [shared, nested] = outer_args.as_slice() else {
        panic!("exact two outer operands")
    };
    let [exclusive] = inner_args.as_slice() else {
        panic!("one nested Inout argument")
    };
    let source = outer.expression().source_unit();
    let shared = UnitExpressionId::new(source, shared.value);
    let nested = UnitExpressionId::new(source, nested.value);
    let exclusive = UnitExpressionId::new(source, exclusive.value);
    assert_eq!(nested, inner.expression());
    assert_eq!(unit.sources().slice(span(&unit, shared)), Ok("x.p.id"));
    assert_eq!(unit.sources().slice(span(&unit, exclusive)), Ok("x.k"));
    for (descriptor, argument, mode, kind) in [
        (
            outer,
            shared,
            ParameterMode::Borrow,
            UnitCallArgumentOwnershipKind::SharedLoan,
        ),
        (
            inner,
            exclusive,
            ParameterMode::Inout,
            UnitCallArgumentOwnershipKind::ExclusiveLoan,
        ),
    ] {
        let [mapped] = descriptor
            .arguments()
            .iter()
            .filter(|row| row.argument_index() == 0)
            .collect::<Vec<_>>()[..]
        else {
            panic!("actual argument mapped to its first formal");
        };
        assert_eq!(mapped.parameter_index(), 0);
        assert_eq!(mapped.mode(), mode);
        assert_eq!(
            typed.types().get(mapped.parameter_type()),
            Some(&UnitTypeKind::Builtin(BuiltinType::Int))
        );
        let [contract] = owned
            .call_argument_contracts()
            .iter()
            .filter(|row| row.call() == descriptor.expression() && row.argument() == argument)
            .collect::<Vec<_>>()[..]
        else {
            panic!("exact actual source-qualified argument contract");
        };
        assert_eq!(contract.kind(), kind);
        assert_eq!(contract.parameter_type(), mapped.parameter_type());
        assert_eq!(contract.parameter_index(), 0);
        assert!(owned.call_argument_completed(argument));
        assert_eq!(owned.call_may_dispatch(descriptor.expression()), Some(true));
    }

    let projection = |expression| {
        let desc = typed
            .aggregate_projection(expression)
            .expect("exact typed field");
        let UnitAggregateProjectionReceiver::Expression(receiver) = desc.receiver() else {
            panic!("ordinary source expression receiver");
        };
        assert_eq!(receiver.source_unit(), source);
        (desc.field(), receiver)
    };
    let (id_field, p_receiver) = projection(shared);
    let (p_field, shared_root) = projection(p_receiver);
    let (k_field, exclusive_root) = projection(exclusive);
    assert_eq!(unit.sources().slice(span(&unit, p_receiver)), Ok("x.p"));
    for root in [shared_root, exclusive_root] {
        assert_eq!(unit.sources().slice(span(&unit, root)), Ok("x"));
    }
    let shared_proof = typed
        .non_null_use(shared_root)
        .expect("outer actual non-null proof");
    let exclusive_proof = typed
        .non_null_use(exclusive_root)
        .expect("nested actual non-null proof");
    assert_eq!(shared_proof.symbol(), exclusive_proof.symbol());
    assert_eq!(
        shared_proof.declared_type(),
        exclusive_proof.declared_type()
    );
    assert_eq!(
        shared_proof.narrowed_type(),
        exclusive_proof.narrowed_type()
    );
    assert_eq!(
        typed.types().get(shared_proof.declared_type()),
        Some(&UnitTypeKind::Nullable(shared_proof.narrowed_type()))
    );
    assert!(
        matches!(typed.types().get(shared_proof.narrowed_type()), Some(UnitTypeKind::Nominal { declaration, arguments }) if *declaration == unit.declaration("H", SymbolKind::Classifier) && arguments.is_empty())
    );

    let loan = |call, argument| {
        let [loan] = owned
            .loans()
            .iter()
            .filter(|l| l.call() == call && l.argument() == argument)
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual source loan");
        };
        loan
    };
    let shared_loan = loan(outer.expression(), shared);
    let exclusive_loan = loan(inner.expression(), exclusive);
    assert_eq!(shared_loan.kind(), SourceLoan::Shared);
    assert_eq!(exclusive_loan.kind(), SourceLoan::Exclusive);
    let (UnitLoanTarget::Place(shared_place), UnitLoanTarget::Place(exclusive_place)) =
        (shared_loan.target(), exclusive_loan.target())
    else {
        panic!("actual stable places, not temporary copies");
    };
    assert_eq!(shared_place.root(), shared_proof.symbol());
    assert!(
        owned.formed_owned_locals().contains(&shared_place.root()),
        "actual formed nullable local owner"
    );
    assert_eq!(exclusive_place.root(), shared_place.root());
    assert_eq!(
        shared_place.as_field_path(),
        Some([p_field, id_field].as_slice())
    );
    assert_eq!(exclusive_place.as_field_path(), Some([k_field].as_slice()));
    assert_ne!(p_field, k_field, "first differing field proves disjoint");
    assert_eq!(shared_loan.end_span(), outer_span);
    assert_eq!(exclusive_loan.end_span(), inner_span);
    assert!(shared_loan.begin_span().end() <= exclusive_loan.begin_span().start());
    assert!(inner_span.end() < outer_span.end());
    // end_span is a call source extent, not a physical loan-end event.
    println!(
        "SPEC1387 rooted={rooted} actual FE paths and call extents: shared={shared_loan:?} exclusive={exclusive_loan:?} proof={shared_proof:?}"
    );

    let entry = unit.declaration("main", SymbolKind::Function);
    let ((lowered, completed), visited) =
        observe_partial(&[f_span], || observe(|| unit.lower_entry(entry)));
    let (program, entry) = match lowered {
        Ok(value) => value,
        Err(error) => {
            println!(
                "SPEC1387 rooted={rooted} LOWERING-REJECTED actual={error:?} visited={visited} completed-partial={completed:?}"
            );
            return;
        }
    };
    verify_program(&program).expect("actual SSA must verify");
    crate::llvm::render_verified_program_with_entry(&program, entry)
        .expect("actual LLVM must verify");
    let module = program.module(entry.module()).unwrap();
    let actor = |declaration| {
        let original = unit.declaration_span(declaration);
        let [function] = module
            .functions
            .iter()
            .filter(|f| f.origin == Origin::Source(original))
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual authored actor");
        };
        let key = (function.name.clone(), original.start(), original.end());
        let paths = completed
            .iter()
            .filter_map(|(&path, rows)| rows.contains(&key).then_some(path))
            .collect::<Vec<_>>();
        let route = match paths.as_slice() {
            [] => "unclassified",
            [path] => *path,
            _ => panic!("ambiguous actual completed route for {key:?}: {paths:?}"),
        };
        println!(
            "SPEC1387 rooted={rooted} actual actor={:?} origin={original:?} route={route}",
            function.id()
        );
        function
    };
    let f = actor(f);
    let g = actor(g);
    let bump = actor(bump);
    let dispatch = |target, origin| {
        let [row] = f.instructions.iter().filter(|row| row.origin == Origin::Source(origin) && matches!(row.operation, Operation::DirectCall { callee, receiver: None, .. } if callee == target)).collect::<Vec<_>>()[..] else {
            panic!("actual source/FID direct dispatch");
        };
        row
    };
    let outer_call = dispatch(g.id(), outer_span);
    let inner_call = dispatch(bump.id(), inner_span);
    let Operation::DirectCall {
        arguments: outer_args,
        ..
    } = &outer_call.operation
    else {
        unreachable!()
    };
    let Operation::DirectCall {
        arguments: inner_args,
        ..
    } = &inner_call.operation
    else {
        unreachable!()
    };
    let [EntityId::Loan(outer_loan), EntityId::Loan(_)] = outer_args.as_slice() else {
        panic!("actual two Borrow parameters")
    };
    let [EntityId::Loan(inner_loan)] = inner_args.as_slice() else {
        panic!("actual Inout parameter")
    };
    assert!(matches!(
        f.entity(EntityId::Loan(*outer_loan)).unwrap().ty,
        EntityType::Loan {
            kind: LoanKind::Shared,
            ..
        }
    ));
    assert!(matches!(
        f.entity(EntityId::Loan(*inner_loan)).unwrap().ty,
        EntityType::Loan {
            kind: LoanKind::Exclusive,
            ..
        }
    ));
    // Certify the untransported straight-line tape when actually emitted.
    // A verifier-valid different CFG is recorded below for separate review.
    let rows = |loan| {
        let makers = f
            .instructions
            .iter()
            .filter(|row| row.results.contains(&EntityId::Loan(loan)))
            .collect::<Vec<_>>();
        let ends = f.instructions.iter().filter(|row| matches!(row.operation, Operation::BorrowEnd { loan: ended } if ended == loan)).collect::<Vec<_>>();
        match (makers.as_slice(), ends.as_slice()) {
            ([maker], [end]) => Some((*maker, *end)),
            _ => None,
        }
    };
    if let (Some((shared_begin, shared_end)), Some((exclusive_begin, exclusive_end))) =
        (rows(*outer_loan), rows(*inner_loan))
        && [
            shared_begin,
            exclusive_begin,
            exclusive_end,
            outer_call,
            shared_end,
        ]
        .iter()
        .all(|row| row.block == inner_call.block)
    {
        let tape = crate::ssa::borrow_memory_test_support::borrowed_cleanup_carrier::instructions(
            f,
            inner_call.block,
        )
        .unwrap();
        let index = |row: &crate::ssa::model::Instruction| {
            tape.iter().position(|actual| actual.id == row.id).unwrap()
        };
        assert!(index(shared_begin) < index(exclusive_begin));
        assert!(index(exclusive_begin) < index(inner_call));
        assert!(index(inner_call) < index(exclusive_end));
        assert!(index(exclusive_end) < index(outer_call));
        assert!(index(outer_call) < index(shared_end));
        println!(
            "SPEC1387 actual direct loan tape: Shared begins before Exclusive and lives through both dispatches; nested Exclusive ends before outer call"
        );
    } else {
        println!("SPEC1387 direct loan tape not established; inspect observed CFG");
    }
    // Observe the actual CFG, including transported loan identities. A different
    // valid layout must not be called a defect merely for not matching a guessed tape.
    println!(
        "SPEC1387 rooted={rooted} actual verified SSA/LLVM dispatch inner={:?} loan={inner_loan:?} outer={:?} loan={outer_loan:?}; physical CFG custody observed, not certified",
        inner_call.id, outer_call.id
    );
    println!(
        "SPEC1387 actual blocks={:?} instructions={:?}",
        f.blocks, f.instructions
    );
}

#[test]
#[ignore = "explicit SPEC1387 nested sibling loan diagnostic; no current route or success claimed"]
fn spec1387_nested_sibling_borrow_memory() {
    inspect(false)
}

#[test]
#[ignore = "explicit SPEC1387 nested sibling loan diagnostic; no current route or success claimed"]
fn spec1387_nested_sibling_borrow_rooted() {
    inspect(true)
}
