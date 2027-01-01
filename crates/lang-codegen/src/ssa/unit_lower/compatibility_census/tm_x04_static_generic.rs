//! Actual existing static generic delegation with owned String and fresh resources.
use super::{Counts, UnitSource, observe};
use crate::ssa::{
    model::{
        EntityId, EntityType, Function, LoanKind, Operation, Origin, Ownership, SsaTypeKind,
        TerminatorKind,
    },
    refine::route_gate_trace,
    verify::verify_program,
};
use lang_frontend::{
    name_resolution::SymbolKind,
    ownership_checking::UnitCallArgumentOwnershipKind,
    parser::{Item, NameMarker},
    source::Span,
    type_checking::{
        BuiltinType, CallableResultSource, Copyability, ParameterMode, UnitCallTarget,
        UnitConstructionTarget, UnitExpressionId, UnitTypeKind,
    },
};

const NATIVE: &str = include_str!("../../../native/unit_interface_delegation_tests.rs");

#[derive(Clone, Copy, Debug)]
enum Case {
    String,
    Resource,
}

fn original() -> String {
    // Extract the exact existing Long-native fixture. Rust continuation
    // consumes whitespace at the start of the next line.
    let literal = NATIVE
        .split_once("fn generic_interface_owner_and_callable_delegation_links_and_runs() {")
        .unwrap()
        .1
        .split_once("let analysis = analyze_sources(\n        \"")
        .unwrap()
        .1
        .split_once("\",\n        \"package q")
        .unwrap()
        .0;
    literal
        .lines()
        .map(|line| {
            let line = line.trim_start();
            line.strip_suffix('\\').unwrap_or(line)
        })
        .collect::<String>()
        .replace("\\n", "\n")
        .replace("\\\"", "\"")
}

fn source(case: Case) -> (String, [String; 2]) {
    let mut text = original();
    let (first, second, tail, extra) = match case {
        Case::String => (
            "map<String>(\"left\")",
            "map<String>(\"right\")",
            "println(inherited)\nprintln(overridden)",
            "",
        ),
        Case::Resource => (
            "map<Fresh>(Fresh(7))",
            "map<Fresh>(Fresh(9))",
            // Guide 04 interpolation: println has only Borrow String;
            // the built-in Display expression needs no explicit member lookup.
            "println(\"${inherited.n}\")\nprintln(\"${overridden.n}\")",
            "\nclass Fresh(val n: Int) { deinit() { println(\"fresh-drop\") } }",
        ),
    };
    let old_tail = "if (inherited + overridden == 16L) { println(\"generic-delegate\") }else { error(\"wrong generic delegate\") }";
    for (from, to) in [
        ("map<Long>(7L)", first),
        ("map<Long>(9L)", second),
        (old_tail, tail),
    ] {
        assert_eq!(text.matches(from).count(), 1, "exact old native source");
        text = text.replacen(from, to, 1);
    }
    text.push_str(extra);
    (
        text,
        [
            format!("DefaultHost(DefaultMapper()).{first}"),
            format!("OverrideHost(OverrideMapper()).{second}"),
        ],
    )
}

