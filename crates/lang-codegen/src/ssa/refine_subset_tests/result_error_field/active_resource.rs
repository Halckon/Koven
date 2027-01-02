//! TM-X06: exact active Err method receiver with observable resource deinit.
//! Diagnostic only: valid Compatibility is not proof of ordinary Refine.
use super::*;
use crate::ssa::{
    model::{
        ComparisonOperator, EntityType, Function, Instruction, Origin, ScalarConstant,
        TerminatorKind, ValueId,
    },
    refine::route_gate_trace,
    unit_lower::compatibility_census::observe,
};
use lang_frontend::{
    name_resolution::{SymbolKind, UnitReferenceTarget},
    ownership_checking::{UnitDropTarget, UnitReceiverOwnershipKind, UnitReceiverOwnershipTarget},
    type_checking::{
        BuiltinType, Copyability, ParameterMode, UnitAggregateProjectionReceiver,
        UnitCallReceiverOrigin, UnitCallTarget, UnitCallableTarget, UnitExpressionId, UnitTypeKind,
    },
};

#[test]
#[ignore = "TM-X06 actual active Resource Err method, single-source-root layout plus Result std source"]
fn tm_x06_resource_active_err_single_root() {
    inspect("single");
}

#[test]
#[ignore = "TM-X06 actual active Resource Err method, project-source-root layout plus Result std source"]
fn tm_x06_resource_active_err_project_root() {
    inspect("src");
}

fn only<T>(mut it: impl Iterator<Item = T>) -> T {
    let row = it.next().expect("one exact actual row");
    assert!(it.next().is_none(), "duplicate actual row");
    row
}

