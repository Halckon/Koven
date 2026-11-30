//! Ordinary real-source fatal arm and its separate normal Range custody.
use super::boundary::scoped;
use crate::ssa::{
    LoweringErrorKind,
    unit_lower_test_support::{declaration, parsed},
};
use lang_frontend::{
    name_resolution::{SourceUnitInput, index_compilation_unit, resolve_compilation_unit_names},
    ownership_checking::{
        UnitDropPoint, UnitDropTarget, UnitLoanTarget, UnitValueDeliveryKind,
        check_compilation_unit_ownership, owned_compilation_unit_view,
    },
    parser::Statement,
    source::SourceMap,
    type_checking::{
        BuiltinType, ParameterMode, UnitCallTarget, UnitExpressionId, UnitStatementId,
        UnitTypeKind, check_compilation_unit_types, standard_environments,
    },
};

#[test]
fn ordinary_range_fatal_arm_aborts_without_retiring_the_normal_range() {
    const ARM: &str = "if(flag){error(\"stop\")}else{read(part)}";
    let source = format!("package app\nimport koven.algorithms.take\n{}", scoped(ARM));
    let library_text = include_str!("../../../../lang-std/koven/algorithms/ranges.ko");
    for reverse in [false, true] {
        let mut sources = SourceMap::new();
        let (provider, std) = parsed(&mut sources, "ranges.ko", library_text);
        let (app, file) = parsed(&mut sources, "range-fatal-arm.ko", &source);
        let mut inputs = [
            SourceUnitInput::new("std", "koven/algorithms/ranges.ko", provider, &std),
            SourceUnitInput::new("app", "app/main.ko", app, &file),
        ];
        if reverse {
            inputs.reverse();
        }
        let (env, mut types) = standard_environments();
        types.authorize_range_source(&sources, provider).unwrap();
        types
            .authorize_range_extension_source(&sources, provider)
            .unwrap();
        let index = index_compilation_unit(&sources, &inputs).unwrap();
        let names = resolve_compilation_unit_names(&sources, &inputs, &index, &env)
            .unwrap()
            .validate()
            .unwrap();
        let typed = check_compilation_unit_types(&sources, &inputs, &names, &types)
            .unwrap()
            .validate()
            .unwrap();
        let scan = declaration(&names, "app", "scan");
        let unit = names.names().index().declarations()[scan.index()].source_unit();
        let find = |text| {
            let mut matches = file
                .ast()
                .expressions()
                .iter()
                .filter(|(_, node)| sources.slice(node.span()) == Ok(text));
            let (id, node) = matches.next().unwrap();
            assert!(matches.next().is_none());
            (UnitExpressionId::new(unit, id), node.span())
        };
        let (branch, branch_span) = find(ARM);
        let (abort, abort_span) = find("error(\"stop\")");
        let (range, range_span) = find("take(root,1)");
        let (consume, consume_span) = find("consume(root)");
        let qualified_take = typed.types().call(range).unwrap();
        let UnitCallTarget::Declaration(take) = qualified_take.target() else {
            panic!("Range source must name the actual authorized provider")
        };
        let provider_row = &names.names().index().declarations()[take.index()];
        assert_eq!(provider_row.id(), take);
        assert_ne!(provider_row.source_unit(), unit);
        assert_eq!(provider_row.name(), "take");
        let typed_call = typed.types().call(abort).unwrap();
        let external = env
            .symbols()
            .iter()
            .find(|symbol| symbol.name() == "error")
            .unwrap()
            .id();
        let [message] = typed_call.arguments() else {
            panic!("canonical Error has one operand")
        };
        assert_eq!(typed_call.target(), UnitCallTarget::External(external));
        assert!(typed_call.aborts());
        assert_eq!(message.mode(), ParameterMode::Borrow);
        assert_eq!(
            typed.types().types().get(message.parameter_type()),
            Some(&UnitTypeKind::Builtin(BuiltinType::String))
        );
        assert_eq!(
            typed.types().types().get(typed_call.return_type()),
            Some(&UnitTypeKind::Builtin(BuiltinType::Nothing))
        );
        assert_eq!(typed.types().expression_falls_through(abort), Some(false));
        assert_eq!(typed.types().expression_falls_through(branch), Some(true));

        let owned = check_compilation_unit_ownership(&sources, &inputs, &names, &types, &typed)
            .unwrap()
            .validate()
            .unwrap();
        let raw = owned.ownership();
        assert!(raw.call_site_was_entered(abort));
        assert_eq!(raw.call_may_dispatch(abort), Some(true));
        assert_eq!(raw.call_may_dispatch(consume), Some(true));
        let mut moves = raw
            .value_deliveries()
            .iter()
            .filter(|move_| move_.call() == consume);
        let moved = moves.next().unwrap();
        assert!(moves.next().is_none());
        assert_eq!(moved.kind(), UnitValueDeliveryKind::Move);
        let root = moved.place().unwrap();
        assert!(root.is_root());
        let mut bindings = raw
            .borrow_results()
            .bindings()
            .iter()
            .filter(|binding| binding.initializer() == range);
        let binding = bindings.next().unwrap();
        assert!(bindings.next().is_none());
        assert!(matches!(binding.origin(), UnitLoanTarget::Place(place) if place == root));
        let ends: Vec<_> = raw
            .borrow_results()
            .ends()
            .iter()
            .filter(|end| end.binding() == binding.binding())
            .map(|end| end.point())
            .collect();
        let [UnitDropPoint::AfterStatement(normal_end)] = ends.as_slice() else {
            panic!("actual normal binding End only: {ends:?}")
        };
        assert_eq!(normal_end.source_unit(), unit);
        let end = file.ast().statements().get(normal_end.statement()).unwrap();
        assert!(matches!(
            end.payload(),
            Statement::Expression { .. } | Statement::Block { .. }
        ));
        assert!(
            end.span().end() > branch_span.end(),
            "actual continuing edge after branch"
        );
        assert!(
            !raw.drops()
                .iter()
                .any(|drop| drop.target() == UnitDropTarget::Named(root.root()))
        );
        assert!(!ends.contains(&UnitDropPoint::ControlTransfer(abort)));
        eprintln!(
            "reverse={reverse} provider={range:?} fatal={abort:?} exact_normal_end={:?} ({:?}) owner_move={consume:?}",
            UnitStatementId::new(unit, normal_end.statement()),
            sources.slice(end.span())
        );

        let view =
            owned_compilation_unit_view(&sources, &inputs, &names, &types, &typed, &owned).unwrap();
        let (program, entry) = crate::ssa::unit_lower::lower_owned_unit_with_entry(
            &view,
            declaration(&names, "app", "main"),
        )
        .expect("ordinary selected fatal arm");
        crate::ssa::verify::verify_program(&program).unwrap();
        assert_actual_edges(
            &program,
            entry,
            [branch_span, abort_span, range_span, consume_span],
            end.span(),
        );
        crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    }
    for (prefix, arm) in [
        (
            "fun error(message:String):Nothing=error(message)\n",
            "if(flag){error(\"stop\")}else{read(part)}",
        ),
        (
            "fun stop(message:String):Nothing=error(message)\n",
            "if(flag){stop(\"stop\")}else{read(part)}",
        ),
        ("", "if(flag){check(flag);error(\"stop\")}else{read(part)}"),
    ] {
        use super::support::{Pipeline, lower};
        let candidate = format!("{prefix}{}", scoped(arm));
        let lowered = lower(&candidate, arm, Pipeline::Unit);
        let err = lowered
            .result
            .err()
            .expect("unauthenticated arm remains rejected");
        assert_eq!(err.kind, LoweringErrorKind::UnsupportedNode);
        assert_eq!(err.span, Some(lowered.expected_span));
    }
}

