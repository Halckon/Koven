//! Actual prepared Unit/Refine consumer, not ordinary Unit/Project route census.
//! The existing mixed-loop entry authenticates this same source and ownership nonce,
//! reaches the selected caller, and requires CallableRoute::Refine before emission;
//! it does not currently record an emitted-route census label.
use super::*;
use crate::ssa::model::{
    Block, BlockId, Definition, Edge, EntityId, Function, Instruction, LoanKind, Operation, Origin,
    TerminatorKind,
};
use lang_frontend::{
    ownership_checking::{
        MixedLoopTransfer, UnitDropPoint, UnitLoanTarget, prepare_mixed_loop_cleanup,
    },
    type_checking::{UnitExpressionId, complete_compilation_unit_types},
};

fn edges(block: &Block) -> Vec<&Edge> {
    match &block.terminator.as_ref().expect("verified block").kind {
        TerminatorKind::Branch(edge) => vec![edge],
        TerminatorKind::Conditional {
            when_true,
            when_false,
            ..
        } => vec![when_true, when_false],
        TerminatorKind::NullableBranch {
            when_null,
            when_non_null,
            ..
        }
        | TerminatorKind::NullableLoanBranch {
            when_null,
            when_non_null,
            ..
        } => vec![when_null, when_non_null],
        _ => Vec::new(),
    }
}

// Propagate only across actual argument/parameter positions, then require ALL
// actual incoming edges for each reached parameter. A single good predecessor
// cannot certify an unrelated owner. The monotone set terminates on loops.
fn transported(function: &Function, seeds: &[EntityId]) -> BTreeSet<EntityId> {
    let mut known: BTreeSet<_> = seeds.iter().copied().collect();
    loop {
        let before = known.len();
        for predecessor in &function.blocks {
            for edge in edges(predecessor) {
                let target = function.block(edge.target).unwrap();
                assert_eq!(edge.arguments.len(), target.parameters.len());
                for (&argument, &parameter) in edge.arguments.iter().zip(&target.parameters) {
                    if known.contains(&argument) {
                        known.insert(parameter);
                    }
                }
            }
        }
        if known.len() == before {
            break;
        }
    }
    for &entity in &known {
        if let Definition::BlockParameter { block, index } =
            function.entity(entity).unwrap().definition
        {
            let incoming = function
                .blocks
                .iter()
                .flat_map(edges)
                .filter(|edge| edge.target == block)
                .collect::<Vec<_>>();
            assert!(!incoming.is_empty());
            assert!(
                incoming
                    .iter()
                    .all(|edge| known.contains(&edge.arguments[index])),
                "unrelated incoming storage for {entity:?}"
            );
        }
    }
    known
}

fn reached(
    function: &Function,
    header: BlockId,
    start: BlockId,
    target: BlockId,
    avoid: Option<BlockId>,
) -> bool {
    let mut todo = vec![start];
    let mut seen = BTreeSet::new();
    while let Some(block) = todo.pop() {
        if block == header || Some(block) == avoid || !seen.insert(block) {
            continue;
        }
        if block == target {
            return true;
        }
        todo.extend(
            function
                .block(block)
                .unwrap()
                .terminator
                .as_ref()
                .unwrap()
                .kind
                .targets(),
        );
    }
    false
}

fn result_definition(function: &Function, entity: EntityId) -> &Instruction {
    let Definition::InstructionResult { instruction, .. } =
        function.entity(entity).unwrap().definition
    else {
        panic!("actual instruction result {entity:?}")
    };
    function.instruction(instruction).unwrap()
}

#[test]
fn lp01_common_outer_borrow_emits_actual_prepared_refine_chain_and_both_cleanup_edges() {
    const SOURCE: &str = include_str!(
        "../../../../../conformance/refine-extended/pending/lp01_outer_live_fresh_carrier.ko"
    );
    assert_common_outer_physical(SOURCE, "outer", false);
}

#[test]
fn lp01_two_outer_common_borrow_emits_actual_older_chain_and_both_cleanup_edges() {
    const SOURCE: &str = include_str!(
        "../../../../../conformance/refine-extended/pending/lp01_two_invariant_outer_fresh_carrier.ko"
    );
    assert_common_outer_physical(SOURCE, "older", true);
}

