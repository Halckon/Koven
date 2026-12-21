//! Same-signature dispatches must preserve both the target and the moved owner.
use super::*;
use crate::{
    abi::{ArgumentAbi, CallResult, CallSitePlan, FnAbiPlan, ParamAbi, ResultAbi, ReturnOperand},
    ssa::{
        model::{
            EntityType, Function, FunctionId, Instruction, Module, Program, SsaTypeKind, ValueId,
        },
        range_lowering_tests::local_control::support::run_unmodified,
        unit_lower::lower_owned_unit_with_entry,
        verify::{VerifyErrorKind, verify_program},
    },
};
use lang_frontend::{
    ast::AstNode,
    name_resolution::{DeclarationId, UnitReferenceTarget},
    ownership_checking::{
        OwnedCompilationUnitView, UnitCallArgumentOwnershipKind, UnitValueDeliveryKind,
        owned_compilation_unit_view,
    },
    parser::{FunctionBody, FunctionForm, Item},
    source::Span,
    type_checking::{
        CallableResultSource, ParameterMode, UnitCallTarget, UnitStatementId, UnitTypeKind,
    },
};

const ENTRY: &str = r#"package app
import left.dispatch as fromLeft
import right.dispatch as fromRight

class Ticket(val id: Int) {
    deinit() { println("drop ${this.id}") }
}

fun main(): Unit {
    val a = Ticket(17)
    val b = Ticket(23)
    val left = fromLeft<Ticket>(a)
    val right = fromRight<Ticket>(b)
    println("first ${left.id}")
    println("last ${right.id}")
}
"#;

#[test]
fn same_basename_generic_calls_move_and_return_distinct_tickets() {
    let (environment, types) = standard_environments();
    for_each_abi01_order(ENTRY, |sources, order, providers| {
        let (names, typed, owned) = analyze(sources, order, &environment, &types);
        let unit =
            owned_compilation_unit_view(sources, order, &names, &types, &typed, &owned).unwrap();
        let main = declaration(&names, "app", "main");
        let (mut program, entry) = lower_owned_unit_with_entry(&unit, main).unwrap();
        let expected = deliveries(&unit, providers);
        check_exit(&unit, main);
        let ticket = declaration(&names, "app", "Ticket");
        let origin = names.names().index().declarations()[ticket.index()].name_span();
        let (actual, owner) = calls(&program, entry, origin);
        assert_eq!(actual, expected);
        run_unmodified(
            &program,
            entry,
            "abi01-tickets",
            b"left\nright\nfirst 17\nlast 23\ndrop 23\ndrop 17\n",
        );
        check_exchanges(&mut program, entry, origin, expected);
        check_early_drop(&mut program, entry, owner);
    });
}

#[test]
fn same_basename_generic_calls_reject_reading_the_moved_root() {
    use lang_frontend::{
        diagnostic::DiagnosticDetail,
        name_resolution::{index_compilation_unit, resolve_compilation_unit_names},
        ownership_checking::check_compilation_unit_ownership,
        type_checking::check_compilation_unit_types,
    };

    let (environment, types) = standard_environments();
    let bad = ENTRY.replace("left.id", "a.id");
    for_each_abi01_order(&bad, |sources, order, _| {
        let index = index_compilation_unit(sources, order).unwrap();
        let names = resolve_compilation_unit_names(sources, order, &index, &environment)
            .unwrap()
            .validate()
            .unwrap();
        let typed = check_compilation_unit_types(sources, order, &names, &types)
            .unwrap()
            .validate()
            .unwrap();
        let owned =
            check_compilation_unit_ownership(sources, order, &names, &types, &typed).unwrap();
        let [error] = owned.diagnostics() else {
            panic!("{:?}", owned.diagnostics())
        };
        assert_eq!(error.code().to_string(), "L0131");
        let source = error.primary_span().source_id();
        assert_eq!(sources.source_text(source), Ok(bad.as_str()));
        let read = bad.find("a.id").unwrap() + 2;
        assert_eq!(
            error.primary_span(),
            sources.span(source, read, read + 2).unwrap()
        );
        let argument = bad.find("(a)").unwrap() + 1;
        let moved = sources.span(source, argument, argument + 1).unwrap();
        assert!(error.details().iter().any(|detail| {
            matches!(detail, DiagnosticDetail::Label(label) if label.span() == moved)
        }));
        assert!(owned.validate().is_err());
    });
}

