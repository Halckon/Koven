//! Actual lowerer/SSA/LLVM oracle for a different role composition from LP-X03.
use super::*;

#[test]
fn lp_x04_one_invariant_two_fresh_emit_actual_continue_and_lexical_cleanup() {
    assert_invariant_peer(MixedLoopTransfer::Continue);
}

#[test]
fn lp_x04_one_invariant_two_fresh_emit_actual_break_and_lexical_cleanup() {
    assert_invariant_peer(MixedLoopTransfer::Break);
}

fn assert_invariant_peer(transfer: MixedLoopTransfer) {
    const SOURCE: &str = include_str!(
        "../../../../../../conformance/refine-extended/pending/lp01_three_same_round_roots.ko"
    );
    let inside = "        val older = Guard(\"older ${i}\")\n";
    let header = "    while (i < 4) {\n";
    let after = "    println(\"done\")\n";
    for fragment in [inside, header, after, "i >= 3"] {
        assert_eq!(SOURCE.matches(fragment).count(), 1);
    }
    let text = SOURCE
        .replace(inside, "")
        .replace(
            header,
            &format!("    val older = Guard(\"older ${{i}}\")\n{header}"),
        )
        .replace(after, &format!("    show(older)\n{after}"))
        .replace("i >= 3", "i == 3");
    let text = if transfer == MixedLoopTransfer::Break {
        assert_eq!(text.matches("continue").count(), 1);
        text.replacen("continue", "break", 1)
    } else {
        text
    };
    for rooted in [false, true] {
        let mut sources = SourceMap::new();
        let (source, parsed) = parsed(&mut sources, "lp-x04-invariant-peer.ko", &text);
        let inputs = [if rooted {
            SourceUnitInput::new("root", "lp-x04-invariant-peer.ko", source, &parsed)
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
        let receipt = complete_compilation_unit_types(&sources, &inputs, &names, &type_env, &raw)
            .unwrap()
            .to_owned_receipt();
        let typed = raw.validate().unwrap();
        let (owned, proof) =
            prepare_mixed_loop_cleanup(&sources, &inputs, &names, &type_env, &typed, &receipt)
                .unwrap();
        let proof = proof.expect("actual invariant-peer exit for this Unit");
        let plan = proof
            .validated_plan_with_invariant_outer(&typed, &receipt, &owned)
            .expect("actual compound plan");
        assert!(proof.validated_plan(&typed, &receipt, &owned).is_none());
        assert!(plan.has_invariant_peer_compound());
        assert!(plan.same_round_peers().is_none());
        let older = plan.invariant_outer().unwrap();
        let (younger, younger_birth, _) = plan.ordered_peer.unwrap();
        assert_ne!(older.symbol(), younger);
        assert_eq!(plan.transfer, transfer);
        assert_eq!(
            older.break_exit(),
            (transfer == MixedLoopTransfer::Break).then_some((
                plan.loop_scope.0,
                plan.loop_scope.1,
                plan.guard.3
            ))
        );
        assert!(older.return_drop().is_none());
        assert!(older.common_borrow().is_none());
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
        let span = |id: UnitExpressionId| ast.expressions().get(id.expression()).unwrap().span();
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
        let younger_values = owner_values(younger_birth);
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
            panic!("one actual authored transfer cleanup")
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
        let exit = if transfer == MixedLoopTransfer::Break {
            let exit = edge(explicit.block).target;
            assert_ne!(exit, header);
            assert_eq!(edge(when_false.target).target, exit);
            assert_eq!(
                work.blocks
                    .iter()
                    .filter(|block| edges(block).iter().any(|e| e.target == exit))
                    .map(|block| block.id)
                    .collect::<BTreeSet<_>>(),
                BTreeSet::from([explicit.block, when_false.target])
            );
            // Exact matching outer transport on both real loop exits.
            let [rank] = work
                .block(exit)
                .unwrap()
                .parameters
                .iter()
                .enumerate()
                .filter_map(|(rank, value)| older_values.contains(value).then_some(rank))
                .collect::<Vec<_>>()[..]
            else {
                panic!("one stable outer exit column")
            };
            for from in [explicit.block, when_false.target] {
                let incoming = edge(from);
                assert!(older_values.contains(&incoming.arguments[rank]));
                assert!(
                    incoming
                        .arguments
                        .iter()
                        .all(|arg| !younger_values.contains(arg)
                            && !fresh_values.contains(arg)
                            && !carrier_values.contains(arg))
                );
            }
            Some(exit)
        } else {
            assert_eq!(edge(explicit.block).target, header);
            Some(when_false.target)
        };
        // Every actual predecessor of the while header must carry the same
        // preheader allocation. Neither fresh generation nor nullable
        // carrier may survive those edges.
        let header_row = work.block(header).unwrap();
        let [outer_rank] = header_row
            .parameters
            .iter()
            .enumerate()
            .filter_map(|(rank, value)| older_values.contains(value).then_some(rank))
            .collect::<Vec<_>>()[..]
        else {
            panic!("one transported outer header parameter");
        };
        let predecessors = work
            .blocks
            .iter()
            .flat_map(|block| {
                edges(block)
                    .into_iter()
                    .filter(move |edge| edge.target == header)
                    .map(move |edge| (block.id, edge))
            })
            .collect::<Vec<_>>();
        assert_eq!(
            predecessors.len(),
            if transfer == MixedLoopTransfer::Break {
                2
            } else {
                3
            }
        );
        assert!(
            predecessors
                .iter()
                .any(|(block, _)| *block == natural.block)
        );
        assert_eq!(
            predecessors
                .iter()
                .any(|(block, _)| *block == explicit.block),
            transfer == MixedLoopTransfer::Continue
        );
        for (_, incoming) in predecessors {
            assert!(older_values.contains(&incoming.arguments[outer_rank]));
            assert!(
                incoming
                    .arguments
                    .iter()
                    .all(|arg| !younger_values.contains(arg)
                        && !fresh_values.contains(arg)
                        && !carrier_values.contains(arg))
            );
        }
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
        let [outer_drop] = older_drops.as_slice() else {
            panic!("one actual lexical outer retirement");
        };
        assert_eq!(younger_drops.len(), 2);
        for carrier in [explicit, natural] {
            let [young] = younger_drops
                .iter()
                .copied()
                .filter(|row| row.block == carrier.block)
                .collect::<Vec<_>>()[..]
            else {
                panic!("one younger cleanup on this authored exit");
            };
            assert!(position(young) < position(carrier));
            assert_ne!(outer_drop.block, carrier.block);
        }
        let post_source = text.find("show(older)").unwrap();
        let show = emitted(declaration(&names, "show"));
        let [post] = work
            .instructions
            .iter()
            .filter(|row| {
                matches!(&row.operation,Operation::DirectCall{callee,..} if *callee==show.id())
                    && matches!(row.origin,Origin::Source(span) if span.start()==post_source)
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual lexical post-loop show");
        };
        let Operation::DirectCall {
            arguments,
            receiver: None,
            ..
        } = &post.operation
        else {
            panic!("ordinary post-loop call");
        };
        let [EntityId::Loan(loan)] = arguments.as_slice() else {
            panic!("actual borrowed outer");
        };
        let begin = result_definition(work, EntityId::Loan(*loan));
        let Operation::BorrowBegin {
            place,
            kind: LoanKind::Shared,
        } = begin.operation
        else {
            panic!("actual Shared loan");
        };
        let root = result_definition(work, EntityId::Place(place));
        let Operation::RootPlace { owner } = root.operation else {
            panic!("actual outer place");
        };
        assert!(older_values.contains(&EntityId::Value(owner)));
        let [end] = work
            .instructions
            .iter()
            .filter(
                |row| matches!(row.operation,Operation::BorrowEnd{loan:actual} if actual==*loan),
            )
            .collect::<Vec<_>>()[..]
        else {
            panic!("single post-loop loan end");
        };
        assert_eq!(post.block, outer_drop.block);
        assert_eq!(end.block, post.block);
        assert!(position(post) < position(end) && position(end) < position(outer_drop));
        assert!(reached(work, header, when_false.target, post.block, None));
        assert_eq!(
            reached(work, header, body, post.block, None),
            transfer == MixedLoopTransfer::Break
        );
        if transfer == MixedLoopTransfer::Break {
            assert!(reached(work, header, explicit.block, post.block, None));
            assert!(!reached(work, header, natural.block, post.block, None));
        }
        crate::llvm::render_verified_program(&program)
            .expect("LP-X04 compound SSA verifies through LLVM");
    }
}
