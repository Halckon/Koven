//! TM07-N: observe lawful scalar substitutions at the existing named String
//! loan boundary. SPEC-0341's Complete3 receipt is deliberately Int/Unit-only.
//! No new admission or receipt is required by these diagnostic selectors.
use crate::ssa::{
    model::{
        EntityId, EntityType, FunctionId, LoanKind, Operation, Origin, Program, SsaTypeKind,
        TerminatorKind,
    },
    refine::{named_receipt, route_gate_trace},
    unit_lower::{compatibility_census::observe, lower_scalar_unit_with_entry},
    unit_lower_test_support::{analyze, parsed},
    verify::verify_program,
};
use lang_frontend::{
    name_resolution::{SourceUnitInput, SymbolKind},
    ownership_checking::{
        OwnershipBindingKind, UnitCallArgumentOwnershipKind, UnitDropPoint, UnitDropTarget,
        UnitLoanTarget,
    },
    source::{SourceMap, Span},
    type_checking::{
        BuiltinType, ExpressionCategory, ParameterMode, UnitCallTarget, UnitItemId,
        standard_environments,
    },
};

const BASE: &str = "fun inspect(value: String): Int = if (true) 1 else 0\nfun run(own source: String): Unit { inspect(source) }";

fn check(long: bool, rooted: bool) {
    let (signature, builtin, expected) = if long {
        (
            "Long = if (true) 1L else 0L",
            BuiltinType::Long,
            SsaTypeKind::Integer {
                bits: 64,
                signed: true,
            },
        )
    } else {
        (
            "Float = if (true) 1.0f else 0.0f",
            BuiltinType::Float,
            SsaTypeKind::Float32,
        )
    };
    let text = BASE.replace("Int = if (true) 1 else 0", signature);
    assert_ne!(text, BASE);
    let layout = if rooted { "rooted" } else { "memory" };
    let mut sources = SourceMap::new();
    let (sid, file) = parsed(&mut sources, "tm07-named.ko", &text);
    assert_eq!(sources.source_text(sid), Ok(text.as_str()));
    let input = if rooted {
        SourceUnitInput::new("root", "tm07-named.ko", sid, &file)
    } else {
        SourceUnitInput::memory_document(sid, &file)
    };
    let inputs = [input];
    let (env, types) = standard_environments();
    let (names, typed, owned) = analyze(&sources, &inputs, &env, &types);
    let index = names.names().index();
    let authored = |name| {
        let [row] = index
            .declarations()
            .iter()
            .filter(|row| {
                row.name() == name
                    && row.kind() == SymbolKind::Function
                    && row.name_span().source_id() == sid
                    && file.roots().contains(&row.root())
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual authored {name}")
        };
        let span = file.ast().items().get(row.root()).unwrap().span();
        (row, span)
    };
    let (run, caller_span) = authored("run");
    let (inspect, callee_span) = authored("inspect");
    assert_eq!(run.source_unit(), inspect.source_unit());
    let raw = typed.types();
    let concrete = raw.types().builtin(builtin).unwrap();
    let [call] = raw
        .calls()
        .iter()
        .filter(|row| row.target() == UnitCallTarget::Declaration(inspect.id()))
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual inspect call")
    };
    assert_eq!(call.return_type(), concrete);
    let call_id = call.expression();
    assert_eq!(call_id.source_unit(), run.source_unit());
    let string = raw.types().builtin(BuiltinType::String).unwrap();
    let [argument] = call.arguments() else {
        panic!("one actual argument descriptor")
    };
    assert_eq!(argument.mode(), ParameterMode::Borrow);
    assert_eq!(argument.category(), ExpressionCategory::Place);
    assert_eq!(argument.parameter_type(), string);
    let call_span = file
        .ast()
        .expressions()
        .get(call_id.expression())
        .unwrap()
        .span();
    assert_eq!(sources.slice(call_span), Ok("inspect(source)"));
    let run_sig = raw
        .signatures()
        .declaration(run.id())
        .unwrap()
        .callable()
        .unwrap();
    let [formal] = run_sig.parameters() else {
        panic!("one actual owned formal")
    };
    let root = formal.symbol().unwrap();
    assert_eq!(root.source_unit(), run.source_unit());
    assert_eq!(formal.ty(), string);
    assert_eq!(formal.mode(), ParameterMode::Value);
    let product = owned.ownership();
    assert_eq!(
        product.binding_kind(root),
        Some(OwnershipBindingKind::Owned)
    );
    let [loan] = product.loans_ending_at(call_id).collect::<Vec<_>>()[..] else {
        panic!("one actual Shared argument loan")
    };
    assert_eq!(
        loan.kind(),
        lang_frontend::ownership_checking::LoanKind::Shared
    );
    assert!(matches!(loan.target(), UnitLoanTarget::Place(p) if p.is_root() && p.root() == root));
    assert_eq!(loan.end_span(), call_span);
    let [contract] = product
        .call_argument_contracts_for(call_id)
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual ownership argument contract")
    };
    assert_eq!(contract.argument(), loan.argument());
    assert_eq!(contract.category(), ExpressionCategory::Place);
    assert_eq!(contract.kind(), UnitCallArgumentOwnershipKind::SharedLoan);
    assert_eq!(contract.parameter_type(), string);
    assert_eq!(contract.argument_span(), loan.begin_span());
    assert_eq!(contract.call_span(), call_span);
    assert_eq!(sources.slice(loan.begin_span()), Ok("source"));
    let point = UnitDropPoint::CallReturn(call_id);
    let [end] = product
        .direct_call_loan_ends()
        .iter()
        .filter(|row| row.point() == point)
        .collect::<Vec<_>>()[..]
    else {
        panic!("one exact actual End")
    };
    assert_eq!(end.loan(), loan);
    assert_eq!(end.preceding_drops(), 0);
    assert_eq!(end.preceding_call_loan_ends(), 0);
    let [drop] = product
        .drops()
        .iter()
        .filter(|row| row.target() == UnitDropTarget::Named(root))
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual formal retirement")
    };
    assert_eq!(drop.point(), point);
    assert_eq!(sources.slice(drop.value_origin()), Ok("source"));
    let caller_item = UnitItemId::new(run.source_unit(), run.root());
    let regions = product
        .loan_action_observations()
        .iter()
        .flat_map(|o| o.regions())
        .filter(|r| r.protocol_version() == 3 && r.callable() == Some(caller_item))
        .map(|r| r.coverage())
        .collect::<Vec<_>>();
    println!(
        "TM07-N {builtin:?}/{layout}: FE clean; actual root={root:?} loan={loan:?} End={end:?} Drop={drop:?}; protocol3={regions:?} (empty=absent)"
    );
    let (((result, routes), receipts), visited) =
        route_gate_trace::observe_partial(&[caller_span, callee_span], || {
            named_receipt::observe(|| {
                observe(|| {
                    lower_scalar_unit_with_entry(
                        &sources,
                        &inputs,
                        &names,
                        &types,
                        &typed,
                        &owned,
                        run.id(),
                    )
                })
            })
        });
    println!(
        "TM07-N {builtin:?}/{layout}: route visited={visited}; completed={routes:?}; actual production named receipts={}",
        receipts.len()
    );
    let (program, entry) = match result {
        Ok(result) => result,
        Err(error) => {
            let span = error.span.expect("source-qualified first failure");
            assert!(inside(caller_span, span) || inside(callee_span, span));
            println!(
                "TM07-N {builtin:?}/{layout}: FIRST_REJECTION={error:?} source={:?}; SSA/LLVM/native not run",
                sources.slice(span)
            );
            return;
        }
    };
    verify_program(&program).unwrap();
    crate::llvm::render_verified_program(&program).unwrap();
    let identities = assert_physical(
        &program,
        entry,
        caller_span,
        callee_span,
        call_span,
        expected,
    );
    for (name, span) in [(identities.0, caller_span), (identities.1, callee_span)] {
        let key = (name, span.start(), span.end());
        let paths = routes
            .iter()
            .filter_map(|(&path, rows)| rows.contains(&key).then_some(path))
            .collect::<Vec<_>>();
        assert!(paths.len() <= 1, "ambiguous actual route: {paths:?}");
        println!(
            "TM07-N {builtin:?}/{layout}: actor={key:?}; route={paths:?} (empty=unclassified)"
        );
    }
    println!(
        "TM07-N {builtin:?}/{layout}: SSA_LLVM_VERIFIED, exact Shared loan End then owner Drop; native not run; no claim of new receipt admission"
    );
}

