//! Actual source-qualified SSA/LLVM oracle for the approved inner lexical Break.
use super::*;

#[test]
fn lp_x05_nested_break_emits_real_inner_exit_and_outer_carrier_cleanup() {
    const ORIGINAL: &str = include_str!(
        "../../../../../../conformance/refine-extended/pending/lp01_two_invariant_outer_fresh_carrier.ko"
    );
    let anchor = "        i = i + 1\n";
    let addition = "        while (i < 5) { println(\"inner\"); break }\n";
    assert_eq!(ORIGINAL.matches(anchor).count(), 1);
    let text = ORIGINAL.replacen(anchor, &format!("{anchor}{addition}"), 1);
    for rooted in [false, true] {
        let mut sources = SourceMap::new();
        let (source, parsed) = parsed(&mut sources, "lp-x05-nested-break.ko", &text);
        let inputs = [if rooted {
            SourceUnitInput::new("root", "lp-x05-nested-break.ko", source, &parsed)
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
        let proof = proof.expect("actual narrow nested Break receipt");
        let plan = proof
            .validated_plan_with_invariant_outer(&typed, &receipt, &owned)
            .expect("same transaction");
        assert_eq!(plan.transfer, MixedLoopTransfer::Continue);
        let site = plan.nested_break().unwrap();
        let [older, younger] = plan.invariant_outers() else {
            panic!("two actual invariant roots");
        };
        let main = declaration(&names, "main");
        let (mut program, entry) = crate::ssa::unit_lower::lower_prepared_mixed_loop_unit(
            (&sources, &inputs),
            &names,
            &typed,
            &owned,
            &receipt,
            &proof,
            main,
        )
        .unwrap();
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
                panic!("unique actual source function");
            };
            function
        };
        let work = emitted(declaration(&names, "work"));
        let sink = emitted(plan.move_call.2);
        let main_body = emitted(main);
        assert_eq!(main_body.id(), entry);
        assert_eq!(main_body.instructions.iter().filter(|row|matches!(row.operation,Operation::DirectCall{callee,..} if callee==work.id())).count(),1);
        let values = |formation| {
            let [allocation] = work
                .instructions
                .iter()
                .filter(|row| {
                    row.origin == Origin::Source(span(formation))
                        && matches!(row.operation, Operation::HeapAllocate { .. })
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual source owner formation");
            };
            let [value] = allocation.results.as_slice() else {
                panic!("one owner allocation");
            };
            transported(work, &[*value])
        };
        let old = values(older.formation());
        let young = values(younger.formation());
        let fresh = values(plan.generation.1);
        assert!(old.is_disjoint(&young) && old.is_disjoint(&fresh) && young.is_disjoint(&fresh));
        let split_origin = Origin::Source(span(plan.split.0));
        let [wrap]=work.instructions.iter().filter(|row|row.origin==split_origin&&matches!(row.operation,Operation::NullableWrap{owner,..} if fresh.contains(&EntityId::Value(owner)))).collect::<Vec<_>>()[..] else{panic!("one real retained wrap");};
        let Operation::NullableWrap { nullable, .. } = wrap.operation else {
            unreachable!()
        };
        let [null]=work.instructions.iter().filter(|row|row.origin==split_origin&&matches!(row.operation,Operation::NullableNull{nullable:actual} if actual==nullable)).collect::<Vec<_>>()[..] else{panic!("one actual consumed null");};
        let [wrapped] = wrap.results.as_slice() else {
            panic!("one retained value");
        };
        let [empty] = null.results.as_slice() else {
            panic!("one absent value");
        };
        let edge = |block| {
            let TerminatorKind::Branch(edge) =
                &work.block(block).unwrap().terminator.as_ref().unwrap().kind
            else {
                panic!("actual branch at {block:?}");
            };
            edge
        };
        let join = edge(wrap.block).target;
        assert_ne!(wrap.block, null.block);
        assert_eq!(edge(null.block).target, join);
        let [rank] = edge(wrap.block)
            .arguments
            .iter()
            .enumerate()
            .filter_map(|(rank, row)| (row == wrapped).then_some(rank))
            .collect::<Vec<_>>()[..]
        else {
            panic!("carrier rank");
        };
        assert_eq!(edge(null.block).arguments[rank], *empty);
        let carrier = transported(work, &[*wrapped, *empty]);
        assert!(
            carrier.contains(&work.block(join).unwrap().parameters[rank])
                && carrier.is_disjoint(&old)
                && carrier.is_disjoint(&young)
                && carrier.is_disjoint(&fresh)
        );
        let [moved]=work.instructions.iter().filter(|row|row.origin==Origin::Source(span(plan.move_call.0))&&matches!(&row.operation,Operation::DirectCall{callee,receiver:None,arguments} if *callee==sink.id()&&matches!(arguments.as_slice(),[value] if fresh.contains(value)))).collect::<Vec<_>>()[..] else{panic!("exact sink transfer");};
        assert_eq!(moved.block, null.block);
        let position = |row: &Instruction| {
            work.block(row.block)
                .unwrap()
                .instructions
                .iter()
                .position(|id| *id == row.id)
                .unwrap()
        };
        assert!(position(moved) < position(null));
        let drops = |values: &BTreeSet<EntityId>| {
            work.instructions.iter().filter(|row|matches!(row.operation,Operation::Drop{owner} if values.contains(&EntityId::Value(owner)))).collect::<Vec<_>>()
        };
        assert!(drops(&fresh).is_empty());
        let carrier_drops = drops(&carrier);
        assert_eq!(carrier_drops.len(), 2);
        let body_span = ast
            .statements()
            .get(plan.loop_scope.2.statement())
            .unwrap()
            .span();
        let [natural] = carrier_drops
            .iter()
            .copied()
            .filter(|row| row.origin == Origin::Source(body_span))
            .collect::<Vec<_>>()[..]
        else {
            panic!("one outer natural cleanup");
        };
        let [explicit] = carrier_drops
            .iter()
            .copied()
            .filter(|row| row.origin == Origin::Source(span(plan.guard.3)))
            .collect::<Vec<_>>()[..]
        else {
            panic!("one outer Continue cleanup");
        };
        let outer_header = edge(natural.block).target;
        assert_eq!(edge(explicit.block).target, outer_header);
        let (_, inner_condition, _) = site.loop_scope();
        let (inner_output, inner_jump) = site.body_sites();
        let [inner_cmp] = work
            .instructions
            .iter()
            .filter(|row| {
                row.origin == Origin::Source(span(inner_condition))
                    && matches!(
                        row.operation,
                        Operation::Compare {
                            operator: crate::ssa::model::ComparisonOperator::LessThan,
                            ..
                        }
                    )
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("exact inner condition");
        };
        let Operation::Compare {
            left: inner_left,
            right: inner_right,
            ..
        } = inner_cmp.operation
        else {
            unreachable!()
        };
        let [EntityId::Value(condition)] = inner_cmp.results.as_slice() else {
            panic!("real inner predicate");
        };
        let [inner_header]=work.blocks.iter().filter(|block|matches!(&block.terminator.as_ref().unwrap().kind,TerminatorKind::Conditional{condition:actual,..} if actual==condition)).collect::<Vec<_>>()[..] else{panic!("actual inner branch");};
        let TerminatorKind::Conditional {
            when_true,
            when_false,
            ..
        } = &inner_header.terminator.as_ref().unwrap().kind
        else {
            unreachable!()
        };
        let inner_true = when_true.target;
        let inner_false = when_false.target;
        let [inner_break] = work
            .blocks
            .iter()
            .filter(|block| {
                block.terminator.as_ref().unwrap().origin == Origin::Source(span(inner_jump))
                    && matches!(
                        block.terminator.as_ref().unwrap().kind,
                        TerminatorKind::Branch(_)
                    )
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("actual source inner Break");
        };
        let inner_exit = edge(inner_break.id).target;
        assert_ne!(inner_exit, outer_header);
        let [inner_print] = work
            .instructions
            .iter()
            .filter(|row| {
                row.origin == Origin::Source(span(inner_output))
                    && matches!(row.operation, Operation::PrintString { .. })
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("actual inner output");
        };
        assert_eq!(inner_print.block, inner_break.id);
        assert!(reached(
            work,
            outer_header,
            inner_true,
            inner_print.block,
            None
        ));
        assert!(!reached(
            work,
            outer_header,
            inner_false,
            inner_print.block,
            Some(inner_exit)
        ));
        assert!(reached(work, outer_header, inner_false, inner_exit, None));
        assert!(reached(work, outer_header, join, inner_header.id, None));
        assert!(!reached(
            work,
            outer_header,
            join,
            inner_exit,
            Some(inner_header.id)
        ));
        let [guard] = work
            .blocks
            .iter()
            .filter(|block| {
                block.terminator.as_ref().unwrap().origin == Origin::Source(span(plan.guard.0))
                    && matches!(
                        block.terminator.as_ref().unwrap().kind,
                        TerminatorKind::Conditional { .. }
                    )
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("actual outer Continue guard");
        };
        let TerminatorKind::Conditional {
            condition: outer_flag,
            when_true: taken,
            when_false: missed,
        } = &guard.terminator.as_ref().unwrap().kind
        else {
            unreachable!()
        };
        let outer_compare = result_definition(work, EntityId::Value(*outer_flag));
        let Operation::Compare {
            operator: crate::ssa::model::ComparisonOperator::Equal,
            left: outer_left,
            ..
        } = outer_compare.operation
        else {
            panic!("actual outer equal guard");
        };
        assert_eq!(outer_compare.origin, Origin::Source(span(plan.guard.1)));
        assert_eq!(taken.target, explicit.block);
        assert!(reached(
            work,
            outer_header,
            missed.target,
            natural.block,
            None
        ));
        assert!(reached(work, outer_header, inner_exit, guard.id, None));
        assert!(!reached(
            work,
            outer_header,
            inner_header.id,
            guard.id,
            Some(inner_exit)
        ));
        let [bound]=work.instructions.iter().filter(|row|matches!(row.operation,Operation::Constant(crate::ssa::model::ScalarConstant::Integer(5)))&&matches!(row.origin,Origin::Source(actual) if span(inner_condition).start()<=actual.start()&&actual.end()<=span(inner_condition).end())).collect::<Vec<_>>()[..] else{panic!("actual inner bound");};
        assert!(transported(work, &bound.results).contains(&EntityId::Value(inner_right)));
        // Both real condition reads must come from the same current i update.
        let update=work.instructions.iter().find(|row|matches!(row.operation,Operation::CheckedArithmetic{..})&&matches!(row.origin,Origin::Source(actual) if sources.slice(actual)==Ok("i + 1"))).expect("actual outer i update");
        let [updated @ EntityId::Value(_), EntityId::Value(_)] = update.results.as_slice() else {
            panic!("checked increment value plus overflow result");
        };
        let from_same_producer = crate::ssa::refine_subset_tests::from_same_producer;
        assert!(from_same_producer(
            work,
            EntityId::Value(inner_left),
            *updated
        ));
        assert!(from_same_producer(
            work,
            EntityId::Value(outer_left),
            *updated
        ));
        let [old_drop] = drops(&old)[..] else {
            panic!("one lexical older drop");
        };
        let [young_drop] = drops(&young)[..] else {
            panic!("one lexical younger drop");
        };
        assert_eq!(old_drop.block, young_drop.block);
        assert!(position(young_drop) < position(old_drop));
        assert_eq!(
            old_drop.origin,
            Origin::Source(older.post_drop().value_origin())
        );
        assert_eq!(
            young_drop.origin,
            Origin::Source(younger.post_drop().value_origin())
        );
        assert!(![inner_header.id, inner_break.id, inner_exit].contains(&old_drop.block));
        let TerminatorKind::Conditional {
            when_false: outer_finished,
            ..
        } = &work
            .block(outer_header)
            .unwrap()
            .terminator
            .as_ref()
            .unwrap()
            .kind
        else {
            panic!("actual outer header");
        };
        assert!(reached(
            work,
            outer_header,
            outer_finished.target,
            old_drop.block,
            None
        ));
        // Re-discover the actual inner region by authored condition/output/
        // Break and outer guard. No expected target comes from the baseline.
        let lang_frontend::parser::Expression::Call { arguments, .. } = ast
            .expressions()
            .get(inner_output.expression())
            .unwrap()
            .payload()
        else {
            panic!("authored inner output call");
        };
        let [argument] = arguments.as_slice() else {
            panic!("one authored literal argument");
        };
        let literal_span = ast.expressions().get(argument.value).unwrap().span();
        assert_eq!(sources.slice(literal_span), Ok("\"inner\""));
        let source_sites = InnerSources {
            condition: span(inner_condition),
            output: span(inner_output),
            literal: literal_span,
            jump: span(inner_jump),
            outer_guard: span(plan.guard.0),
        };
        let forbidden = old
            .iter()
            .chain(&young)
            .chain(&fresh)
            .chain(&carrier)
            .copied()
            .collect::<BTreeSet<_>>();
        let exact = |function: &Function| exact_inner_region(function, source_sites, &forbidden);
        let region = exact(work).expect("actual exact source inner CFG and output custody");
        assert_eq!(region.header, inner_header.id);
        assert_eq!(region.body, inner_break.id);
        assert_eq!(region.exit, guard.id);
        let work_id = work.id();
        let baseline = work.clone();
        let mut swapped = baseline.clone();
        let term = swapped.blocks[region.header.index()]
            .terminator
            .as_mut()
            .unwrap();
        let TerminatorKind::Conditional {
            when_true,
            when_false,
            ..
        } = &mut term.kind
        else {
            unreachable!()
        };
        std::mem::swap(when_true, when_false);
        assert!(exact(&swapped).is_none(), "swapped real branch polarity");
        let mut wrong_target = baseline.clone();
        let term = wrong_target.blocks[region.body.index()]
            .terminator
            .as_mut()
            .unwrap();
        let TerminatorKind::Branch(edge) = &mut term.kind else {
            unreachable!()
        };
        edge.target = outer_header;
        assert!(
            exact(&wrong_target).is_none(),
            "inner Break may not exit to outer header"
        );
        let mut wrong_bytes = baseline.clone();
        let Operation::StringLiteral { bytes, .. } =
            &mut wrong_bytes.instructions[region.literal.index()].operation
        else {
            unreachable!()
        };
        *bytes = b"wrong".to_vec();
        assert!(exact(&wrong_bytes).is_none(), "same-type different output");
        // A structurally valid extra observable effect must not satisfy this
        // exact source receipt even when the true branch still prints inner.
        let mut extra_output = baseline.clone();
        let term = extra_output.blocks[region.body.index()]
            .terminator
            .take()
            .unwrap();
        extra_output
            .append_instruction(
                region.body,
                Operation::PrintLiteral {
                    bytes: b"extra\n".to_vec(),
                },
                Vec::new(),
                Origin::Source(source_sites.output),
            )
            .unwrap();
        extra_output.blocks[region.body.index()].terminator = Some(term);
        assert!(
            exact(&extra_output).is_none(),
            "extra observable inner operation"
        );
        // Corrupt the exact lexical text Drop with a live outer carrier.
        // This is an oracle mutation; it need not pass general SSA ownership.
        let mut early = baseline.clone();
        let carrier_value = baseline.blocks[region.body.index()]
            .parameters
            .iter()
            .copied()
            .chain(
                baseline.blocks[region.header.index()]
                    .parameters
                    .iter()
                    .copied(),
            )
            .find_map(|id| match id {
                EntityId::Value(value) if carrier.contains(&id) => Some(value),
                _ => None,
            })
            .or_else(|| match baseline.block(join).unwrap().parameters[rank] {
                EntityId::Value(value) => Some(value),
                _ => None,
            })
            .expect("actual live carrier entity");
        early.instructions[region.drop.index()].operation = Operation::Drop {
            owner: carrier_value,
        };
        assert!(exact(&early).is_none(), "early outer carrier retirement");
        let mut wrong_root = baseline.clone();
        let root_value = baseline.blocks[region.body.index()]
            .parameters
            .iter()
            .copied()
            .chain(
                baseline.blocks[region.header.index()]
                    .parameters
                    .iter()
                    .copied(),
            )
            .chain(old.iter().copied())
            .find_map(|id| match id {
                EntityId::Value(value) if old.contains(&id) => Some(value),
                _ => None,
            })
            .expect("actual older root");
        wrong_root.instructions[region.place.index()].operation =
            Operation::RootPlace { owner: root_value };
        assert!(
            exact(&wrong_root).is_none(),
            "wrong older root in inner text loan"
        );
        // These three are genuinely valid SSA changes, not malformed edges
        // or owner moves. The source-specific oracle must still reject them.
        for mutation in [swapped, wrong_bytes, extra_output] {
            *program
                .module_mut(entry.module())
                .unwrap()
                .function_mut(work_id)
                .unwrap() = mutation;
            crate::ssa::verify::verify_program(&program)
                .expect("mutation independently passes general SSA verifier");
            let actual = program
                .module(entry.module())
                .unwrap()
                .function(work_id)
                .unwrap();
            assert!(exact(actual).is_none());
        }
        *program
            .module_mut(entry.module())
            .unwrap()
            .function_mut(work_id)
            .unwrap() = baseline;
        crate::llvm::render_verified_program(&program)
            .expect("actual LP-X05 SSA verifies through LLVM");
    }
}

#[derive(Clone, Copy)]
struct InnerSources {
    condition: lang_frontend::source::Span,
    output: lang_frontend::source::Span,
    literal: lang_frontend::source::Span,
    jump: lang_frontend::source::Span,
    outer_guard: lang_frontend::source::Span,
}

struct InnerRegion {
    header: BlockId,
    body: BlockId,
    exit: BlockId,
    literal: crate::ssa::model::InstructionId,
    place: crate::ssa::model::InstructionId,
    drop: crate::ssa::model::InstructionId,
}

/// Independently recognize the actual source control and literal loan tape.
/// Block-parameter transport of live owners is permitted, but no operation
/// or control predicate may touch any of the existing owner identities.
fn exact_inner_region(
    function: &Function,
    sites: InnerSources,
    forbidden: &BTreeSet<EntityId>,
) -> Option<InnerRegion> {
    let [compare] = function
        .instructions
        .iter()
        .filter(|row| {
            row.origin == Origin::Source(sites.condition)
                && matches!(
                    row.operation,
                    Operation::Compare {
                        operator: crate::ssa::model::ComparisonOperator::LessThan,
                        ..
                    }
                )
        })
        .collect::<Vec<_>>()[..]
    else {
        return None;
    };
    let [EntityId::Value(predicate)] = compare.results.as_slice() else {
        return None;
    };
    let header = function.block(compare.block)?;
    let TerminatorKind::Conditional {
        condition,
        when_true,
        when_false,
    } = &header.terminator.as_ref()?.kind
    else {
        return None;
    };
    if condition != predicate || forbidden.contains(&EntityId::Value(*predicate)) {
        return None;
    }
    let [body] = function
        .blocks
        .iter()
        .filter(|block| {
            block
                .terminator
                .as_ref()
                .is_some_and(|term| term.origin == Origin::Source(sites.jump))
        })
        .collect::<Vec<_>>()[..]
    else {
        return None;
    };
    let [guard] = function
        .blocks
        .iter()
        .filter(|block| {
            block.terminator.as_ref().is_some_and(|term| {
                term.origin == Origin::Source(sites.outer_guard)
                    && matches!(term.kind, TerminatorKind::Conditional { .. })
            })
        })
        .collect::<Vec<_>>()[..]
    else {
        return None;
    };
    let false_block = function.block(when_false.target)?;
    if when_true.target != body.id
        || [header.id, body.id, false_block.id, guard.id]
            .into_iter()
            .collect::<BTreeSet<_>>()
            .len()
            != 4
        || !false_block.instructions.is_empty()
    {
        return None;
    }
    for branch in [body, false_block] {
        if !matches!(&branch.terminator.as_ref()?.kind, TerminatorKind::Branch(edge) if edge.target == guard.id)
        {
            return None;
        }
    }
    // The inner region has one entering edge and exactly two real exits into
    // the following authored outer guard. No proxy or side entrance counts.
    let incoming = |target| {
        function
            .blocks
            .iter()
            .flat_map(|block| {
                edges(block)
                    .into_iter()
                    .filter(move |edge| edge.target == target)
                    .map(move |_| block.id)
            })
            .collect::<Vec<_>>()
    };
    let [preheader] = incoming(header.id)[..] else {
        return None;
    };
    if [header.id, body.id, false_block.id, guard.id].contains(&preheader)
        || incoming(body.id) != [header.id]
        || incoming(false_block.id) != [header.id]
    {
        return None;
    }
    let mut exits = incoming(guard.id);
    exits.sort();
    let mut expected = [body.id, false_block.id];
    expected.sort();
    if exits != expected {
        return None;
    }
    let [literal, place, borrow, output, end, drop] = body.instructions.as_slice() else {
        return None;
    };
    let (literal, place, borrow, output, end, drop) = (
        function.instruction(*literal)?,
        function.instruction(*place)?,
        function.instruction(*borrow)?,
        function.instruction(*output)?,
        function.instruction(*end)?,
        function.instruction(*drop)?,
    );
    let [EntityId::Value(owner)] = literal.results.as_slice() else {
        return None;
    };
    let [EntityId::Place(root)] = place.results.as_slice() else {
        return None;
    };
    let [EntityId::Loan(loan)] = borrow.results.as_slice() else {
        return None;
    };
    if literal.origin != Origin::Source(sites.literal)
        || !matches!(&literal.operation, Operation::StringLiteral {bytes,..} if bytes == b"inner")
        || !matches!(place.operation, Operation::RootPlace{owner:actual} if actual == *owner)
        || !matches!(borrow.operation, Operation::BorrowBegin{place:actual,kind:LoanKind::Shared} if actual==*root)
        || !matches!(output.operation, Operation::PrintString{value} if value==*loan)
        || output.origin != Origin::Source(sites.output)
        || !matches!(end.operation, Operation::BorrowEnd{loan:actual} if actual==*loan)
        || !matches!(drop.operation, Operation::Drop{owner:actual} if actual==*owner)
        || [output, end, drop]
            .iter()
            .any(|row| !row.results.is_empty())
    {
        return None;
    }
    // No hidden second effects, including source-unrelated extra operations.
    let [bound, comparison] = header.instructions.as_slice() else {
        return None;
    };
    let bound = function.instruction(*bound)?;
    if *comparison != compare.id
        || !matches!(
            bound.operation,
            Operation::Constant(crate::ssa::model::ScalarConstant::Integer(5))
        )
        || !matches!(compare.operation,Operation::Compare{right,..} if bound.results.as_slice()==[EntityId::Value(right)])
        || !matches!(bound.origin,Origin::Source(actual) if actual.source_id()==sites.condition.source_id() && sites.condition.start()<=actual.start() && actual.end()<=sites.condition.end())
    {
        return None;
    }
    for block in [header, body, false_block, guard] {
        for id in &block.instructions {
            let row = function.instruction(*id)?;
            if row.block != block.id
                || row
                    .operation
                    .entities()
                    .iter()
                    .chain(&row.results)
                    .any(|entity| forbidden.contains(entity))
            {
                return None;
            }
        }
    }
    Some(InnerRegion {
        header: header.id,
        body: body.id,
        exit: guard.id,
        literal: literal.id,
        place: place.id,
        drop: drop.id,
    })
}