fn member_spans(unit: &UnitSource, owner: &str) -> (Span, Span) {
    let id = unit.declaration(owner, SymbolKind::Classifier);
    let row = &unit.names().names().index().declarations()[id.index()];
    assert_eq!(row.id(), id);
    let ast = unit.parsed().ast().items();
    let Item::Classifier(classifier) = ast.get(row.root()).unwrap().payload() else {
        panic!("actual nominal owner");
    };
    let [pair] = classifier
        .body
        .as_ref()
        .unwrap()
        .members
        .iter()
        .filter_map(|id| {
            let outer = ast.get(*id).ok()?;
            let mut inner = outer;
            while let Item::Modified { declaration, .. } = inner.payload() {
                inner = ast.get(*declaration).ok()?;
            }
            let Item::Function {
                name: NameMarker::Present(span),
                ..
            } = inner.payload()
            else {
                return None;
            };
            (unit.sources().slice(*span) == Ok("map")).then_some((outer.span(), inner.span()))
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one authored map member for {owner}");
    };
    pair
}

fn route(routes: &Counts, function: &Function) {
    let Origin::Source(span) = function.origin else {
        panic!("authored actor origin")
    };
    let key = (function.name.clone(), span.start(), span.end());
    let [route] = routes
        .iter()
        .filter_map(|(&route, rows)| rows.contains(&key).then_some(route))
        .collect::<Vec<_>>()[..]
    else {
        panic!("unique actual route for {key:?}: {routes:?}");
    };
    assert!(matches!(
        route,
        "refine" | "compatibility" | "legacy-no-refine-entry"
    ));
    println!(
        "X04 actor={:?} origin={span:?} route={route} name={:?}",
        function.id(),
        function.name
    );
}

fn inspect(case: Case, rooted: bool) {
    let (text, spellings) = source(case);
    let analyze = if rooted {
        UnitSource::analyze_rooted
    } else {
        UnitSource::analyze
    };
    println!("X04 case={case:?} rooted={rooted} exact source={text:?}");
    let unit = analyze("p/main.ko", &text)
        .unwrap_or_else(|error| panic!("X04 actual FE rejection: {error:?}"));
    unit.assert_frontend_clean();
    let source = unit.parsed().source_id();
    assert_eq!(unit.sources().source_text(source), Ok(text.as_str()));
    let [source_row] = unit.names().names().index().source_units() else {
        panic!("one actual source")
    };
    assert_eq!(source_row.source_id(), source);
    let types = unit.types();
    let spans = spellings.map(|spelling| {
        let [call] = types.calls().iter().filter(|call| {
            call.expression().source_unit() == source_row.id()
                && unit.parsed().ast().expressions().get(call.expression().expression()).ok().is_some_and(|node| unit.sources().slice(node.span()) == Ok(spelling.as_str()))
        }).collect::<Vec<_>>()[..] else {
            panic!("unique actual delegated generic call {spelling}");
        };
        let id = call.expression();
        let return_type = call.return_type();
        assert!(matches!(call.target(), UnitCallTarget::Symbol(_)));
        assert_eq!(call.result_source(), CallableResultSource::Owned);
        assert!(!call.aborts());
        assert_eq!(call.receiver().unwrap().mode(), ParameterMode::Borrow);
        assert_eq!(call.instance().type_arguments().last(), Some(&return_type));
        assert_eq!(types.copyability(return_type), Copyability::MoveOnly);
        match case {
            Case::String => assert_eq!(types.types().get(return_type), Some(&UnitTypeKind::Builtin(BuiltinType::String))),
            Case::Resource => assert!(matches!(types.types().get(return_type), Some(UnitTypeKind::Nominal { declaration, arguments }) if *declaration == unit.declaration("Fresh", SymbolKind::Classifier) && arguments.is_empty())),
        }
        let [mapped] = call.arguments() else { panic!("single owned generic argument") };
        assert_eq!((mapped.argument_index(), mapped.parameter_index(), mapped.mode(), mapped.parameter_type()), (0, 0, ParameterMode::Value, return_type));
        let arguments = call.source_arguments(unit.parsed()).unwrap();
        let [argument] = arguments.as_slice() else { panic!("actual sole source argument") };
        let argument = UnitExpressionId::new(source_row.id(), argument.value);
        if matches!(case, Case::Resource) {
            let fresh = unit.declaration("Fresh", SymbolKind::Classifier);
            let construction = types.construction(argument).expect("actual Fresh formation");
            assert_eq!(construction.expression(), argument);
            assert_eq!(construction.target(), UnitConstructionTarget::Nominal(fresh));
            assert_eq!(construction.result_type(), return_type);
            assert!(construction.instance().type_arguments().is_empty());
            assert_eq!(types.is_resource_type(return_type), Some(true));
        }
        let [contract] = unit.ownership().call_argument_contracts().iter().filter(|row| row.call() == id && row.argument() == argument).collect::<Vec<_>>()[..] else {
            panic!("exact actual owned delivery contract");
        };
        assert_eq!(contract.kind(), UnitCallArgumentOwnershipKind::Value);
        assert_eq!(contract.parameter_type(), return_type);
        assert_eq!(contract.parameter_index(), 0);
        assert!(unit.ownership().call_argument_completed(argument));
        assert_eq!(unit.ownership().call_may_dispatch(id), Some(true));
        let arena = unit.parsed().ast().expressions();
        let span = arena.get(id.expression()).unwrap().span();
        let argument_span = arena.get(argument.expression()).unwrap().span();
        println!("X04 typed actual call={id:?} target={:?} instance={:?} mapping={mapped:?} owner contract={contract:?}", call.target(), call.instance());
        (span, argument_span, return_type)
    });
    let entry_decl = unit.declaration("entry", SymbolKind::Function);
    let entry_span = unit.declaration_span(entry_decl);
    let member_spans = [
        member_spans(&unit, "Mapper"),
        member_spans(&unit, "OverrideMapper"),
    ];
    let ((lowered, routes), visited) = route_gate_trace::observe_partial(
        &[
            entry_span,
            member_spans[0].0,
            member_spans[0].1,
            member_spans[1].0,
            member_spans[1].1,
        ],
        || observe(|| unit.lower_entry(entry_decl)),
    );
    println!("X04 actual partial trace visited={visited} routes={routes:?}");
    let (program, entry) = lowered.unwrap_or_else(|error| {
        panic!("X04 actual lowering rejected: {error:?}; routes={routes:?}")
    });
    verify_program(&program).expect("actual ordinary SSA");
    crate::llvm::render_verified_program_with_entry(&program, entry).expect("actual ordinary LLVM");
    println!("X04 actual SSA/LLVM verified; native not run");
    let module = program.module(entry.module()).unwrap();
    let caller = module.function(entry).unwrap();
    assert_eq!(caller.origin, Origin::Source(entry_span));
    route(&routes, caller);
    println!("X04 actual caller instructions={:?}", caller.instructions);
    for ((span, argument_span, concrete), (outer, inner)) in spans.into_iter().zip(member_spans) {
        let [worker] = module
            .functions
            .iter()
            .filter(|f| f.origin == Origin::Source(outer) || f.origin == Origin::Source(inner))
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual specialized emitted map worker");
        };
        route(&routes, worker);
        println!(
            "X04 actual worker blocks={:?} instructions={:?}",
            worker.blocks, worker.instructions
        );
        let [call] = caller.instructions.iter().filter(|row| row.origin == Origin::Source(span) && matches!(row.operation, Operation::DirectCall { callee, .. } if callee == worker.id())).collect::<Vec<_>>()[..] else {
            panic!("caller exact actual map dispatch FID {:?} span={span:?}", worker.id());
        };
        let Operation::DirectCall {
            receiver: Some(receiver),
            arguments,
            ..
        } = &call.operation
        else {
            panic!("ordinary concrete receiver call")
        };
        let [EntityId::Value(input)] = arguments.as_slice() else {
            panic!("one owned incoming delivery")
        };
        let [EntityId::Value(result)] = call.results.as_slice() else {
            panic!("one fresh caller-owned result")
        };
        assert_ne!(input, result);
        let [formation] = caller
            .instructions
            .iter()
            .filter(|row| row.results.contains(&EntityId::Value(*input)))
            .collect::<Vec<_>>()[..]
        else {
            panic!("unique actual input formation");
        };
        assert_eq!(formation.origin, Origin::Source(argument_span));
        assert!(formation.id.index() < call.id.index());
        let [target] = worker.return_types.as_slice() else {
            panic!("one concrete result")
        };
        assert!(matches!(
            caller.entity(*receiver).unwrap().ty,
            EntityType::Loan {
                kind: LoanKind::Shared,
                ..
            }
        ));
        assert_eq!(
            caller.entity(EntityId::Value(*input)).unwrap().ty,
            EntityType::Value(*target)
        );
        assert_eq!(
            caller.entity(EntityId::Value(*result)).unwrap().ty,
            EntityType::Value(*target)
        );
        match case {
            Case::String => assert_eq!(module.type_kind(*target), Some(&SsaTypeKind::StringOwner)),
            Case::Resource => {
                // Heap storage names encode concrete Unit type and declaration
                // IDs, not authored spelling. Bind that identity to the source
                // declaration, actual allocation and physical payload layout.
                let fresh = unit.declaration("Fresh", SymbolKind::Classifier);
                let declaration = &unit.names().names().index().declarations()[fresh.index()];
                assert_eq!(declaration.id(), fresh);
                assert_eq!(declaration.source_unit(), source_row.id());
                let Some(SsaTypeKind::HeapOwner {
                    name,
                    payload: Some(payload_ty),
                    boxed: false,
                }) = module.type_kind(*target)
                else {
                    panic!("actual concrete Fresh heap-owner type");
                };
                assert_eq!(
                    name,
                    &format!("class#d{}.u{}", fresh.index(), concrete.index())
                );
                let origin = program
                    .type_origin(*target)
                    .expect("actual owner type origin");
                assert_eq!(origin.declaration, declaration.name_span());
                assert_eq!(program.type_origin(*payload_ty), Some(origin));
                assert_eq!(payload_ty.module(), target.module());
                let Some(SsaTypeKind::Aggregate {
                    fields,
                    ownership: Ownership::Copyable,
                    ..
                }) = module.type_kind(*payload_ty)
                else {
                    panic!("actual Fresh payload");
                };
                let [field_ty] = fields.as_slice() else {
                    panic!("sole authored Int field");
                };
                assert_eq!(
                    module.type_kind(*field_ty),
                    Some(&SsaTypeKind::Integer {
                        bits: 32,
                        signed: true
                    })
                );
                let Operation::HeapAllocate { owner, payload } = formation.operation else {
                    panic!("actual source-qualified Fresh allocation");
                };
                assert_eq!(owner, *target);
                assert_eq!(
                    caller.entity(EntityId::Value(payload)).unwrap().ty,
                    EntityType::Value(*payload_ty)
                );
                let [payload_formation] = caller
                    .instructions
                    .iter()
                    .filter(|row| row.results == [EntityId::Value(payload)])
                    .collect::<Vec<_>>()[..]
                else {
                    panic!("unique exact Fresh payload formation");
                };
                assert_eq!(payload_formation.origin, Origin::Source(argument_span));
                let Operation::AggregateConstruct { aggregate, fields } =
                    &payload_formation.operation
                else {
                    panic!("actual Fresh field construction");
                };
                assert_eq!(*aggregate, *payload_ty);
                let [field] = fields.as_slice() else {
                    panic!("one actual Fresh field value");
                };
                assert_eq!(
                    caller.entity(EntityId::Value(*field)).unwrap().ty,
                    EntityType::Value(*field_ty)
                );
                assert!(payload_formation.id.index() < formation.id.index());
                println!(
                    "X04 concrete Unit={concrete:?}, physical owner={target:?}, payload={payload_ty:?}, origin={origin:?}"
                );
                let [deinit_span] = unit
                    .parsed()
                    .ast()
                    .items()
                    .iter()
                    .filter_map(|(_, node)| {
                        matches!(node.payload(), Item::Deinit { .. }).then_some(node.span())
                    })
                    .collect::<Vec<_>>()[..]
                else {
                    panic!("one actual authored Fresh deinit");
                };
                let deinit_id = module
                    .deinit(*target)
                    .expect("registered concrete Fresh deinit");
                let destructor = module.function(deinit_id).unwrap();
                assert_eq!(destructor.origin, Origin::Source(deinit_span));
                assert_eq!(
                    destructor.receiver(),
                    Some(EntityType::Loan {
                        kind: LoanKind::Shared,
                        target: *target
                    })
                );
                assert!(destructor.return_types.is_empty());
                println!(
                    "X04 actual registered resource deinit={deinit_id:?} origin={deinit_span:?}"
                );
            }
        }
        let [_, EntityId::Value(formal)] = worker
            .block(worker.entry_block().unwrap())
            .unwrap()
            .parameters
            .as_slice()
        else {
            panic!("one concrete owned formal after receiver");
        };
        assert_eq!(
            worker.entity(EntityId::Value(*formal)).unwrap().ty,
            EntityType::Value(*target)
        );
        let returns = worker
            .blocks
            .iter()
            .filter_map(|block| match &block.terminator.as_ref()?.kind {
                TerminatorKind::Return { values } => Some(values.as_slice()),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(
            returns,
            [std::slice::from_ref(formal)],
            "identity worker transfers input"
        );
        assert!(
            !worker
                .instructions
                .iter()
                .any(|row| matches!(row.operation, Operation::Drop { owner } if owner == *formal)),
            "no worker drop of returned owner"
        );
        let [drop] = caller
            .instructions
            .iter()
            .filter(|row| matches!(row.operation, Operation::Drop { owner } if owner == *result))
            .collect::<Vec<_>>()[..]
        else {
            panic!("exact caller result cleanup");
        };
        assert!(drop.id.index() > call.id.index());
        assert!(
            !caller
                .instructions
                .iter()
                .any(|row| matches!(row.operation, Operation::Drop { owner } if owner == *input)),
            "input owner transferred, not caller-dropped again"
        );
        println!(
            "X04 actual dispatch={:?} input={input:?} returned={result:?} worker formal={formal:?} returned owner cleanup={:?}",
            worker.id(),
            drop.id
        );
    }
    println!("X04 actual FE/lowering/SSA/LLVM and physical owner proof passed; native not run");
}

macro_rules! probe {
    ($name:ident, $case:ident, $rooted:literal) => {
        #[test]
        #[ignore = "TM-X04 actual static generic owned result census; no native run"]
        fn $name() {
            inspect(Case::$case, $rooted);
        }
    };
}

probe!(tm_x04_string_memory, String, false);
probe!(tm_x04_string_rooted, String, true);
probe!(tm_x04_resource_memory, Resource, false);
probe!(tm_x04_resource_rooted, Resource, true);
