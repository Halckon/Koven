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
    common_tail::assert_common_outer_physical(SOURCE, "outer", false, MixedLoopTransfer::Continue);
}

#[test]
fn lp01_two_outer_common_borrow_emits_actual_older_chain_and_both_cleanup_edges() {
    const SOURCE: &str = include_str!(
        "../../../../../conformance/refine-extended/pending/lp01_two_invariant_outer_fresh_carrier.ko"
    );
    common_tail::assert_common_outer_physical(SOURCE, "older", true, MixedLoopTransfer::Continue);
}

#[test]
fn lp01_two_outer_common_borrow_emits_approved_root_transfer_edges() {
    const SOURCE: &str = include_str!(
        "../../../../../conformance/refine-extended/pending/lp01_two_invariant_outer_fresh_carrier.ko"
    );
    common_tail::assert_common_outer_physical(SOURCE, "older", true, MixedLoopTransfer::Break);
    common_tail::assert_common_outer_physical(SOURCE, "younger", true, MixedLoopTransfer::Continue);
}

mod common_tail;
mod invariant_peer;
mod nested_break;
mod round_state;
mod same_round_transfer;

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
                transfer: MixedLoopTransfer::Break,
                join,
                guard,
                moved: moved.block,
                wrapped: wrap.block,
                exit: Some(exit),
            },
        );
        round_state::assert_round_i(
            work,
            &parsed,
            &sources,
            &names,
            [plan.loop_scope.1, plan.guard.1],
            [header, explicit.block, natural.block],
            MixedLoopTransfer::Break,
        );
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