fn inside(scope: Span, span: Span) -> bool {
    scope.source_id() == span.source_id()
        && scope.start() <= span.start()
        && span.end() <= scope.end()
}

fn assert_physical(
    program: &Program,
    entry: FunctionId,
    caller_span: Span,
    callee_span: Span,
    call_span: Span,
    expected: SsaTypeKind,
) -> (String, String) {
    let module = program.module(entry.module()).unwrap();
    let caller = module.function(entry).unwrap();
    assert_eq!(caller.origin, Origin::Source(caller_span));
    let [callee] = module
        .functions
        .iter()
        .filter(|f| f.origin == Origin::Source(callee_span))
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual callee FID")
    };
    assert_ne!(callee.id(), entry);
    let [block] = caller.blocks.as_slice() else {
        panic!("one caller block")
    };
    let [EntityId::Value(owner)] = block.parameters.as_slice() else {
        panic!("one owner")
    };
    let EntityType::Value(string_ty) = caller.entity(EntityId::Value(*owner)).unwrap().ty else {
        panic!("owned String formal")
    };
    assert_eq!(module.type_kind(string_ty), Some(&SsaTypeKind::StringOwner));
    let [EntityId::Loan(incoming)] = callee
        .block(callee.entry_block().unwrap())
        .unwrap()
        .parameters
        .as_slice()
    else {
        panic!("actual callee incoming Shared String")
    };
    let shared_string = EntityType::Loan {
        kind: LoanKind::Shared,
        target: string_ty,
    };
    assert_eq!(
        callee.entity(EntityId::Loan(*incoming)).unwrap().ty,
        shared_string
    );
    let [root, begin, call, end, drop] = block
        .instructions
        .iter()
        .map(|id| caller.instruction(*id).unwrap())
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual named loan lifecycle")
    };
    let [EntityId::Place(place)] = root.results.as_slice() else {
        panic!("one root place")
    };
    let [EntityId::Loan(loan)] = begin.results.as_slice() else {
        panic!("one Shared loan")
    };
    assert_eq!(root.operation, Operation::RootPlace { owner: *owner });
    assert_eq!(
        caller.entity(EntityId::Loan(*loan)).unwrap().ty,
        shared_string
    );
    assert_eq!(
        begin.operation,
        Operation::BorrowBegin {
            place: *place,
            kind: LoanKind::Shared
        }
    );
    assert_eq!(call.origin, Origin::Source(call_span));
    assert!(
        matches!(&call.operation, Operation::DirectCall { callee: target, receiver: None, arguments } if *target == callee.id() && arguments == &[EntityId::Loan(*loan)])
    );
    let [EntityId::Value(result)] = call.results.as_slice() else {
        panic!("one scalar return")
    };
    let [result_ty] = callee.return_types.as_slice() else {
        panic!("one callee result type")
    };
    assert_eq!(module.type_kind(*result_ty), Some(&expected));
    assert_eq!(
        caller
            .entity(EntityId::Value(*result))
            .unwrap()
            .ty
            .semantic_type(),
        *result_ty
    );
    assert_eq!(end.operation, Operation::BorrowEnd { loan: *loan });
    assert_eq!(drop.operation, Operation::Drop { owner: *owner });
    assert!(
        matches!(&block.terminator.as_ref().unwrap().kind, TerminatorKind::Return { values } if values.is_empty())
    );
    (caller.name.clone(), callee.name.clone())
}

macro_rules! probe {
    ($name:ident, $long:expr, $rooted:expr) => {
        #[test]
        #[ignore = "TM07-N ordinary numeric result census only; no receipt/route admission or native execution"]
        fn $name() { check($long, $rooted); }
    };
}
probe!(tm07_named_long_memory, true, false);
probe!(tm07_named_long_rooted, true, true);
probe!(tm07_named_float_memory, false, false);
probe!(tm07_named_float_rooted, false, true);