fn assert_actual_edges(
    program: &crate::ssa::model::Program,
    entry: crate::ssa::model::FunctionId,
    [control, fatal, formed, consumed]: [lang_frontend::source::Span; 4],
    lexical_end: lang_frontend::source::Span,
) {
    use crate::ssa::model::{
        AbortReason, Definition, Edge, EntityId, Operation, Origin, TerminatorKind,
    };
    let module = program.module(entry.module()).unwrap();
    let scope = module
        .functions
        .iter()
        .find(|f| {
            f.blocks.iter().any(|b| {
                b.terminator.as_ref().is_some_and(|t| {
                    t.origin == Origin::Source(control)
                        && matches!(t.kind, TerminatorKind::Conditional { .. })
                })
            })
        })
        .expect("real Range if");
    let branch = scope
        .blocks
        .iter()
        .find(|b| {
            b.terminator.as_ref().is_some_and(|t| {
                t.origin == Origin::Source(control)
                    && matches!(t.kind, TerminatorKind::Conditional { .. })
            })
        })
        .unwrap();
    let TerminatorKind::Conditional {
        when_true,
        when_false,
        ..
    } = &branch.terminator.as_ref().unwrap().kind
    else {
        unreachable!()
    };
    let abnormal = scope.block(when_true.target).unwrap();
    let terminal = abnormal.terminator.as_ref().unwrap();
    assert_eq!(terminal.kind, TerminatorKind::Abort);
    assert_eq!(terminal.origin, Origin::Source(fatal));
    assert!(matches!(terminal.abort, Some(AbortReason::Error { .. })));
    assert!(abnormal.instructions.iter().all(|id| !matches!(
        scope.instruction(*id).unwrap().operation,
        Operation::RangeEnd { .. } | Operation::BorrowEnd { .. } | Operation::Drop { .. }
    )));

    let descriptor = scope
        .instructions
        .iter()
        .find(|inst| {
            inst.origin == Origin::Source(formed)
                && matches!(inst.operation, Operation::RangeCall { .. })
        })
        .expect("actual formed Range");
    let [view @ EntityId::Value(_), protecting @ EntityId::Loan(_)] = descriptor.results.as_slice()
    else {
        panic!("actual descriptor and its returned protection");
    };
    let Operation::RangeCall { source, .. } = descriptor.operation else {
        unreachable!()
    };
    let formation = |entity| {
        let Definition::InstructionResult { instruction, .. } =
            scope.entity(entity).unwrap().definition
        else {
            panic!("actual pre-branch producer for {entity:?}")
        };
        &scope.instruction(instruction).unwrap().operation
    };
    let Operation::BorrowBegin { place, .. } = formation(EntityId::Loan(source)) else {
        panic!("Range source acquisition")
    };
    let Operation::RootPlace { owner } = formation(EntityId::Place(*place)) else {
        panic!("actual backing root")
    };
    let mut edges: Vec<&Edge> = vec![when_false];
    let mut normal = Vec::new();
    loop {
        assert!(edges.len() <= scope.blocks.len(), "bounded false path");
        let block = scope.block(edges.last().unwrap().target).unwrap();
        normal.extend(
            block
                .instructions
                .iter()
                .map(|id| scope.instruction(*id).unwrap()),
        );
        match &block.terminator.as_ref().unwrap().kind {
            TerminatorKind::Branch(next) => edges.push(next),
            TerminatorKind::Return { values } if values.is_empty() => break,
            other => panic!("false arm reaches only real original normal exit, got {other:?}"),
        }
    }
    let trace = |mut entity| {
        for _ in 0..=edges.len() {
            let Definition::BlockParameter { block, index } =
                scope.entity(entity).unwrap().definition
            else {
                return entity;
            };
            let Some(edge) = edges.iter().find(|edge| edge.target == block) else {
                return entity;
            };
            entity = edge.arguments[index];
        }
        panic!("false edge origin is cyclic")
    };
    let range_ends: Vec<_> = normal
        .iter()
        .enumerate()
        .filter_map(|(position, inst)| {
            let Operation::RangeEnd {
                view: actual,
                source: loan,
            } = inst.operation
            else {
                return None;
            };
            Some((position, inst, actual, loan))
        })
        .collect();
    let [(p_end, end, actual, loan)] = range_ends.as_slice() else {
        panic!("one actual RangeEnd");
    };
    assert_eq!(trace(EntityId::Value(*actual)), *view);
    assert_eq!(trace(EntityId::Loan(*loan)), *protecting);
    assert_ne!(*protecting, EntityId::Loan(source));
    let input_ends: Vec<_> = normal
        .iter()
        .enumerate()
        .filter_map(|(position, inst)| match inst.operation {
            Operation::BorrowEnd { loan }
                if trace(EntityId::Loan(loan)) == EntityId::Loan(source) =>
            {
                Some(position)
            }
            _ => None,
        })
        .collect();
    let [p_input_end] = input_ends.as_slice() else {
        panic!("end the original RangeCall input source exactly once");
    };
    assert!(p_end < p_input_end);
    let end_span = end.origin.span();
    assert_eq!(end_span.source_id(), lexical_end.source_id());
    assert!(end_span.start() >= lexical_end.start() && end_span.end() <= lexical_end.end());
    let moves: Vec<_> = normal
        .iter()
        .enumerate()
        .filter_map(|(position, inst)| {
            let Operation::DirectCall { arguments, .. } = &inst.operation else {
                return None;
            };
            (inst.origin == Origin::Source(consumed)).then_some((position, arguments))
        })
        .collect();
    let [(p_move, arguments)] = moves.as_slice() else {
        panic!("one owning call");
    };
    assert!(p_input_end < p_move);
    let mut readers = 0;
    for (position, inst) in normal.iter().enumerate() {
        let Operation::DirectCall {
            callee, arguments, ..
        } = &inst.operation
        else {
            continue;
        };
        if !module.function(*callee).unwrap().name.contains("read") {
            continue;
        }
        let [argument @ EntityId::Loan(_)] = arguments.as_slice() else {
            panic!("observer needs one actual loan of the descriptor");
        };
        let Operation::BorrowBegin { place, .. } = formation(trace(*argument)) else {
            panic!("observer's real argument is a descriptor borrow");
        };
        let Operation::RootPlace { owner } = formation(trace(EntityId::Place(*place))) else {
            panic!("observer must read through the descriptor's actual root place");
        };
        assert_eq!(trace(EntityId::Value(*owner)), *view);
        assert!(position < *p_end);
        readers += 1;
    }
    assert_eq!(readers, 2);
    assert_eq!(arguments.len(), 1);
    assert_eq!(trace(arguments[0]), EntityId::Value(*owner));
}
