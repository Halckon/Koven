//! The existing prepared mixed-loop consumer must really emit both cleanup edges.
use super::*;

#[test]
fn lp_x03_three_same_round_roots_emit_actual_break_return_cleanup_edges() {
    const SOURCE: &str = include_str!(
        "../../../../../../conformance/refine-extended/pending/lp01_three_same_round_roots_exact.ko"
    );
    const OLD: &str = "if (i == 3) { println(\"jump\"); continue }";
    assert_eq!(SOURCE.matches(OLD).count(), 1);
    for (keyword, transfer) in [
        ("break", MixedLoopTransfer::Break),
        ("return", MixedLoopTransfer::Return),
    ] {
        let replacement = OLD.replace("continue", keyword);
        let text = SOURCE.replacen(OLD, &replacement, 1);
        assert_eq!(text.replacen(&replacement, OLD, 1), SOURCE);
        for rooted in [false, true] {
            let mut sources = SourceMap::new();
            let (source, parsed) = parsed(&mut sources, "lp-x03-three-root-transfer.ko", &text);
            let inputs = [if rooted {
                SourceUnitInput::new("root", "lp-x03-three-root-transfer.ko", source, &parsed)
            } else {
                SourceUnitInput::memory_document(source, &parsed)
            }];
            let (name_env, type_env) = standard_environments();
            let index = index_compilation_unit(&sources, &inputs).unwrap();
            let names = resolve_compilation_unit_names(&sources, &inputs, &index, &name_env)
                .unwrap()
                .validate()
                .unwrap();
            let raw = check_compilation_unit_types(&sources, &inputs, &names, &type_env).unwrap();
            let receipt =
                complete_compilation_unit_types(&sources, &inputs, &names, &type_env, &raw)
                    .unwrap()
                    .to_owned_receipt();
            let typed = raw.validate().unwrap();
            let (owned, proof) =
                prepare_mixed_loop_cleanup(&sources, &inputs, &names, &type_env, &typed, &receipt)
                    .unwrap();
            let proof = proof.expect("actual three-root exit for this Unit");
            let plan = proof
                .validated_plan(&typed, &receipt, &owned)
                .expect("actual scoped pair");
            assert!(plan.invariant_outers().is_empty());
            let [older, younger] = plan.same_round_peers().expect("sandwich").births();
            assert_eq!(plan.transfer, transfer);
            let main = declaration(&names, "main");
            let (program, entry) = crate::ssa::unit_lower::lower_prepared_mixed_loop_unit(
                (&sources, &inputs),
                &names,
                &typed,
                &owned,
                &receipt,
                &proof,
                main,
            )
            .expect("actual normal Unit prepared mixed-loop Refine entry");
            crate::ssa::verify::verify_program(&program).unwrap();
            let module = program.module(entry.module()).unwrap();
            let ast = parsed.ast();
            let span =
                |id: UnitExpressionId| ast.expressions().get(id.expression()).unwrap().span();
            let emitted = |id: DeclarationId| {
                let row = &names.names().index().declarations()[id.index()];
                assert_eq!(row.id(), id);
                let origin = Origin::Source(ast.items().get(row.root()).unwrap().span());
                let [function] = module
                    .functions
                    .iter()
                    .filter(|f| f.origin == origin)
                    .collect::<Vec<_>>()[..]
                else {
                    panic!("one actual source function for {id:?}");
                };
                function
            };
            let work = emitted(declaration(&names, "work"));
            let sink = emitted(plan.move_call.2);
            let main_body = emitted(main);
            assert_eq!(main_body.id(), entry);
            assert_eq!(main_body.instructions.iter().filter(|i| matches!(i.operation, Operation::DirectCall { callee, .. } if callee == work.id())).count(), 1);
            let owner_values = |formation| {
                let [allocation] = work
                    .instructions
                    .iter()
                    .filter(|i| {
                        i.origin == Origin::Source(span(formation))
                            && matches!(i.operation, Operation::HeapAllocate { .. })
                    })
                    .collect::<Vec<_>>()[..]
                else {
                    panic!("one actual formation allocation");
                };
                let [EntityId::Value(value)] = allocation.results.as_slice() else {
                    panic!("one owner result");
                };
                transported(work, &[EntityId::Value(*value)])
            };
            let older_values = owner_values(older.formation());
            let younger_values = owner_values(younger.formation());
            let fresh_values = owner_values(plan.generation.1);
            assert!(older_values.is_disjoint(&younger_values));
            assert!(older_values.is_disjoint(&fresh_values));
            assert!(younger_values.is_disjoint(&fresh_values));

            let split_origin = Origin::Source(span(plan.split.0));
            let [wrap] = work.instructions.iter().filter(|i| i.origin == split_origin && matches!(i.operation, Operation::NullableWrap { owner, .. } if fresh_values.contains(&EntityId::Value(owner)))).collect::<Vec<_>>()[..] else {
            panic!("retained arm wraps only this fresh generation");
        };
            let Operation::NullableWrap { nullable, .. } = wrap.operation else {
                unreachable!()
            };
            let [empty] = work.instructions.iter().filter(|i| i.origin == split_origin && matches!(i.operation, Operation::NullableNull { nullable: actual } if actual == nullable)).collect::<Vec<_>>()[..] else {
            panic!("consumed arm carries only empty nullable");
        };
            let [wrapped] = wrap.results.as_slice() else {
                panic!("one wrapped entity")
            };
            let [null] = empty.results.as_slice() else {
                panic!("one empty entity")
            };
            let edge = |block| {
                let TerminatorKind::Branch(edge) =
                    &work.block(block).unwrap().terminator.as_ref().unwrap().kind
                else {
                    panic!("actual ordinary edge at {block:?}");
                };
                edge
            };
            let retained_edge = edge(wrap.block);
            let consumed_edge = edge(empty.block);
            let join = retained_edge.target;
            assert_ne!(wrap.block, empty.block);
            assert_eq!(consumed_edge.target, join);
            let incoming: BTreeSet<_> = work
                .blocks
                .iter()
                .filter(|b| edges(b).iter().any(|e| e.target == join))
                .map(|b| b.id)
                .collect();
            assert_eq!(incoming, BTreeSet::from([wrap.block, empty.block]));
            let [carrier_index] = retained_edge
                .arguments
                .iter()
                .enumerate()
                .filter_map(|(i, e)| (e == wrapped).then_some(i))
                .collect::<Vec<_>>()[..]
            else {
                panic!("one retained argument")
            };
            assert_eq!(consumed_edge.arguments[carrier_index], *null);
            assert_eq!(
                consumed_edge
                    .arguments
                    .iter()
                    .filter(|e| *e == null)
                    .count(),
                1
            );
            let carrier_values = transported(work, &[*wrapped, *null]);
            assert!(carrier_values.contains(&work.block(join).unwrap().parameters[carrier_index]));
            assert!(carrier_values.is_disjoint(&older_values));
            assert!(carrier_values.is_disjoint(&younger_values));
            assert!(carrier_values.is_disjoint(&fresh_values));
            let [moved] = work.instructions.iter().filter(|i| i.origin == Origin::Source(span(plan.move_call.0)) && matches!(&i.operation, Operation::DirectCall { callee, receiver: None, arguments } if *callee == sink.id() && matches!(arguments.as_slice(), [value] if fresh_values.contains(value)))).collect::<Vec<_>>()[..] else {
            panic!("real fresh transfer into sink");
        };
            assert_eq!(moved.block, empty.block);
            let position = |i: &Instruction| {
                work.block(i.block)
                    .unwrap()
                    .instructions
                    .iter()
                    .position(|id| *id == i.id)
                    .unwrap()
            };
            assert!(position(moved) < position(empty));

            let drops = |values: &BTreeSet<EntityId>| {
                work.instructions.iter().filter(|i| matches!(i.operation, Operation::Drop { owner } if values.contains(&EntityId::Value(owner)))).collect::<Vec<_>>()
            };
            assert!(
                drops(&fresh_values).is_empty(),
                "fresh owner is forwarded, never independently dropped in caller"
            );
            let carrier_drops = drops(&carrier_values);
            assert_eq!(carrier_drops.len(), 2);
            let [explicit] = carrier_drops
                .iter()
                .copied()
                .filter(|i| i.origin == Origin::Source(span(plan.guard.3)))
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual Break cleanup")
            };
            let body_span = ast
                .statements()
                .get(plan.loop_scope.2.statement())
                .unwrap()
                .span();
            let [natural] = carrier_drops
                .iter()
                .copied()
                .filter(|i| i.origin == Origin::Source(body_span))
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual natural cleanup")
            };
            assert_ne!(explicit.block, natural.block);

            let header = edge(natural.block).target;
            let TerminatorKind::Conditional {
                when_true,
                when_false,
                ..
            } = &work
                .block(header)
                .unwrap()
                .terminator
                .as_ref()
                .unwrap()
                .kind
            else {
                panic!("actual loop header")
            };
            let body = when_true.target;
            let exit = match transfer {
                MixedLoopTransfer::Break => {
                    let target = edge(explicit.block).target;
                    assert_ne!(target, header);
                    assert_eq!(edge(when_false.target).target, target);
                    Some(target)
                }
                MixedLoopTransfer::Return => {
                    assert!(
                        matches!(&work.block(explicit.block).unwrap().terminator.as_ref().unwrap().kind,
                    TerminatorKind::Return { values } if values.is_empty())
                    );
                    None
                }
                MixedLoopTransfer::Continue => unreachable!(),
            };
            let (guard, taken, missed) = {
                let [row] = work
                    .blocks
                    .iter()
                    .filter_map(|b| {
                        let term = b.terminator.as_ref()?;
                        let TerminatorKind::Conditional {
                            condition,
                            when_true,
                            when_false,
                        } = &term.kind
                        else {
                            return None;
                        };
                        if term.origin != Origin::Source(span(plan.guard.0)) {
                            return None;
                        }
                        let comparison = result_definition(work, EntityId::Value(*condition));
                        assert_eq!(comparison.origin, Origin::Source(span(plan.guard.1)));
                        assert!(matches!(
                            comparison.operation,
                            Operation::Compare {
                                operator: crate::ssa::model::ComparisonOperator::Equal,
                                ..
                            }
                        ));
                        Some((b.id, when_true.target, when_false.target))
                    })
                    .collect::<Vec<_>>()[..]
                else {
                    panic!("unique actual source guard")
                };
                row
            };
            assert_eq!(taken, explicit.block);
            assert!(reached(work, header, missed, natural.block, exit));
            assert!(!reached(work, header, missed, explicit.block, exit));
            assert!(!reached(work, header, taken, natural.block, exit));
            round_state::assert_take_split(
                work,
                &parsed,
                &sources,
                &names,
                plan.split.0,
                round_state::SplitEdges {
                    header,
                    body,
                    explicit: explicit.block,
                    natural: natural.block,
                    transfer,
                    join,
                    guard,
                    moved: moved.block,
                    wrapped: wrap.block,
                    exit,
                },
            );
            round_state::assert_round_i(
                work,
                &parsed,
                &sources,
                &names,
                [plan.loop_scope.1, plan.guard.1],
                [header, explicit.block, natural.block],
                transfer,
            );
            let callback = plan
                .retained_callback
                .as_ref()
                .expect("actual retained callback");
            let callback_consumer = emitted(callback.consumer);
            let [call] = work.instructions.iter()
            .filter(|i| i.origin == Origin::Source(span(callback.call))
                && matches!(i.operation, Operation::DirectCall { callee, .. } if callee == callback_consumer.id()))
            .collect::<Vec<_>>()[..] else { panic!("one real scoped callback call") };
            assert_eq!(call.block, wrap.block);
            assert!(position(call) < position(wrap));
            let older_drops = drops(&older_values);
            let younger_drops = drops(&younger_values);
            assert_eq!(older_drops.len(), 2);
            assert_eq!(younger_drops.len(), 2);
            for carrier in [explicit, natural] {
                let [old] = older_drops
                    .iter()
                    .copied()
                    .filter(|i| i.block == carrier.block)
                    .collect::<Vec<_>>()[..]
                else {
                    panic!("one older cleanup in actual edge")
                };
                let [young] = younger_drops
                    .iter()
                    .copied()
                    .filter(|i| i.block == carrier.block)
                    .collect::<Vec<_>>()[..]
                else {
                    panic!("one younger cleanup in actual edge")
                };
                assert!(position(young) < position(carrier));
                assert!(position(carrier) < position(old));
            }
            crate::llvm::render_verified_program(&program)
                .expect("three-root transfer SSA verifies through LLVM");
        }
    }
}