fn inspect(root: &str) {
    // Reuse the authoritative previous SPEC-0961 source; add only the deinit.
    let (_, original) = include_str!("../result_error_field.rs")
        .split_once("fn result_error_method_receiver_borrows_the_active_payload_field() {")
        .unwrap();
    let original = original
        .split_once("r#\"")
        .unwrap()
        .1
        .split_once("\"#;")
        .unwrap()
        .0;
    let anchor = "    fun twice(): Int = code + code\n";
    let extra = "    deinit() { println(\"drop Failure\") }\n";
    assert_eq!(original.matches(anchor).count(), 1);
    let text = original.replace(anchor, &format!("{anchor}{extra}"));
    assert_eq!(text.replace(extra, ""), original);
    println!("TM-X06 root={root} source={text:?}");
    let mut sources = SourceMap::new();
    let (result_id, std_result) = parsed(
        &mut sources,
        "result.ko",
        include_str!("../../../../../lang-std/koven/core/result.ko"),
    );
    let (source_id, file) = parsed(&mut sources, "p/main.ko", &format!("package p\n{text}"));
    let inputs = [
        SourceUnitInput::new("std", "koven/core/result.ko", result_id, &std_result),
        SourceUnitInput::new(root, "p/main.ko", source_id, &file),
    ];
    let (mut name_env, type_env) = standard_environments();
    name_env
        .authorize_builtin_source(&sources, result_id)
        .unwrap();
    let (names, typed, owned) = analyze(&sources, &inputs, &name_env, &type_env);
    let names_product = names.names();
    let typed_product = typed.types();
    let owned_product = owned.ownership();
    let ast = file.ast();
    let f = declaration(&names, "p", "f");
    let make = declaration(&names, "p", "result");
    let f_row = &names_product.index().declarations()[f.index()];
    let source = f_row.source_unit();
    let f_span = ast.items().get(f_row.root()).unwrap().span();
    let make_row = &names_product.index().declarations()[make.index()];
    assert_eq!(make_row.source_unit(), source);
    let make_span = ast.items().get(make_row.root()).unwrap().span();
    let failure = only(names_product.index().declarations().iter().filter(|row| {
        row.name() == "Failure"
            && row.kind() == SymbolKind::Classifier
            && row.source_unit() == source
    }));
    let failure_span = ast.items().get(failure.root()).unwrap().span();
    let nominal = typed_product
        .signatures()
        .declaration(failure.id())
        .unwrap()
        .nominal()
        .unwrap();
    assert_eq!(typed_product.is_resource_type(nominal.ty()), Some(true));
    assert_eq!(
        typed_product.copyability(nominal.ty()),
        Copyability::MoveOnly
    );
    let int = typed_product.types().builtin(BuiltinType::Int).unwrap();
    let method = only(
        nominal
            .members()
            .iter()
            .filter(|row| row.return_type() == int && row.parameters().is_empty()),
    );
    let UnitCallableTarget::Symbol(method_symbol) = method.target() else {
        panic!("actual member symbol")
    };
    assert_eq!(method_symbol.source_unit(), source);
    let method_span = only(ast.items().iter().filter_map(|(_, row)| {
        (sources.slice(row.span()) == Ok("fun twice(): Int = code + code")).then_some(row.span())
    }));
    assert_eq!(method_span.source_id(), source_id);
    let exact =
        |raw: &str| {
            UnitExpressionId::new(
                source,
                only(ast.expressions().iter().filter_map(|(id, node)| {
                    (sources.slice(node.span()) == Ok(raw)).then_some(id)
                })),
            )
        };
    let span = |id: UnitExpressionId| {
        assert_eq!(id.source_unit(), source);
        ast.expressions().get(id.expression()).unwrap().span()
    };
    let make_call = exact("result(ok)");
    let receiver = exact("r.error");
    let invoke = exact("r.error.twice()");
    let selected = typed_product
        .call(invoke)
        .expect("actual typed method call");
    assert_eq!(selected.target(), UnitCallTarget::Symbol(method_symbol));
    assert_eq!(selected.return_type(), int);
    assert!(selected.arguments().is_empty());
    let recv = selected.receiver().unwrap();
    assert_eq!(recv.ty(), nominal.ty());
    assert_eq!(recv.mode(), ParameterMode::Borrow);
    assert_eq!(recv.origin(), UnitCallReceiverOrigin::Expression(receiver));
    let projection = typed_product
        .aggregate_projection(receiver)
        .expect("actual case projection");
    let UnitAggregateProjectionReceiver::Expression(base) = projection.receiver() else {
        panic!("actual active payload receiver")
    };
    assert_eq!(projection.ty(), nominal.ty());
    assert_eq!(sources.slice(span(base)), Ok("r"));
    let base_type = typed_product.expression_type(base).unwrap();
    let UnitTypeKind::EnumCase { root: tagged, case } =
        typed_product.types().get(base_type).unwrap()
    else {
        panic!("actual narrowed Err case")
    };
    let UnitTypeKind::Nominal {
        declaration: result_decl,
        arguments,
    } = typed_product.types().get(*tagged).unwrap()
    else {
        panic!("actual tagged Result")
    };
    assert_eq!(
        Some(*result_decl),
        names_product.builtin_result_declaration()
    );
    assert_eq!(arguments.as_slice(), [int, nominal.ty()]);
    let result_nominal = typed_product
        .signatures()
        .declaration(*result_decl)
        .unwrap()
        .nominal()
        .unwrap();
    let [ok, err] = result_nominal.enum_cases() else {
        panic!("exact builtin result cases")
    };
    assert_ne!(ok.type_symbol(), *case);
    assert_eq!(err.type_symbol(), *case);
    let [payload] = err.payloads() else {
        panic!("one Err payload")
    };
    assert_eq!(payload.symbol(), projection.field());
    let root_symbol = only(
        names_product
            .references_at(source, span(base))
            .iter()
            .filter_map(|row| match row.target() {
                UnitReferenceTarget::Symbol(symbol) => Some(*symbol),
                _ => None,
            }),
    );
    assert!(owned_product.formed_owned_locals().contains(&root_symbol));
    let maker = typed_product.call(make_call).unwrap();
    assert_eq!(maker.target(), UnitCallTarget::Declaration(make));
    assert_eq!(maker.return_type(), *tagged);
    let fact = only(
        owned_product
            .receiver_facts()
            .iter()
            .filter(|row| row.call() == invoke),
    );
    println!(
        "TM-X06 root={root} actual typed receiver={selected:?} projection={projection:?} ownership={fact:?}"
    );
    assert_eq!(fact.kind(), UnitReceiverOwnershipKind::SharedLoan);
    assert_eq!(fact.source(), recv.origin());
    assert_eq!(fact.receiver_type(), nominal.ty());
    assert!(!fact.is_receiver_reservation());
    assert!(
        matches!(fact.target(),UnitReceiverOwnershipTarget::Place(place) if place.root()==root_symbol && place.as_field_path()==Some(&[projection.field()][..]))
    );
    let drops: Vec<_> = owned_product
        .drops()
        .iter()
        .filter(|row| row.target() == UnitDropTarget::Named(root_symbol))
        .collect();
    assert!(!drops.is_empty(), "actual named tagged carrier cleanup");
    assert!(
        drops
            .iter()
            .all(|row| row.value_origin().source_id() == source_id)
    );
    println!(
        "TM-X06 FE actual root={root_symbol:?}, tag={tagged:?}, selected case={case:?}, projection={projection:?}, method={selected:?}, receiver={fact:?}, named drops={drops:?}"
    );
    let ((lowered, routes), visited) =
        route_gate_trace::observe_partial(&[f_span, make_span, method_span], || {
            observe(|| {
                lower_scalar_unit_with_entry(
                    &sources, &inputs, &names, &type_env, &typed, &owned, f,
                )
            })
        });
    let (program, entry) = match lowered {
        Ok(result) => result,
        Err(error) => {
            println!(
                "TM-X06 root={root} FIRST LOWER ERROR {error:?} source={:?} visited={visited} completed={routes:?}; SSA/LLVM/native not reached",
                error.span.map(|sp| sources.slice(sp))
            );
            return;
        }
    };
    crate::ssa::verify::verify_program(&program).expect("actual ordinary SSA");
    crate::llvm::render_verified_program(&program).expect("actual ordinary LLVM");
    let module = program.module(entry.module()).unwrap();
    let caller = module.function(entry).unwrap();
    assert_eq!(caller.origin, Origin::Source(f_span));
    let worker = only(
        module
            .functions
            .iter()
            .filter(|row| row.origin == Origin::Source(method_span)),
    );
    let maker = only(
        module
            .functions
            .iter()
            .filter(|row| row.origin == Origin::Source(make_span)),
    );
    for actor in [caller, worker, maker] {
        let origin = actor.origin.span();
        let key = (actor.name.clone(), origin.start(), origin.end());
        let route = only(
            routes
                .iter()
                .filter_map(|(&route, entries)| entries.contains(&key).then_some(route)),
        );
        assert!(matches!(route, "refine" | "compatibility"));
        println!(
            "TM-X06 root={root} actual actor {:?} source={origin:?} route={route}",
            actor.id()
        );
    }
    for row in &caller.instructions {
        println!("TM-X06 actual instruction={row:?}");
    }
    for row in &caller.blocks {
        println!("TM-X06 actual block={row:?}");
    }
    let cleanup = only(module.functions.iter().filter(|row| matches!(row.receiver(),Some(EntityType::Loan{kind:LoanKind::Shared,target}) if module.deinit(target)==Some(row.id())) && row.origin.span().source_id()==source_id && row.origin.span().start()>=failure_span.start() && row.origin.span().end()<=failure_span.end()));
    assert!(cleanup.instructions.iter().any(|row| matches!(
        row.operation,
        Operation::PrintString { .. }
    ) && sources.slice(row.origin.span())
        == Ok("println(\"drop Failure\")")));
    let create = only(caller.instructions.iter().filter(
        |row| matches!(row.operation,Operation::DirectCall{callee,..} if callee==maker.id()),
    ));
    let [subject @ EntityId::Value(_)] = create.results.as_slice() else {
        panic!("one actual tagged carrier result")
    };
    let call = only(caller.instructions.iter().filter(
        |row| matches!(row.operation,Operation::DirectCall{callee,..} if callee==worker.id()),
    ));
    let Operation::DirectCall {
        receiver: Some(EntityId::Loan(loan)),
        ref arguments,
        ..
    } = call.operation
    else {
        panic!("actual shared receiver call")
    };
    assert!(arguments.is_empty());
    assert_eq!(call.origin, Origin::Source(span(invoke)));
    let definition = |result| {
        only(
            caller
                .instructions
                .iter()
                .filter(|row| row.results.as_slice() == [result]),
        )
    };
    let start = definition(EntityId::Loan(loan));
    let Operation::BorrowBegin {
        place,
        kind: LoanKind::Shared,
    } = start.operation
    else {
        panic!("exact active payload shared loan")
    };
    let Operation::FieldPlace { base, field: 0 } = definition(EntityId::Place(place)).operation
    else {
        panic!("actual one payload field")
    };
    let Operation::TaggedPayloadPlace { owner, variant: 1 } =
        definition(EntityId::Place(base)).operation
    else {
        panic!("actual Err tag payload place")
    };
    let same_owner = |value: ValueId| -> bool { same_carrier(caller, value, *subject) };
    assert!(same_owner(owner));
    let end = only(
        caller
            .instructions
            .iter()
            .filter(|row| row.operation == Operation::BorrowEnd { loan }),
    );
    assert_eq!(call.block, start.block);
    assert_eq!(call.block, end.block);
    let block = caller.block(call.block).unwrap();
    let pos = |id| {
        block
            .instructions
            .iter()
            .position(|&row| row == id)
            .unwrap()
    };
    assert!(pos(start.id) < pos(call.id) && pos(call.id) < pos(end.id));
    let EntityType::Loan { target, .. } = caller.entity(EntityId::Loan(loan)).unwrap().ty else {
        panic!("actual receiver loan type")
    };
    assert_eq!(module.deinit(target), Some(cleanup.id()));
    assert_active_paths(caller, *subject, call, end);
    println!(
        "TM-X06 root={root} actual SSA/LLVM, active Err same-carrier tag/receiver/End/drop and registered resource deinit verified; native not run"
    );
}