fn source_item<'a>(
    unit: &OwnedCompilationUnitView<'a, '_>,
    id: DeclarationId,
) -> &'a AstNode<Item> {
    let declaration = &unit.names().names().index().declarations()[id.index()];
    let source = declaration.name_span().source_id();
    let file = unit
        .inputs()
        .iter()
        .find(|i| i.source_id() == source)
        .unwrap();
    file.parsed().ast().items().get(declaration.root()).unwrap()
}

// Call site, selected declaration, and the actual allocation site plus payload.
type Delivery = (Span, Span, (Span, i128));

fn deliveries(unit: &OwnedCompilationUnitView<'_, '_>, providers: [SourceId; 2]) -> [Delivery; 2] {
    let names = unit.names().names();
    let facts = unit.ownership();
    let ticket = declaration(unit.names(), "app", "Ticket");
    let [a, b] = facts.value_deliveries() else {
        panic!("two actual move facts")
    };
    let expected = [
        (a, "fromLeft<Ticket>(a)", "left", providers[0], "a", 17),
        (b, "fromRight<Ticket>(b)", "right", providers[1], "b", 23),
    ];
    expected.map(|(fact, site, package, source, root, id)| {
        let mut contracts = facts.call_argument_contracts_for(fact.call());
        let contract = contracts.next().unwrap();
        assert!(contracts.next().is_none());
        assert_eq!(unit.sources().slice(contract.call_span()), Ok(site));
        assert_eq!(contract.kind(), UnitCallArgumentOwnershipKind::Value);
        assert_eq!(contract.argument(), fact.argument());
        assert_eq!(contract.argument_span(), fact.span());
        assert_eq!(contract.parameter_span(), fact.parameter_span());
        assert_eq!(fact.parameter_span().unwrap().source_id(), source);
        assert_eq!(fact.kind(), UnitValueDeliveryKind::Move);
        let place = fact.place().unwrap();
        assert!(place.is_root());
        let [reference] = names.references_at(fact.argument().source_unit(), fact.span()) else {
            panic!("one named argument")
        };
        assert_eq!(
            reference.target(),
            &UnitReferenceTarget::Symbol(place.root())
        );
        assert_eq!(unit.sources().slice(fact.span()), Ok(root));

        let dispatch = declaration(unit.names(), package, "dispatch");
        let call = unit.types().call(fact.call()).unwrap();
        assert_eq!(call.target(), UnitCallTarget::Declaration(dispatch));
        let [param] = call.arguments() else {
            panic!("one argument")
        };
        assert_eq!(param.mode(), ParameterMode::Value);
        assert_eq!(param.parameter_type(), contract.parameter_type());
        assert_eq!(
            call.instance().type_arguments(),
            [contract.parameter_type()]
        );
        assert_eq!(call.result_source(), CallableResultSource::Owned);
        assert_eq!(call.return_type(), contract.parameter_type());
        assert!(matches!(unit.types().types().get(call.return_type()),
            Some(UnitTypeKind::Nominal { declaration, .. }) if *declaration == ticket));

        let target = source_item(unit, dispatch).span();
        assert_eq!(target.source_id(), source);
        let app = contract.call_span().source_id();
        let entry = unit.sources().source_text(app).unwrap();
        let constructor = format!("Ticket({id})");
        let mut sites = entry.match_indices(&constructor);
        let (start, _) = sites.next().expect("source constructor");
        assert!(sites.next().is_none(), "unique constructor: {constructor}");
        let allocation = unit
            .sources()
            .span(app, start, start + constructor.len())
            .unwrap();
        (contract.call_span(), target, (allocation, id))
    })
}

