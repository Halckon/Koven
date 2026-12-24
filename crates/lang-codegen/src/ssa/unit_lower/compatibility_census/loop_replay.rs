//! Companion diagnosis of the original loop replay; never forces or alters routing.
use super::observe;
use crate::ssa::{
    d10_loop_replay_tests::replay,
    model::Origin,
    unit_lower::lower_scalar_unit_with_entry,
    unit_lower_test_support::{analyze, parsed},
    verify::verify_program,
};
use lang_frontend::{
    name_resolution::SourceUnitInput, parser::Statement, source::SourceMap,
    type_checking::standard_environments,
};

#[test]
fn ordinary_default_loop_reports_actual_route_and_original_structural_replay() {
    // Exact authored source/layout matrix from the existing forced control.
    // Its positive and negative assertions are intentionally left unchanged.
    for (body, forced_replay) in [
        ("while(flag) {}", true),
        ("while(flag) { break }", false),
        ("while(false) {}", false),
    ] {
        let text = format!("fun run(flag: Boolean) {{ {body} }}");
        let mut sources = SourceMap::new();
        let (source, parsed) = parsed(&mut sources, "loop-replay.ko", &text);
        let (environment, types) = standard_environments();
        for (layout, input) in [
            (
                "rooted",
                SourceUnitInput::new("root", "loop-replay.ko", source, &parsed),
            ),
            ("memory", SourceUnitInput::memory_document(source, &parsed)),
        ] {
            let inputs = [input];
            let (names, typed, owned) = analyze(&sources, &inputs, &environment, &types);
            let [declaration] = names
                .names()
                .index()
                .declarations()
                .iter()
                .filter(|declaration| declaration.name() == "run")
                .collect::<Vec<_>>()[..]
            else {
                panic!("one original run declaration");
            };
            let origin =
                Origin::Source(parsed.ast().items().get(declaration.root()).unwrap().span());
            let [(control, condition)] = parsed
                .ast()
                .statements()
                .iter()
                .filter_map(|(_, node)| match node.payload() {
                    Statement::While { condition, .. } => Some((
                        node.span(),
                        parsed.ast().expressions().get(*condition).unwrap().span(),
                    )),
                    _ => None,
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one original loop");
            };
            let (lowered, routes) = observe(|| {
                lower_scalar_unit_with_entry(
                    &sources,
                    &inputs,
                    &names,
                    &types,
                    &typed,
                    &owned,
                    declaration.id(),
                )
            });
            let (program, entry) = match lowered {
                Ok(value) => value,
                Err(error) => {
                    println!(
                        "loop-replay-default\t{layout}\t{body}\tlowering-rejected\t{:?}\treplay=unavailable\tforced-control={forced_replay}",
                        error.kind
                    );
                    continue;
                }
            };
            verify_program(&program).expect("actual default Unit must verify before replay");
            let module = program.module(entry.module()).unwrap();
            let function = module.function(entry).unwrap();
            assert_eq!(function.origin, origin);
            assert_eq!(
                module
                    .functions
                    .iter()
                    .filter(|f| f.origin == origin)
                    .count(),
                1,
                "the returned source identity must be unique"
            );
            let span = function.origin.span();
            let key = (function.name.clone(), span.start(), span.end());
            let completed: Vec<_> = routes
                .iter()
                .filter_map(|(&route, entries)| entries.contains(&key).then_some(route))
                .collect();
            let route = match completed.as_slice() {
                [] => "unclassified",
                [route] => *route,
                _ => panic!("conflicting route records for the actual entry: {completed:?}"),
            };
            // This is raw evidence from the verified emitted function, not an
            // alternative verdict or permission to relax the legacy oracle.
            // Block Debug includes the actual conditional/branch edges, arguments
            // and source origins. Entity definitions keep parameter/loan identity.
            println!(
                "loop-replay-structure\t{layout}\t{body}\tentry={:?}\tfunction={entry:?}\torigin={:?}\tcontrol={control:?}\tcondition={condition:?}",
                function.entry_block(),
                function.origin,
            );
            let report_entity = |id| {
                let data = function.entity(id);
                let semantic_kind = data.and_then(|data| {
                    let ty = data.ty.semantic_type();
                    program.module(ty.module())?.types.get(ty.index())
                });
                println!("loop-replay-entity\t{id:?}\tdata={data:?}\tkind={semantic_kind:?}");
            };
            for block in &function.blocks {
                println!("loop-replay-block\t{block:?}");
                for &parameter in &block.parameters {
                    report_entity(parameter);
                }
            }
            for instruction in &function.instructions {
                println!("loop-replay-instruction\t{instruction:?}");
                for &result in &instruction.results {
                    report_entity(result);
                }
            }
            let replayed = replay(function, control, condition).is_some();
            // Report actual replay compatibility, not an assumed migration
            // success. A non-Refine route or different CFG leaves work open.
            println!(
                "loop-replay-default\t{layout}\t{body}\t{route}\t{}\t{}..{}\treplay={replayed}\tforced-control={forced_replay}",
                function.name,
                span.start(),
                span.end()
            );
        }
    }
}

#[test]
fn ordinary_default_refine_replays_borrowed_boolean_and_distinguishes_neighbors() {
    use crate::ssa::model::{
        Definition, EntityId, EntityType, LoanKind, Operation, PlaceAccess, ScalarConstant,
        SsaTypeKind, TerminatorKind,
    };
    use lang_frontend::{
        name_resolution::{SymbolKind, UnitReferenceTarget, UnitSymbolId},
        ownership_checking::OwnershipBindingKind,
        parser::Expression,
        type_checking::{BuiltinType, UnitExpressionId},
    };
    use std::collections::BTreeSet;

    for body in ["while(flag) {}", "while(flag) { break }", "while(false) {}"] {
        let text = format!("fun run(flag: Boolean) {{ {body} }}");
        let mut sources = SourceMap::new();
        let (source, parsed) = parsed(&mut sources, "loop-replay.ko", &text);
        let (environment, types) = standard_environments();
        for input in [
            SourceUnitInput::new("root", "loop-replay.ko", source, &parsed),
            SourceUnitInput::memory_document(source, &parsed),
        ] {
            let inputs = [input];
            let (names, typed, owned) = analyze(&sources, &inputs, &environment, &types);
            let index = names.names().index();
            let [declaration] = index
                .declarations()
                .iter()
                .filter(|declaration| declaration.name() == "run")
                .collect::<Vec<_>>()[..]
            else {
                panic!("one original run declaration");
            };
            let function_span = parsed.ast().items().get(declaration.root()).unwrap().span();
            let [source_unit] = index.source_units() else {
                panic!("one actual source");
            };
            assert_eq!(source_unit.source_id(), source);
            let unit_id = source_unit.id();
            let resolution = names.names().source_units()[unit_id.index()].resolution();
            let [formal] = resolution
                .symbols()
                .iter()
                .filter(|symbol| symbol.kind() == SymbolKind::ValueParameter)
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual formal");
            };
            assert_eq!(formal.name(), "flag");
            assert_eq!(formal.span().source_id(), source);
            assert!(formal.span().start() >= function_span.start());
            assert!(formal.span().end() <= function_span.end());
            let formal = UnitSymbolId::new(unit_id, formal.id());
            let boolean = typed.types().types().builtin(BuiltinType::Boolean).unwrap();
            assert_eq!(typed.types().symbol_type(formal), Some(boolean));
            assert_eq!(
                owned.ownership().binding_kind(formal),
                Some(OwnershipBindingKind::Shared)
            );

            let [(control, condition_id)] = parsed
                .ast()
                .statements()
                .iter()
                .filter_map(|(_, node)| match node.payload() {
                    Statement::While { condition, .. } => Some((node.span(), *condition)),
                    _ => None,
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one original loop");
            };
            let condition_node = parsed.ast().expressions().get(condition_id).unwrap();
            let condition = condition_node.span();
            assert_eq!(
                typed
                    .types()
                    .expression_type(UnitExpressionId::new(unit_id, condition_id)),
                Some(boolean)
            );
            let literal = body == "while(false) {}";
            let breaks = body == "while(flag) { break }";
            if literal {
                assert_eq!(sources.slice(condition), Ok("false"));
            } else {
                assert!(matches!(condition_node.payload(), Expression::Name));
                let [reference] = names.names().references_at(unit_id, condition) else {
                    panic!("one actual condition reference");
                };
                assert_eq!(reference.target(), &UnitReferenceTarget::Symbol(formal));
            }
            let (lowered, routes) = observe(|| {
                lower_scalar_unit_with_entry(
                    &sources,
                    &inputs,
                    &names,
                    &types,
                    &typed,
                    &owned,
                    declaration.id(),
                )
            });
            let (program, entry_id) = lowered.expect("actual ordinary Unit emits");
            verify_program(&program).expect("actual default Unit verifies");
            let module = program.module(entry_id.module()).unwrap();
            let function = module.function(entry_id).unwrap();
            assert_eq!(function.id(), entry_id);
            assert_eq!(function.origin, Origin::Source(function_span));
            assert_eq!(
                module
                    .functions
                    .iter()
                    .filter(|f| f.origin == function.origin)
                    .count(),
                1
            );
            let key = (
                function.name.clone(),
                function_span.start(),
                function_span.end(),
            );
            let completed = routes
                .iter()
                .filter_map(|(&route, entries)| entries.contains(&key).then_some(route))
                .collect::<Vec<_>>();
            assert_eq!(completed, ["refine"]);
            let entry = function.block(function.entry_block().unwrap()).unwrap();
            let [incoming] = entry.parameters.as_slice() else {
                panic!("one actual incoming loan");
            };
            let EntityType::Loan {
                kind: LoanKind::Shared,
                target,
            } = function.entity(*incoming).unwrap().ty
            else {
                panic!("Shared Boolean formal ABI");
            };
            assert_eq!(module.type_kind(target), Some(&SsaTypeKind::Boolean));
            let loan_type = EntityType::Loan {
                kind: LoanKind::Shared,
                target,
            };
            assert_loop_parameter(function, entry, *incoming, loan_type);

            let [header] = function
                .blocks
                .iter()
                .filter(|block| {
                    matches!(
                        block.terminator.as_ref().map(|term| &term.kind),
                        Some(TerminatorKind::Conditional { .. })
                    )
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual condition header");
            };
            let term = header.terminator.as_ref().unwrap();
            let TerminatorKind::Conditional {
                condition: value,
                when_true,
                when_false,
            } = &term.kind
            else {
                unreachable!();
            };
            assert_eq!(term.origin, Origin::Source(condition));
            assert!(term.abort.is_none());
            let true_block = function.block(when_true.target).unwrap();
            let false_block = function.block(when_false.target).unwrap();
            assert_ne!(true_block.id, false_block.id);
            assert_ne!(header.id, true_block.id);
            assert_ne!(header.id, false_block.id);

            let [instruction] = function.instructions.as_slice() else {
                panic!("only the actual condition instruction");
            };
            assert_eq!(header.instructions.as_slice(), [instruction.id]);
            assert_eq!(instruction.block, header.id);
            assert_eq!(instruction.origin, Origin::Source(condition));
            assert_eq!(instruction.results.as_slice(), [EntityId::Value(*value)]);
            let data = function.entity(EntityId::Value(*value)).unwrap();
            assert_eq!(data.ty, EntityType::Value(target));
            assert_eq!(
                data.definition,
                Definition::InstructionResult {
                    instruction: instruction.id,
                    index: 0
                }
            );

            if breaks {
                assert_eq!(header.id, entry.id);
                assert!(matches!(instruction.operation, Operation::Read {
                    source: PlaceAccess::Loan(source)
                } if EntityId::Loan(source) == *incoming));
                let [break_span] = parsed
                    .ast()
                    .expressions()
                    .iter()
                    .filter_map(|(_, node)| {
                        matches!(node.payload(), Expression::Break { .. }).then_some(node.span())
                    })
                    .collect::<Vec<_>>()[..]
                else {
                    panic!("one authored break");
                };
                assert_eq!(sources.slice(break_span), Ok("break"));
                let true_exit = assert_loop_branch(true_block, break_span);
                let false_exit = assert_loop_branch(false_block, control);
                assert_eq!(true_exit.target, false_exit.target);
                assert!(true_exit.arguments.is_empty() && false_exit.arguments.is_empty());
                assert!(when_true.arguments.is_empty() && when_false.arguments.is_empty());
                assert!(true_block.parameters.is_empty() && false_block.parameters.is_empty());
                let exit = function.block(true_exit.target).unwrap();
                assert_loop_return(exit, function_span);
                assert_eq!(
                    BTreeSet::from([entry.id, true_block.id, false_block.id, exit.id]).len(),
                    4
                );
            } else {
                let initial = assert_loop_branch(entry, control);
                let feedback = assert_loop_branch(true_block, control);
                assert_eq!(initial.target, header.id);
                assert_eq!(feedback.target, header.id);
                assert!(when_false.arguments.is_empty());
                assert_loop_return(false_block, function_span);
                assert_eq!(
                    BTreeSet::from([entry.id, header.id, true_block.id, false_block.id]).len(),
                    4
                );
                let predecessors = function
                    .blocks
                    .iter()
                    .filter(|block| match &block.terminator.as_ref().unwrap().kind {
                        TerminatorKind::Branch(edge) => edge.target == header.id,
                        TerminatorKind::Conditional {
                            when_true,
                            when_false,
                            ..
                        } => when_true.target == header.id || when_false.target == header.id,
                        TerminatorKind::Return { .. } => false,
                        _ => panic!("unexpected terminator in original empty loop"),
                    })
                    .map(|block| block.id)
                    .collect::<BTreeSet<_>>();
                assert_eq!(predecessors, BTreeSet::from([entry.id, true_block.id]));
                if literal {
                    assert!(matches!(
                        instruction.operation,
                        Operation::Constant(ScalarConstant::Boolean(false))
                    ));
                    assert!(header.parameters.is_empty() && true_block.parameters.is_empty());
                    assert!(
                        initial.arguments.is_empty()
                            && when_true.arguments.is_empty()
                            && feedback.arguments.is_empty()
                    );
                } else {
                    let [header_loan] = header.parameters.as_slice() else {
                        panic!("one transported header loan");
                    };
                    let [body_loan] = true_block.parameters.as_slice() else {
                        panic!("one transported body loan");
                    };
                    assert_loop_parameter(function, header, *header_loan, loan_type);
                    assert_loop_parameter(function, true_block, *body_loan, loan_type);
                    assert!(matches!(instruction.operation, Operation::Read {
                        source: PlaceAccess::Loan(source)
                    } if EntityId::Loan(source) == *header_loan));
                    assert_eq!(initial.arguments.as_slice(), [*incoming]);
                    assert_eq!(when_true.arguments.as_slice(), [*header_loan]);
                    assert_eq!(feedback.arguments.as_slice(), [*body_loan]);
                    assert_ne!(*incoming, *header_loan);
                    assert_ne!(*header_loan, *body_loan);
                }
            }
            assert_eq!(function.blocks.len(), 4);
            assert!(
                function
                    .blocks
                    .iter()
                    .filter(|block| block.id != header.id)
                    .all(|block| block.instructions.is_empty())
            );
        }
    }
}

fn assert_loop_parameter(
    function: &crate::ssa::model::Function,
    block: &crate::ssa::model::Block,
    id: crate::ssa::model::EntityId,
    ty: crate::ssa::model::EntityType,
) {
    use crate::ssa::model::{Definition, EntityId};
    assert!(matches!(id, EntityId::Loan(_)));
    assert_eq!(block.parameters.as_slice(), [id]);
    let data = function.entity(id).unwrap();
    assert_eq!(data.ty, ty);
    assert_eq!(
        data.definition,
        Definition::BlockParameter {
            block: block.id,
            index: 0
        }
    );
}

fn assert_loop_branch(
    block: &crate::ssa::model::Block,
    span: lang_frontend::source::Span,
) -> &crate::ssa::model::Edge {
    use crate::ssa::model::TerminatorKind;
    let term = block.terminator.as_ref().unwrap();
    assert_eq!(term.origin, Origin::Source(span));
    assert!(term.abort.is_none());
    let TerminatorKind::Branch(edge) = &term.kind else {
        panic!("actual branch");
    };
    edge
}

fn assert_loop_return(block: &crate::ssa::model::Block, span: lang_frontend::source::Span) {
    use crate::ssa::model::TerminatorKind;
    assert!(block.parameters.is_empty());
    let term = block.terminator.as_ref().unwrap();
    assert_eq!(term.origin, Origin::Source(span));
    assert!(term.abort.is_none());
    assert!(matches!(&term.kind, TerminatorKind::Return { values } if values.is_empty()));
}