fn same_carrier(f: &Function, value: ValueId, subject: EntityId) -> bool {
    if from_same_producer(f, EntityId::Value(value), subject) {
        return true;
    }
    f.instructions.iter().any(|row| {
        let [result @ EntityId::Value(_)]=row.results.as_slice() else {return false;};
        matches!(row.operation,Operation::RootPlaceTake{owner,..} if from_same_producer(f,EntityId::Value(owner),subject)) && from_same_producer(f,EntityId::Value(value),*result)
    })
}

// Follow actual CFG and refine only the two lawful Result variants using
// comparisons derived from the same carrier's discriminant. A foreign tag
// cannot certify the Err receiver or the corresponding cleanup.
fn assert_active_paths(f: &Function, subject: EntityId, call: &Instruction, end: &Instruction) {
    use std::collections::BTreeSet;
    let same = |a, b| from_same_producer(f, a, b);
    let mut pending = vec![(
        f.entry_block().unwrap(),
        3u8,
        0usize,
        false,
        0usize,
        BTreeSet::new(),
    )];
    let mut exits = Vec::new();
    while let Some((block, mask, mut calls, mut ended, mut drops, mut path)) = pending.pop() {
        if mask == 0 {
            continue;
        }
        assert!(path.insert(block), "acyclic exact source");
        let block = f.block(block).unwrap();
        for &id in &block.instructions {
            let row = f.instruction(id).unwrap();
            if id == call.id {
                assert_eq!(mask, 2, "only active Err selects Borrow method");
                assert_eq!(drops, 0);
                calls += 1;
            }
            if id == end.id {
                assert_eq!(calls, 1);
                assert!(!ended);
                ended = true;
            }
            match row.operation {
                Operation::Drop { owner } if same_carrier(f, owner, subject) => {
                    assert!(calls == 0 || ended, "retire named carrier after loan ends");
                    drops += 1;
                }
                Operation::Consume { owner } | Operation::TaggedTake { owner, .. }
                    if same_carrier(f, owner, subject) =>
                {
                    panic!("borrow must not consume the active carrier")
                }
                _ => {}
            }
        }
        match &block.terminator.as_ref().unwrap().kind {
            TerminatorKind::Conditional {
                condition,
                when_true,
                when_false,
            } => {
                let mut t = mask;
                let mut n = mask;
                if let Some(compare) = f.instructions.iter().find(|row| {
                    row.results
                        .as_slice()
                        .first()
                        .is_some_and(|&v| same(EntityId::Value(*condition), v))
                        && matches!(
                            row.operation,
                            Operation::Compare {
                                operator: ComparisonOperator::Equal,
                                ..
                            }
                        )
                }) {
                    let Operation::Compare { left, right, .. } = compare.operation else {
                        unreachable!()
                    };
                    for (tag, constant) in [(left, right), (right, left)] {
                        if f.instructions.iter().any(|row| {
                            row.results.as_slice().first().is_some_and(|&v| same(EntityId::Value(tag), v))
                                && matches!(row.operation, Operation::TaggedDiscriminant { owner } if same_carrier(f, owner, subject))
                        })
                            && let Some(variant) = f.instructions.iter().find_map(|row| match row.operation {
                                Operation::Constant(ScalarConstant::Integer(value))
                                    if (0..=1).contains(&value)
                                        && row.results.as_slice().first().is_some_and(|&v| same(EntityId::Value(constant), v)) => Some(value),
                                _ => None,
                            })
                        {
                            let bit = 1u8 << variant;
                            t &= bit;
                            n &= !bit;
                        }
                    }
                }
                pending.push((when_true.target, t, calls, ended, drops, path.clone()));
                pending.push((when_false.target, n, calls, ended, drops, path));
            }
            TerminatorKind::Branch(edge) => {
                pending.push((edge.target, mask, calls, ended, drops, path))
            }
            TerminatorKind::Return { .. } => {
                assert_eq!(drops, 1);
                assert!(matches!(mask, 1 | 2));
                assert_eq!(calls, usize::from(mask == 2));
                assert_eq!(ended, mask == 2);
                exits.push(mask);
            }
            other => panic!("unexpected reachable exit for valid tag mask {mask}: {other:?}"),
        }
    }
    exits.sort_unstable();
    assert_eq!(
        exits,
        [1, 2],
        "both source tags exercise exactly one carrier Drop"
    );
}
