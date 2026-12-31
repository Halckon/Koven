//! MBC01 original analogue: actual checked normal source identity + physical receiver/result edges.
use super::{key, observe, register_standard};
use crate::{
    llvm::render_verified_program_with_entry_plan,
    native::owned_unit_process_program,
    ssa::{
        model::{
            Definition, EntityId, EntityType, LoanKind as SsaLoanKind, Operation, Origin,
            TerminatorKind,
        },
        verify::verify_program,
    },
};
use lang_frontend::{
    analysis::{UnitSourceDescriptor, analyze_final_basic_unit_ownership, analyze_unit_names},
    name_resolution::SymbolKind,
    ownership_checking::{LoanKind, UnitDropPoint, UnitLoanTarget, owned_compilation_unit_view},
    parser::{Expression, Item, NameMarker},
    source::SourceMap,
    type_checking::{
        UnitExpressionId, check_compilation_unit_types, complete_compilation_unit_types,
        standard_environments,
    },
};

const DIRECT: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../lang-cli/tests/fixtures/mbc01-direct.ko.in"
));

#[test]
fn mbc01_actual_named_map_receiver_source_and_physical_reborrow_both_layouts() {
    // The canonical standard graph always has multiple rooted sources. Mirror
    // the established single-like and Project-like graph layouts, never attach
    // canonical standard sources to a MemoryDocument (which must be alone).
    for (root, path, project) in [("single", "main.ko", false), ("src", "app/main.ko", true)] {
        for (raw, expected_diagnostic) in [
            (DIRECT.to_owned(), None),
            // Result must be used even in a negative ownership control. The
            // local binding preserves the direct member receiver but deliberately
            // omits propagation, so the expected rejection is L0164, not L0171.
            (
                DIRECT.replace(
                    "sinks.requireValue(key).emit(row, ok)?",
                    "val outcome = sinks.requireValue(key).emit(row, ok)",
                ),
                Some("L0164"),
            ),
            (
                DIRECT.replace(".emit(row, ok)?", ".emit(\"computed\", ok)?"),
                Some("L0164"),
            ),
            (
                DIRECT.replace(
                    "sinks.requireValue(key).emit(row, ok)?",
                    "val moved = row.clone()\n    val consumed = moved\n    sinks.requireValue(key).emit(moved, ok)?",
                ),
                Some("L0131"),
            ),
        ] {
            let source = if project {
                format!("package app\n{raw}")
            } else {
                raw
            };
            let mut sources = SourceMap::new();
            let user = sources.add_source(path, &source).unwrap();
            let mut descriptors = vec![UnitSourceDescriptor::new(root, path, user)];
            let (mut names, mut types) = standard_environments();
            register_standard(&mut sources, &mut descriptors, &mut names, &mut types);
            let snapshot = analyze_unit_names(sources, descriptors, names).unwrap();
            let names = snapshot.validated_names().unwrap();
            let sources = snapshot.sources();
            let inputs = snapshot.inputs();
            assert_eq!(sources.source_text(user), Ok(source.as_str()));
            let [input] = inputs
                .iter()
                .filter(|input| input.source_id() == user)
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual authored input in {root} graph");
            };
            assert_eq!(input.root_identity(), Some(root));
            assert_eq!(input.logical_path(), Some(path));
            let parsed = input.parsed();
            let declarations = names.names().index().declarations();
            let find = |name| {
                let [row] = declarations
                    .iter()
                    .filter(|row| {
                        row.name() == name
                            && row.kind() == SymbolKind::Function
                            && row.name_span().source_id() == user
                    })
                    .collect::<Vec<_>>()[..]
                else {
                    panic!("single exact {name}")
                };
                row
            };
            let main = find("main");
            let member_caller = find("writeRow");
            let caller_span = parsed
                .ast()
                .items()
                .get(member_caller.root())
                .unwrap()
                .span();
            let [callee_span] = parsed
                .ast()
                .items()
                .iter()
                .filter_map(|(_, node)| match node.payload() {
                    Item::Function {
                        name: NameMarker::Present(span),
                        ..
                    } if sources.slice(*span) == Ok("emit") => Some(node.span()),
                    _ => None,
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one exact declared emit member")
            };
            let raw = check_compilation_unit_types(sources, &inputs, names, &types).unwrap();
            let final_types =
                complete_compilation_unit_types(sources, &inputs, names, &types, &raw)
                    .unwrap()
                    .to_owned_receipt();
            let (outcome, special) = analyze_final_basic_unit_ownership(
                sources,
                &inputs,
                names,
                &types,
                raw,
                &final_types,
            )
            .unwrap();
            assert!(special.is_none());
            let (typed, owned) = outcome
                .into_result()
                .expect("actual ordinary ownership product");
            if let Some(expected_diagnostic) = expected_diagnostic {
                assert!(
                    owned
                        .diagnostics()
                        .iter()
                        .any(|diagnostic| diagnostic.code().to_string() == expected_diagnostic),
                    "{source}: {:?}",
                    owned.diagnostics()
                );
                assert!(
                    !owned
                        .borrow_results()
                        .call_uses()
                        .iter()
                        .any(|row| row.expression().source_unit() == member_caller.source_unit())
                );
                // An otherwise nominated Map receiver whose named argument is
                // rejected must not leave an outer receiver continuation fact.
                let map_calls: Vec<_> = parsed
                    .ast()
                    .expressions()
                    .iter()
                    .filter_map(|(id, node)| {
                        matches!(node.payload(), Expression::Call { .. })
                            .then_some(UnitExpressionId::new(member_caller.source_unit(), id))
                    })
                    .filter(|id| typed.types().map_require_value(*id).is_some())
                    .collect();
                assert_eq!(map_calls.len(), 1);
                assert!(!owned.receiver_facts().iter().any(|row| {
                    row.source() == lang_frontend::type_checking::UnitCallReceiverOrigin::Expression(map_calls[0])
                }), "no outer receipt may escape a rejected argument");
                continue;
            }
            assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
            let identify = |fragment| {
                let [id] = parsed
                    .ast()
                    .expressions()
                    .iter()
                    .filter_map(|(id, node)| {
                        (node.span().source_id() == user
                            && node.span().start() >= caller_span.start()
                            && node.span().end() <= caller_span.end()
                            && sources.slice(node.span()) == Ok(fragment))
                        .then_some(id)
                    })
                    .collect::<Vec<_>>()[..]
                else {
                    panic!("one exact expression {fragment}")
                };
                UnitExpressionId::new(member_caller.source_unit(), id)
            };
            let inner = identify("sinks.requireValue(key)");
            let outer = identify("sinks.requireValue(key).emit(row, ok)");
            let propagation = identify("sinks.requireValue(key).emit(row, ok)?");
            let map = typed.types().map_require_value(inner).unwrap();
            let [usage] = owned
                .borrow_results()
                .call_uses()
                .iter()
                .filter(|row| row.expression() == inner || row.call() == outer)
                .collect::<Vec<_>>()[..]
            else {
                panic!("one exact synchronous continuation")
            };
            assert_eq!(
                (usage.expression(), usage.call(), usage.argument()),
                (inner, outer, inner)
            );
            assert_eq!(usage.source_loan().call(), inner);
            assert_eq!(usage.source_loan().argument(), map.receiver());
            assert_eq!(usage.end_point(), UnitDropPoint::CallReturn(outer));
            assert!(usage.parent().is_none());
            let UnitLoanTarget::Place(place) = usage.origin() else {
                panic!("real named source, not temporary")
            };
            assert!(place.is_root());
            let [source_loan] = owned
                .loans()
                .iter()
                .filter(|row| row.call() == inner && row.argument() == map.receiver())
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual current Shared loan")
            };
            assert_eq!(source_loan.kind(), LoanKind::Shared);
            assert_eq!(source_loan.target(), usage.origin());
            assert_eq!(
                typed
                    .types()
                    .result_propagation(propagation)
                    .unwrap()
                    .operand(),
                outer
            );
            let owned = owned
                .validate()
                .expect("ordinary validated owner, no deferred bridge");
            let view = owned_compilation_unit_view(sources, &inputs, names, &types, &typed, &owned)
                .unwrap();
            let (lowered, routes) = observe(|| owned_unit_process_program(&view, main.id().into()));
            let (program, plan) = lowered.expect("actual ordinary compiled program");
            verify_program(&program).unwrap();
            render_verified_program_with_entry_plan(&program, plan).unwrap();
            let module = program.module(plan.function().module()).unwrap();
            let [caller] = module
                .functions
                .iter()
                .filter(|function| function.origin == Origin::Source(caller_span))
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual caller")
            };
            let [callee] = module
                .functions
                .iter()
                .filter(|function| function.origin == Origin::Source(callee_span))
                .collect::<Vec<_>>()[..]
            else {
                panic!("one exact concrete Shared member")
            };
            let routed: Vec<_> = routes
                .iter()
                .filter_map(|(&route, actors)| actors.contains(&key(caller)).then_some(route))
                .collect();
            assert_eq!(routed, ["refine"]);
            let [(require_index, entry, map_loan)] = caller
                .instructions
                .iter()
                .enumerate()
                .filter_map(|(index, row)| {
                    let Operation::MapRequireValue { source, .. } = row.operation else {
                        return None;
                    };
                    let [EntityId::Loan(entry)] = row.results.as_slice() else {
                        return None;
                    };
                    Some((index, *entry, source))
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one real entry loan")
            };
            let [(formation, parent)] = caller
                .instructions
                .iter()
                .enumerate()
                .filter_map(|(index, row)| match row.operation {
                    Operation::SharedReborrow { source }
                        if row.results == [EntityId::Loan(map_loan)] =>
                    {
                        Some((index, source))
                    }
                    _ => None,
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("real child of incoming exclusive formal")
            };
            assert!(formation < require_index);
            let incoming = caller.entity(EntityId::Loan(parent)).unwrap();
            assert!(matches!(
                incoming.ty,
                EntityType::Loan {
                    kind: SsaLoanKind::Exclusive,
                    ..
                }
            ));
            assert!(matches!(
                incoming.definition,
                Definition::BlockParameter { .. }
            ));
            let [(dispatch, call_block)] = caller
                .instructions
                .iter()
                .enumerate()
                .filter_map(|(index, row)| match row.operation {
                    Operation::DirectCall {
                        callee: target,
                        receiver: Some(EntityId::Loan(receiver)),
                        ..
                    } if target == callee.id && receiver == entry => Some((index, row.block)),
                    _ => None,
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("exact selected method consumes entry loan")
            };
            let end = |loan| {
                caller.instructions.iter().enumerate().filter_map(|(index, row)| matches!(row.operation, Operation::BorrowEnd { loan: ended } if ended == loan).then_some((index,row.block))).collect::<Vec<_>>()
            };
            let [(entry_end, entry_block)] = end(entry)[..] else {
                panic!("one entry end")
            };
            let [(map_end, map_block)] = end(map_loan)[..] else {
                panic!("one temporary Map reborrow end")
            };
            assert!(require_index < dispatch && dispatch < entry_end && entry_end < map_end);
            assert_eq!((entry_block, map_block), (call_block, call_block));
            assert!(
                end(parent).is_empty(),
                "never end caller's exclusive formal"
            );
            assert!(
                matches!(
                    caller
                        .block(call_block)
                        .unwrap()
                        .terminator
                        .as_ref()
                        .unwrap()
                        .kind,
                    TerminatorKind::Conditional { .. }
                ),
                "entry and Map loans end before Result propagation's branch"
            );
        }
    }
}
