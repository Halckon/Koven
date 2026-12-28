use super::*;

pub(super) fn assert_common_outer_physical(
    source: &str,
    root: &str,
    pair: bool,
    transfer: MixedLoopTransfer,
) {
    let anchor = "        take = !take\n";
    assert_eq!(source.matches(anchor).count(), 1);
    let common_call = format!("show({root})");
    let text = source
        .replacen(anchor, &format!("        {common_call}\n{anchor}"), 1)
        .replacen(
            "continue",
            if transfer == MixedLoopTransfer::Break {
                "break"
            } else {
                "continue"
            },
            1,
        );
    let mut occurrences = text.match_indices(common_call.as_str());
    let common_offset = occurrences.next().unwrap().0;
    assert!(occurrences.next().unwrap().0 > common_offset && occurrences.next().is_none());
    for rooted in [false, true] {
        let mut sources = SourceMap::new();
        let (source, parsed) = parsed(&mut sources, "lp01-outer-common.ko", &text);
        let inputs = [if rooted {
            SourceUnitInput::new("root", "lp01-outer-common.ko", source, &parsed)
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
        assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
        let proof =
            proof.expect("the original common-tail source must have a real mixed-loop proof");
        let plan = proof
            .validated_plan_with_invariant_outer(&typed, &receipt, &owned)
            .expect("same transaction");
        assert!(proof.validated_plan(&typed, &receipt, &owned).is_none());
        assert_eq!(plan.transfer, transfer);
        let (outer, peer) = match plan.invariant_outers() {
            [only] if !pair => {
                assert_eq!(plan.invariant_outer().unwrap().symbol(), only.symbol());
                (only, None)
            }
            [older, younger] if pair => {
                assert!(plan.invariant_outer().is_none());
                assert_ne!(older.symbol(), younger.symbol());
                assert_eq!(older.function_body(), younger.function_body());
                let (selected, untouched) = if root == "younger" {
                    (younger, older)
                } else {
                    (older, younger)
                };
                assert!(untouched.common_borrow().is_none());
                (selected, Some(untouched))
            }
            _ => panic!("exact original invariant root count"),
        };
        let borrow = outer.common_borrow().unwrap();
        let ast = parsed.ast();
        let span = |id: UnitExpressionId| ast.expressions().get(id.expression()).unwrap().span();
        let call_span = span(borrow.call());
        assert_eq!(call_span.start(), common_offset);
        assert_eq!(sources.slice(call_span), Ok(common_call.as_str()));
        assert_eq!(sources.slice(span(borrow.argument())), Ok(root));
        assert!(
            matches!(borrow.loan().target(), UnitLoanTarget::Place(place) if place.is_root() && place.root() == outer.symbol())
        );
        let point = UnitDropPoint::CallReturn(borrow.call());
        assert!(
            !owned
                .direct_call_loan_ends()
                .iter()
                .any(|end| end.point() == point || end.loan().call() == borrow.call())
        );
        let end = borrow
            .completed_end()
            .expect("actual scoped source loan end");
        assert_eq!(end.loan(), borrow.loan());
        assert_eq!(end.point(), point);
        assert_eq!(end.preceding_drops(), 0);
        assert_eq!(end.preceding_call_loan_ends(), 0);
        let main = declaration(&names, "main");
        let work_decl = declaration(&names, "work");
        let show_decl = declaration(&names, "show");
        assert_eq!(show_decl, borrow.callee());
        let sink_decl = declaration(&names, "sink");
        assert_eq!(sink_decl, plan.move_call.2);
        let declaration_span = |id: DeclarationId| {
            let declaration_row = &names.names().index().declarations()[id.index()];
            assert_eq!(declaration_row.id(), id);
            ast.items().get(declaration_row.root()).unwrap().span()
        };
        let (program, entry) = crate::ssa::unit_lower::lower_prepared_mixed_loop_unit(
            (&sources, &inputs),
            &names,
            &typed,
            &owned,
            &receipt,
            &proof,
            main,
        )
        .expect("real prepared mixed-loop entry emits only through the selected Refine consumer");
        crate::ssa::verify::verify_program(&program).unwrap();
        let module = program.module(entry.module()).unwrap();
        let emitted = |id| {
            let origin = Origin::Source(declaration_span(id));
            let [function] = module
                .functions
                .iter()
                .filter(|f| f.origin == origin)
                .collect::<Vec<_>>()[..]
            else {
                panic!("one source-identified function for {id:?}")
            };
            function
        };
        let work = emitted(work_decl);
        let show = emitted(show_decl);
        let sink = emitted(sink_decl);
        let main_body = emitted(main);
        assert_eq!(main_body.id(), entry);
        assert_eq!(main_body.instructions.iter().filter(|i| matches!(i.operation, Operation::DirectCall { callee, .. } if callee == work.id())).count(), 1);
        let allocation = |formation: UnitExpressionId| {
            let [instruction] = work
                .instructions
                .iter()
                .filter(|i| {
                    i.origin == Origin::Source(span(formation))
                        && matches!(i.operation, Operation::HeapAllocate { .. })
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("actual allocation for {formation:?}")
            };
            let [EntityId::Value(owner)] = instruction.results.as_slice() else {
                panic!("one allocated owner")
            };
            EntityId::Value(*owner)
        };
        let outer_values = transported(work, &[allocation(outer.formation())]);
        let fresh_values = transported(work, &[allocation(plan.generation.1)]);
        assert!(outer_values.is_disjoint(&fresh_values));
        let peer_values = peer.map(|younger| {
            let values = transported(work, &[allocation(younger.formation())]);
            assert!(values.is_disjoint(&outer_values));
            assert!(values.is_disjoint(&fresh_values));
            values
        });
        let [call] = work.instructions.iter().filter(|i| i.origin == Origin::Source(call_span) && matches!(i.operation, Operation::DirectCall { callee, .. } if callee == show.id())).collect::<Vec<_>>()[..] else { panic!("one actual common call, not lexical tail") };
        let Operation::DirectCall {
            receiver: None,
            arguments,
            ..
        } = &call.operation
        else {
            panic!("ordinary call")
        };
        let [EntityId::Loan(loan)] = arguments.as_slice() else {
            panic!("one shared loan argument")
        };
        let begin = result_definition(work, EntityId::Loan(*loan));
        let Operation::BorrowBegin {
            place,
            kind: LoanKind::Shared,
        } = begin.operation
        else {
            panic!("real Shared begin")
        };
        assert_eq!(begin.origin, Origin::Source(span(borrow.argument())));
        let place_row = result_definition(work, EntityId::Place(place));
        let Operation::RootPlace { owner } = place_row.operation else {
            panic!("real outer root place")
        };
        assert!(outer_values.contains(&EntityId::Value(owner)));
        let [end] = work
            .instructions
            .iter()
            .filter(
                |i| matches!(i.operation, Operation::BorrowEnd { loan: ended } if ended == *loan),
            )
            .collect::<Vec<_>>()[..]
        else {
            panic!("real single end")
        };
        let common_block = work.block(call.block).unwrap();
        let chain = [place_row.id, begin.id, call.id, end.id];
        assert!(
            common_block
                .instructions
                .windows(4)
                .any(|window| window == chain)
        );
        let confined = [EntityId::Place(place), EntityId::Loan(*loan)];
        assert!(work.instructions.iter().all(|i| {
            chain.contains(&i.id)
                || i.operation
                    .entities()
                    .iter()
                    .chain(&i.results)
                    .all(|e| !confined.contains(e))
        }));
        assert!(work.blocks.iter().all(|b| {
            b.parameters
                .iter()
                .chain(&b.terminator.as_ref().unwrap().kind.entities())
                .all(|e| !confined.contains(e))
        }));

        // The actual split merges retained fresh owner vs empty nullable value;
        // both independent cleanup blocks retire THAT carrier, not the outer root.
        let [wrap] = work.instructions.iter().filter(|i| matches!(i.operation, Operation::NullableWrap { owner, .. } if fresh_values.contains(&EntityId::Value(owner)))).collect::<Vec<_>>()[..] else { panic!("actual retained generation wrapping") };
        let Operation::NullableWrap { nullable, .. } = wrap.operation else {
            unreachable!()
        };
        let [null] = work.instructions.iter().filter(|i| matches!(i.operation, Operation::NullableNull { nullable: actual } if actual == nullable)).collect::<Vec<_>>()[..] else { panic!("actual consumed generation empty arm") };
        let [wrapped] = wrap.results.as_slice() else {
            panic!("one wrapped entity")
        };
        let [empty] = null.results.as_slice() else {
            panic!("one empty entity")
        };
        let edge = |block: BlockId| {
            let TerminatorKind::Branch(edge) =
                &work.block(block).unwrap().terminator.as_ref().unwrap().kind
            else {
                panic!("actual split branch")
            };
            edge
        };
        let retained_edge = edge(wrap.block);
        let consumed_edge = edge(null.block);
        assert_ne!(wrap.block, null.block);
        assert_eq!(retained_edge.target, consumed_edge.target);
        assert_eq!(wrap.origin, Origin::Source(span(plan.split.0)));
        assert_eq!(null.origin, Origin::Source(span(plan.split.0)));
        let join = retained_edge.target;
        let incoming: BTreeSet<_> = work
            .blocks
            .iter()
            .filter(|block| edges(block).iter().any(|edge| edge.target == join))
            .map(|block| block.id)
            .collect();
        assert_eq!(incoming, BTreeSet::from([wrap.block, null.block]));
        let carrier_index = retained_edge
            .arguments
            .iter()
            .position(|entity| entity == wrapped)
            .unwrap();
        assert_eq!(
            retained_edge
                .arguments
                .iter()
                .filter(|entity| *entity == wrapped)
                .count(),
            1
        );
        assert_eq!(
            consumed_edge
                .arguments
                .iter()
                .filter(|entity| *entity == empty)
                .count(),
            1
        );
        assert_eq!(consumed_edge.arguments[carrier_index], *empty);
        let carrier = work.block(join).unwrap().parameters[carrier_index];
        let carrier_values = transported(work, &[*wrapped, *empty]);
        assert!(carrier_values.contains(&carrier));
        assert!(carrier_values.is_disjoint(&outer_values));
        if let Some(younger_values) = &peer_values {
            assert!(carrier_values.is_disjoint(younger_values));
        }
        let [moved] = work.instructions.iter().filter(|i| i.origin == Origin::Source(span(plan.move_call.0)) && matches!(&i.operation, Operation::DirectCall { callee, arguments, .. } if *callee == sink.id() && matches!(arguments.as_slice(), [value] if fresh_values.contains(value)))).collect::<Vec<_>>()[..] else { panic!("real conditional transfer into sink") };
        assert_eq!(moved.block, null.block);
        let absent_rows = &work.block(null.block).unwrap().instructions;
        assert!(
            absent_rows.iter().position(|id| *id == moved.id).unwrap()
                < absent_rows.iter().position(|id| *id == null.id).unwrap()
        );
        let drops: Vec<_> = work.instructions.iter().filter(|i| matches!(i.operation, Operation::Drop { owner } if carrier_values.contains(&EntityId::Value(owner)))).collect();
        assert_eq!(drops.len(), 2);
        let explicit = drops
            .iter()
            .find(|i| i.origin == Origin::Source(span(plan.guard.3)))
            .unwrap();
        let body_span = ast
            .statements()
            .get(plan.loop_scope.2.statement())
            .unwrap()
            .span();
        let natural = drops
            .iter()
            .find(|i| i.origin == Origin::Source(body_span))
            .unwrap();
        assert_ne!(explicit.block, natural.block);
        let header = edge(natural.block).target;
        let explicit_target = edge(explicit.block).target;
        if transfer == MixedLoopTransfer::Break {
            assert_ne!(explicit_target, header);
        } else {
            assert_eq!(explicit_target, header);
        }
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
        // Authenticate the actual source-qualified true guard, including its
        // comparison and transported right bound rather than merely reachability.
        use crate::ssa::model::{ComparisonOperator, ScalarConstant};
        let [guard_compare] = work
            .instructions
            .iter()
            .filter(|row| {
                row.origin == Origin::Source(span(plan.guard.1))
                    && matches!(row.operation, Operation::Compare { .. })
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one exact guard comparison")
        };
        let Operation::Compare {
            operator: ComparisonOperator::Equal,
            right,
            ..
        } = guard_compare.operation
        else {
            panic!("actual i == 3")
        };
        let lang_frontend::parser::Expression::Binary {
            right: authored_right,
            ..
        } = ast
            .expressions()
            .get(plan.guard.1.expression())
            .unwrap()
            .payload()
        else {
            panic!("authored guard")
        };
        let right_span = ast.expressions().get(*authored_right).unwrap().span();
        assert_eq!(sources.slice(right_span), Ok("3"));
        let [literal] = work
            .instructions
            .iter()
            .filter(|row| {
                row.origin == Origin::Source(right_span)
                    && row.operation == Operation::Constant(ScalarConstant::Integer(3))
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one exact bound producer")
        };
        let [literal_value] = literal.results.as_slice() else {
            panic!("one bound")
        };
        assert!(transported(work, &[*literal_value]).contains(&EntityId::Value(right)));
        let [EntityId::Value(guard_result)] = guard_compare.results.as_slice() else {
            panic!("one guard result")
        };
        let [guard_origin] = work
            .blocks
            .iter()
            .filter(|block| {
                block.terminator.as_ref().is_some_and(|term| {
                    term.origin == Origin::Source(span(plan.guard.0))
                        && matches!(term.kind, TerminatorKind::Conditional { .. })
                })
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual guarded transfer")
        };
        let TerminatorKind::Conditional {
            condition,
            when_true: taken,
            when_false: missed,
        } = &guard_origin.terminator.as_ref().unwrap().kind
        else {
            unreachable!()
        };
        assert_eq!(*condition, *guard_result);
        assert_eq!(taken.target, explicit.block);
        assert!(!reached(work, header, missed.target, explicit.block, None));
        assert!(reached(work, header, missed.target, natural.block, None));
        super::round_state::assert_take_split(
            work,
            &parsed,
            &sources,
            &names,
            plan.split.0,
            super::round_state::SplitEdges {
                header,
                body,
                explicit: explicit.block,
                natural: natural.block,
                transfer,
                join,
                guard: guard_origin.id,
                moved: moved.block,
                wrapped: wrap.block,
                exit: (transfer == MixedLoopTransfer::Break).then_some(explicit_target),
            },
        );
        super::round_state::assert_round_i(
            work,
            &parsed,
            &sources,
            &names,
            [plan.loop_scope.1, plan.guard.1],
            [header, explicit.block, natural.block],
            transfer,
        );
        assert!(reached(work, header, body, join, None));
        assert!(reached(work, header, join, common_block.id, None));
        assert!(!reached(work, header, body, common_block.id, Some(join)));
        for cleanup in [explicit.block, natural.block] {
            assert_ne!(common_block.id, cleanup);
            assert!(reached(work, header, common_block.id, cleanup, None));
            assert!(!reached(work, header, body, cleanup, Some(common_block.id)));
        }
        let [post] = work.instructions.iter().filter(|i| matches!(i.operation, Operation::Drop { owner } if outer_values.contains(&EntityId::Value(owner)))).collect::<Vec<_>>()[..] else { panic!("unique outer lexical retirement") };
        assert_eq!(
            post.origin,
            Origin::Source(outer.post_drop().value_origin())
        );
        assert!(reached(work, header, when_false.target, post.block, None));
        if transfer == MixedLoopTransfer::Break {
            assert!(reached(
                work,
                header,
                when_false.target,
                explicit_target,
                None
            ));
            assert!(reached(work, header, explicit_target, post.block, None));
            assert!(!reached(
                work,
                header,
                body,
                post.block,
                Some(explicit.block)
            ));
        } else {
            assert!(!reached(work, header, body, post.block, None));
        }
        if let Some((younger, younger_values)) = peer.zip(peer_values.as_ref()) {
            // The younger owner is distinct and remains untouched by every
            // executable instruction on the actual body-to-backedge region.
            assert!(work.instructions.iter().all(|instruction| {
                !reached(
                    work,
                    header,
                    body,
                    instruction.block,
                    (transfer == MixedLoopTransfer::Break).then_some(explicit_target),
                ) || instruction
                    .operation
                    .entities()
                    .iter()
                    .chain(&instruction.results)
                    .all(|entity| !younger_values.contains(entity))
            }));
            let [young_post] = work
                .instructions
                .iter()
                .filter(|i| {
                    matches!(i.operation,
                Operation::Drop { owner } if younger_values.contains(&EntityId::Value(owner)))
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual younger lexical retirement")
            };
            assert_eq!(
                young_post.origin,
                Origin::Source(younger.post_drop().value_origin())
            );
            assert!(reached(
                work,
                header,
                when_false.target,
                young_post.block,
                None
            ));
            if transfer == MixedLoopTransfer::Break {
                assert!(reached(
                    work,
                    header,
                    explicit_target,
                    young_post.block,
                    None
                ));
                assert!(!reached(
                    work,
                    header,
                    body,
                    young_post.block,
                    Some(explicit.block)
                ));
            } else {
                assert!(!reached(work, header, body, young_post.block, None));
            }
            assert_eq!(young_post.block, post.block);
            let instructions = &work.block(post.block).unwrap().instructions;
            let selected_post = instructions.iter().position(|id| *id == post.id).unwrap();
            let peer_post = instructions
                .iter()
                .position(|id| *id == young_post.id)
                .unwrap();
            if root == "younger" {
                assert!(selected_post < peer_post);
            } else {
                assert!(peer_post < selected_post);
            }
            crate::llvm::render_verified_program(&program)
                .expect("actual prepared two-root common-tail SSA verifies through LLVM");
        }
    }
}