fn check_exit(unit: &OwnedCompilationUnitView<'_, '_>, main: DeclarationId) {
    let names = unit.names().names();
    let Item::Function {
        form:
            FunctionForm::Explicit {
                body: FunctionBody::Block(body),
                ..
            },
        ..
    } = source_item(unit, main).payload()
    else {
        panic!("main block")
    };
    let source = names.index().declarations()[main.index()].source_unit();
    let end = UnitDropPoint::AfterStatement(UnitStatementId::new(source, *body));
    let mut drops = Vec::new();
    for fact in unit.ownership().drops() {
        if let UnitDropTarget::Named(symbol) = fact.target() {
            assert_eq!(symbol.source_unit(), source);
            let local = &names.source_units()[source.index()].resolution().symbols()
                [symbol.symbol().index()];
            assert_eq!(local.span(), fact.value_origin());
            assert_eq!(fact.point(), end);
            drops.push(local.name());
        }
    }
    assert_eq!(drops, ["right", "left"]);
}

fn ticket(caller: &Function, value: ValueId) -> (Span, i128) {
    let producer = |v| {
        let Definition::InstructionResult { instruction, .. } =
            caller.entity(EntityId::Value(v)).unwrap().definition
        else {
            panic!("value defined by caller")
        };
        caller.instruction(instruction).unwrap()
    };
    let allocation = producer(value);
    let Operation::HeapAllocate { payload, .. } = allocation.operation else {
        panic!("original allocation")
    };
    let Operation::AggregateConstruct { fields, .. } = &producer(payload).operation else {
        panic!("Ticket payload")
    };
    let [id] = fields[..] else {
        panic!("one field")
    };
    let Operation::Constant(ScalarConstant::Integer(id)) = producer(id).operation else {
        panic!("literal ID")
    };
    (allocation.origin.span(), id)
}

fn check_abi(
    module: &Module,
    target: &Function,
    caller: &Function,
    arguments: &[EntityId],
    result: ValueId,
    origin: Span,
) {
    let Ok(abi) = FnAbiPlan::koven_native(module, target) else {
        panic!("native ABI")
    };
    let ([ParamAbi::Value { entity, ty }], ResultAbi::Value(ret)) =
        (abi.parameters.as_slice(), abi.result)
    else {
        panic!("one value parameter and one owned result")
    };
    let [block] = target.blocks.as_slice() else {
        panic!("straight-line dispatch")
    };
    assert_eq!(block.parameters, [EntityId::Value(*entity)]);
    assert_eq!(*ty, ret);
    assert!(matches!(
        module.type_kind(ret),
        Some(SsaTypeKind::HeapOwner { boxed: false, .. })
    ));
    assert_eq!(module.type_origin(ret).unwrap().declaration, origin);
    assert!(module.deinit(ret).is_some());
    let term = &block.terminator.as_ref().unwrap().kind;
    assert!(matches!(abi.bind_return(term), Some(ReturnOperand::Value(v)) if v == *entity));
    let Ok(plan) = CallSitePlan::direct(&abi, arguments, &[result]) else {
        panic!("direct call")
    };
    assert!(
        matches!(plan.operands().next(), Some(Ok(ArgumentAbi::Value(v))) if arguments == [EntityId::Value(v)])
    );
    assert!(matches!(plan.result, CallResult::Value(v) if v == result));
    for value in [arguments[0], EntityId::Value(result)] {
        assert_eq!(caller.entity(value).unwrap().ty, EntityType::Value(ret));
    }
}