fn assert_common_outer_physical(source: &str, root: &str, pair: bool) {
    let anchor = "        take = !take\n";
    assert_eq!(source.matches(anchor).count(), 1);
    let common_call = format!("show({root})");
    let text = source.replacen(anchor, &format!("        {common_call}\n{anchor}"), 1);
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
        assert_eq!(plan.transfer, MixedLoopTransfer::Continue);
        let (outer, younger) = match plan.invariant_outers() {
            [only] if !pair => {
                assert_eq!(plan.invariant_outer().unwrap().symbol(), only.symbol());
                (only, None)
            }
            [older, younger] if pair => {
                assert!(plan.invariant_outer().is_none());
                assert!(younger.common_borrow().is_none());
                assert_ne!(older.symbol(), younger.symbol());
                assert_eq!(older.function_body(), younger.function_body());
                (older, Some(younger))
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
        let younger_values = younger.map(|younger| {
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
        if let Some(younger_values) = &younger_values {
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
        let header = edge(explicit.block).target;
        assert_eq!(edge(natural.block).target, header);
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
        assert!(!reached(work, header, body, post.block, None));
        if let Some((younger, younger_values)) = younger.zip(younger_values.as_ref()) {
            // The younger owner is distinct and remains untouched by every
            // executable instruction on the actual body-to-backedge region.
            assert!(work.instructions.iter().all(|instruction| {
                !reached(work, header, body, instruction.block, None)
                    || instruction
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
            assert!(!reached(work, header, body, young_post.block, None));
            assert_eq!(young_post.block, post.block);
            let instructions = &work.block(post.block).unwrap().instructions;
            assert!(
                instructions
                    .iter()
                    .position(|id| *id == young_post.id)
                    .unwrap()
                    < instructions.iter().position(|id| *id == post.id).unwrap()
            );
            crate::llvm::render_verified_program(&program)
                .expect("actual prepared two-root common-tail SSA verifies through LLVM");
        }
    }
}

#[test]
fn lp01_two_outer_bare_break_emits_actual_refine_edges_and_lexical_drop_order() {
    use crate::ssa::model::{ComparisonOperator, ScalarConstant};
    const SOURCE: &str = include_str!(
        "../../../../../conformance/refine-extended/pending/lp01_two_invariant_outer_fresh_carrier.ko"
    );
    assert_eq!(SOURCE.matches("continue").count(), 1);
    let text = SOURCE.replacen("continue", "break", 1);
    for rooted in [false, true] {
        let mut sources = SourceMap::new();
        let (source, parsed) = parsed(&mut sources, "lp01-two-outer-break.ko", &text);
        let inputs = [if rooted {
            SourceUnitInput::new("root", "lp01-two-outer-break.ko", source, &parsed)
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
        let proof = proof.expect("actual bare Break proof for this Unit");
        let plan = proof
            .validated_plan_with_invariant_outer(&typed, &receipt, &owned)
            .expect("actual scoped pair");
        let [older, younger] = plan.invariant_outers() else {
            panic!("exact two invariant owners")
        };
        assert_eq!(plan.transfer, MixedLoopTransfer::Break);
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
        let exit = edge(explicit.block).target;
        let header = edge(natural.block).target;
        assert_ne!(exit, header);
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
            panic!("actual loop header");
        };
        let body = when_true.target;
        assert_eq!(edge(when_false.target).target, exit);
        // Authenticate the actual branch by its control span and by the exact
        // comparison result; a same-span compare with inverted operator or a
        // different right operand does not certify the submitted source.
        let branch_for = |condition_site: UnitExpressionId,
                          control_origin: Origin,
                          expected_operator: ComparisonOperator,
                          expected_bound: i128| {
            let [comparison] = work
                .instructions
                .iter()
                .filter(|i| {
                    i.origin == Origin::Source(span(condition_site))
                        && matches!(i.operation, Operation::Compare { .. })
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("unique authored scalar comparison")
            };
            let Operation::Compare {
                operator, right, ..
            } = comparison.operation
            else {
                unreachable!()
            };
            assert_eq!(operator, expected_operator);
            let lang_frontend::parser::Expression::Binary {
                right: authored_right,
                ..
            } = ast
                .expressions()
                .get(condition_site.expression())
                .unwrap()
                .payload()
            else {
                panic!("authored binary guard")
            };
            let right_span = ast.expressions().get(*authored_right).unwrap().span();
            assert_eq!(
                sources.slice(right_span).unwrap(),
                expected_bound.to_string()
            );
            let [literal] = work
                .instructions
                .iter()
                .filter(|i| {
                    i.origin == Origin::Source(right_span)
                        && matches!(i.operation, Operation::Constant(_))
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("unique actual authored right literal")
            };
            assert_eq!(
                literal.operation,
                Operation::Constant(ScalarConstant::Integer(expected_bound))
            );
            let [literal_value] = literal.results.as_slice() else {
                panic!("one literal value")
            };
            assert!(transported(work, &[*literal_value]).contains(&EntityId::Value(right)));
            let [EntityId::Value(value)] = comparison.results.as_slice() else {
                panic!("condition value")
            };
            let [branch] = work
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
                    (term.origin == control_origin).then_some((
                        b.id,
                        *condition,
                        when_true.target,
                        when_false.target,
                    ))
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("unique source-qualified branch using that exact comparison")
            };
            let (block, actual, taken, missed) = branch;
            assert_eq!(actual, *value);
            (block, taken, missed)
        };
        assert_eq!(
            branch_for(
                plan.loop_scope.1,
                Origin::Source(span(plan.loop_scope.1)),
                ComparisonOperator::LessThan,
                4
            ),
            (header, body, when_false.target)
        );
        let (guard, taken, missed) = branch_for(
            plan.guard.1,
            Origin::Source(span(plan.guard.0)),
            ComparisonOperator::Equal,
            3,
        );
        assert_eq!(taken, explicit.block, "authored true guard breaks");

        // The split's authored `take` is the actual transported Boolean: its
        // initial false and per-round logical negation feed the same state.
        // Match source-specific operations (never a same-typed unrelated Boolean).
        let lang_frontend::parser::Expression::If { condition, .. } = ast
            .expressions()
            .get(plan.split.0.expression())
            .unwrap()
            .payload()
        else {
            panic!("actual authored split")
        };
        assert_eq!(
            sources.slice(ast.expressions().get(*condition).unwrap().span()),
            Ok("take")
        );
        let exact_span = |text: &str| {
            let [site] = ast
                .expressions()
                .iter()
                .filter_map(|(_, node)| {
                    (sources.slice(node.span()) == Ok(text)).then_some(node.span())
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one authored scalar site for {text}")
            };
            site
        };
        let initial_span = exact_span("false");
        let toggle_span = exact_span("!take");
        let [initial] = work
            .instructions
            .iter()
            .filter(|i| {
                i.origin == Origin::Source(initial_span)
                    && matches!(i.operation, Operation::Constant(_))
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one authored initial Boolean")
        };
        assert_eq!(
            initial.operation,
            Operation::Constant(ScalarConstant::Boolean(false))
        );
        let [initial_value] = initial.results.as_slice() else {
            panic!("one initial value")
        };
        let [toggle] = work
            .instructions
            .iter()
            .filter(|i| {
                i.origin == Origin::Source(toggle_span)
                    && matches!(i.operation, Operation::BooleanNot { .. })
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one authored logical negation")
        };
        let Operation::BooleanNot { operand } = toggle.operation else {
            unreachable!()
        };
        let [next_value] = toggle.results.as_slice() else {
            panic!("one next Boolean")
        };
        let take_values = transported(work, &[*initial_value, *next_value]);
        assert!(take_values.contains(&EntityId::Value(operand)));
        let [split_branch] = work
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
                (term.origin == split_origin).then_some((
                    b.id,
                    *condition,
                    when_true.target,
                    when_false.target,
                ))
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual source-qualified split branch consuming take")
        };
        let (split_block, actual_take, consumed, retained) = split_branch;
        assert!(take_values.contains(&EntityId::Value(actual_take)));
        assert!(reached(work, header, body, split_block, Some(join)));
        assert!(reached(work, header, join, toggle.block, Some(exit)));
        assert!(!reached(work, header, body, toggle.block, Some(join)));
        assert!(reached(work, header, toggle.block, guard, Some(exit)));
        assert!(reached(work, header, consumed, moved.block, Some(join)));
        assert!(!reached(work, header, consumed, wrap.block, Some(join)));
        assert!(reached(work, header, retained, wrap.block, Some(join)));
        assert!(!reached(work, header, retained, moved.block, Some(join)));
        assert!(reached(work, header, body, join, Some(exit)));
        assert!(reached(work, header, join, guard, Some(exit)));
        assert!(!reached(work, header, body, guard, Some(join)));
        assert!(reached(work, header, missed, natural.block, Some(exit)));
        assert!(!reached(work, header, missed, explicit.block, Some(exit)));
        assert!(!reached(work, header, taken, natural.block, Some(exit)));
        assert_eq!(
            work.blocks
                .iter()
                .filter(|b| edges(b).iter().any(|e| e.target == exit))
                .map(|b| b.id)
                .collect::<BTreeSet<_>>(),
            BTreeSet::from([explicit.block, when_false.target])
        );

        let [old_post] = drops(&older_values)[..] else {
            panic!("one older lexical drop")
        };
        let [young_post] = drops(&younger_values)[..] else {
            panic!("one younger lexical drop")
        };
        assert_eq!(
            old_post.origin,
            Origin::Source(older.post_drop().value_origin())
        );
        assert_eq!(
            young_post.origin,
            Origin::Source(younger.post_drop().value_origin())
        );
        assert_eq!(young_post.block, old_post.block);
        assert!(position(young_post) < position(old_post));
        assert!(reached(work, header, exit, old_post.block, None));
        assert!(!reached(work, header, body, old_post.block, Some(exit)));
        assert!(work.instructions.iter().all(|i| {
            !reached(work, header, body, i.block, Some(exit))
                || i.operation
                    .entities()
                    .iter()
                    .chain(&i.results)
                    .all(|e| !older_values.contains(e) && !younger_values.contains(e))
        }));
        crate::llvm::render_verified_program(&program)
            .expect("actual two-root Break SSA verifies through LLVM");
    }
}