fn calls(program: &Program, entry: FunctionId, origin: Span) -> ([Delivery; 2], ValueId) {
    verify_program(program).unwrap();
    let module = program.module(entry.module()).unwrap();
    let caller = module.function(entry).unwrap();
    let [block] = caller.blocks.as_slice() else {
        panic!("straight-line main")
    };
    let mut calls = Vec::new();
    let mut returned = Vec::new();
    let mut dropped = Vec::new();
    let mut prints = 0;
    for &id in &block.instructions {
        let row = caller.instruction(id).unwrap();
        match &row.operation {
            Operation::DirectCall {
                callee,
                receiver,
                arguments,
            } => {
                let ([EntityId::Value(arg)], [EntityId::Value(out)]) =
                    (arguments.as_slice(), row.results.as_slice())
                else {
                    panic!("one input and one output")
                };
                assert!(receiver.is_none());
                let target = module.function(*callee).unwrap();
                check_abi(module, target, caller, arguments, *out, origin);
                calls.push((
                    row.origin.span(),
                    target.origin.span(),
                    ticket(caller, *arg),
                ));
                returned.push(*out);
            }
            Operation::PrintString { .. } => prints += 1,
            Operation::Drop { owner } if returned.contains(owner) => {
                assert_eq!(prints, 2, "both results observed before lexical cleanup");
                dropped.push(*owner);
            }
            _ => {}
        }
    }
    let [first, second] = returned[..] else {
        panic!("two returned owners")
    };
    assert_eq!(dropped, [second, first]);
    (calls.try_into().unwrap(), first)
}

fn check_exchanges(
    program: &mut Program,
    entry: FunctionId,
    origin: Span,
    expected: [Delivery; 2],
) {
    fn swap<T>(caller: &mut Function, field: fn(&mut Instruction) -> Option<&mut T>) {
        let mut fields = caller.instructions.iter_mut().filter_map(field);
        std::mem::swap(fields.next().unwrap(), fields.next().unwrap());
        assert!(fields.next().is_none());
    }

    fn swap_arguments(caller: &mut Function) {
        swap(caller, |row| match &mut row.operation {
            Operation::DirectCall { arguments, .. } => Some(arguments),
            _ => None,
        });
    }

    // All four changes remain well-typed. Restore each before injecting the next.
    let mut probe = |change: fn(&mut Function)| {
        let apply = |program: &mut Program| {
            let module = program.module_mut(entry.module()).unwrap();
            change(module.function_mut(entry).unwrap());
        };
        apply(program);
        let actual = calls(program, entry, origin).0;
        apply(program);
        actual
    };
    let [(a, left, first), (b, right, last)] = expected;
    let targets = probe(|caller| {
        swap(caller, |row| match &mut row.operation {
            Operation::DirectCall { callee, .. } => Some(callee),
            _ => None,
        });
    });
    assert_eq!(targets, [(a, right, first), (b, left, last)]);
    assert_eq!(probe(swap_arguments), [(a, left, last), (b, right, first)]);

    // Swapping the two payloads compensates for the argument swap in stdout.
    let compensated = probe(|caller| {
        swap_arguments(caller);
        swap(caller, |row| match &mut row.operation {
            Operation::Constant(ScalarConstant::Integer(value)) => Some(value),
            _ => None,
        });
    });
    let origins = probe(|caller| {
        swap(caller, |row| {
            matches!(row.operation, Operation::HeapAllocate { .. }).then_some(&mut row.origin)
        });
    });
    let ((first_site, first_id), (last_site, last_id)) = (first, last);
    let shifted = [
        (a, left, (last_site, first_id)),
        (b, right, (first_site, last_id)),
    ];
    assert_eq!(compensated, shifted);
    assert_eq!(origins, shifted);
}

// Move the first returned ticket's real cleanup before its first read.
fn check_early_drop(program: &mut Program, entry: FunctionId, owner: ValueId) {
    let module = program.module_mut(entry.module()).unwrap();
    let caller = module.function_mut(entry).unwrap();
    let block = &mut caller.blocks[0].instructions;
    let read = block
        .iter()
        .position(|id| caller.instructions[id.index()].operation == Operation::RootPlace { owner })
        .unwrap();
    let drop = block
        .iter()
        .position(|id| caller.instructions[id.index()].operation == Operation::Drop { owner })
        .unwrap();
    block[read..=drop].rotate_right(1);
    let errors = verify_program(program).unwrap_err();
    assert!(
        errors
            .errors
            .iter()
            .any(|e| e.kind == VerifyErrorKind::ValueUnavailable { value: owner }),
        "{errors:?}"
    );
}
