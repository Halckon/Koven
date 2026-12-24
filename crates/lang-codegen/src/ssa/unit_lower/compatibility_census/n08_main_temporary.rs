//! Strict actual Refine route and temporary cleanup of the unchanged SPEC-1283 main caller.
use super::*;
use crate::ssa::unit_plan::{MAX_UNIT_GENERIC_INSTANCES, plan_unit_instances_from_facts};
use lang_frontend::{
    analysis::UnitNameSnapshot,
    name_resolution::DeclarationId,
    ownership_checking::{
        LoanKind as SourceLoanKind, UnitDropPoint, UnitDropTarget, UnitLoanTarget,
    },
    parser::{IntegerLiteralKind, LiteralKind, PrefixOperator},
    source::SourceId,
    type_checking::{CallableResultSource, Copyability, ExpressionCategory, TypeEnvironment},
};

#[test]
fn original_n08_main_authenticates_result_temporary_call_returns() {
    let originals = [
        ("single", "single(5)"),
        ("single", "single(-1)"),
        ("two", "two(5)"),
        ("two", "two(-1)"),
        ("chained", "chained(true, 5)"),
        ("chained", "chained(false, 5)"),
        ("chained", "chained(true, -1)"),
    ];
    for root in ["single", "src"] {
        check_main(root, original_source(), BuiltinType::Int, &originals);
    }
}

#[test]
fn boolean_string_result_temporary_refines_the_same_physical_cleanup() {
    let source = r#"fun make(flag: Boolean, code: Int): Result<Boolean, String> {
    if (flag) { return Err("bad".clone()) }
    return Ok(code > 0)
}
fun show(r: Result<Boolean, String>): Unit {
    when (r) {
        is Ok -> println("ok")
        is Err -> println(r.error)
    }
}
fun main(): Unit {
    show(make(false, -1))
    show(make(true, 5))
}
"#;
    for root in ["single", "src"] {
        check_main(
            root,
            source,
            BuiltinType::Boolean,
            &[("make", "make(false, -1)"), ("make", "make(true, 5)")],
        );
    }
}

#[track_caller]
fn contextual_one<'a, T>(items: &'a [T], context: std::fmt::Arguments<'_>) -> &'a T {
    eprintln!("n08-main-receipt {context}: candidates={}", items.len());
    let [item] = items else {
        panic!(
            "{context}: expected exactly one source-qualified row, got {}",
            items.len()
        );
    };
    item
}

fn load_main(root: &str, text: &str) -> (UnitNameSnapshot, TypeEnvironment, SourceId) {
    const STD: &str = "koven-std";
    const RESULT_PATH: &str = "koven/core/result.ko";
    let mut sources = SourceMap::new();
    let source = sources.add_source("main.ko", text).unwrap();
    let result = sources
        .add_source(
            "koven-std/koven/core/result.ko",
            include_str!("../../../../../lang-std/koven/core/result.ko"),
        )
        .unwrap();
    let mut descriptors = vec![
        UnitSourceDescriptor::new(root, "main.ko", source),
        UnitSourceDescriptor::new(STD, RESULT_PATH, result),
    ];
    let (mut names, mut types) = standard_environments();
    names.authorize_builtin_source(&sources, result).unwrap();
    let text_source = sources
        .add_source(
            "koven-std/koven/text/text.ko",
            include_str!("../../../../../lang-std/koven/text/text.ko"),
        )
        .unwrap();
    types.authorize_text_source(&sources, text_source).unwrap();
    descriptors.push(UnitSourceDescriptor::new(
        STD,
        "koven/text/text.ko",
        text_source,
    ));
    append_builtin_display(&mut sources, &mut descriptors, &mut names, STD).unwrap();
    let unit = analyze_unit_names(sources, descriptors, names).unwrap();
    (unit, types, source)
}

fn check_main(root: &str, text: &str, success_type: BuiltinType, originals: &[(&str, &str)]) {
    let (unit, types, source) = load_main(root, text);
    let names = unit.validated_names().expect("original source names");
    let sources = unit.sources();
    let inputs = unit.inputs();
    let parsed = unit
        .parsed_files()
        .iter()
        .find(|parsed| parsed.source_id() == source)
        .unwrap();
    let ast = parsed.ast();
    let source_unit = names
        .names()
        .index()
        .source_units()
        .iter()
        .find(|unit| unit.source_id() == source)
        .unwrap()
        .id();
    let declaration = |name| {
        let rows: Vec<_> = names
            .names()
            .index()
            .declarations()
            .iter()
            .filter(|d| {
                d.kind() == SymbolKind::Function
                    && d.source_unit() == source_unit
                    && d.name() == name
            })
            .collect();
        *contextual_one(
            &rows,
            format_args!("{root} {name} source declaration in {source_unit:?}"),
        )
    };
    let main = declaration("main");
    let main_span = ast.items().get(main.root()).unwrap().span();
    let show = declaration("show");
    let typed = check_compilation_unit_types(sources, &inputs, names, &types).unwrap();
    let final_types = complete_compilation_unit_types(sources, &inputs, names, &types, &typed)
        .expect("strict original type admission")
        .to_owned_receipt();
    let (checked, special) =
        analyze_final_basic_unit_ownership(sources, &inputs, names, &types, typed, &final_types)
            .unwrap();
    assert!(special.is_none());
    let (typed, owned) = checked.into_result().expect("ordinary ownership");
    assert!(owned.diagnostics().is_empty());
    let owned = owned.validate().expect("ordinary ownership");
    let facts = owned.ownership();
    let typed_facts = typed.types();
    let parsed_by_source: Vec<_> = names
        .names()
        .index()
        .source_units()
        .iter()
        .map(|row| {
            unit.parsed_files()
                .iter()
                .find(|parsed| parsed.source_id() == row.source_id())
                .unwrap()
        })
        .collect();
    let instances = plan_unit_instances_from_facts(
        &parsed_by_source,
        names,
        typed_facts,
        facts,
        main.id(),
        MAX_UNIT_GENERIC_INSTANCES,
    )
    .expect("original Unit callable plan");
    let main_instances: Vec<_> = instances
        .iter()
        .filter(|instance| instance.key().target() == UnitCallableTarget::Declaration(main.id()))
        .collect();
    let caller = contextual_one(
        &main_instances,
        format_args!("{root} main source span {main_span:?} callable instance"),
    )
    .source_token();
    let plan = instances.callable_plan();
    let int = typed_facts.types().builtin(BuiltinType::Int).unwrap();
    let string = typed_facts.types().builtin(BuiltinType::String).unwrap();
    let boolean = typed_facts.types().builtin(BuiltinType::Boolean).unwrap();
    let unit_type = typed_facts.types().builtin(BuiltinType::Unit).unwrap();
    let ids = |expr| UnitExpressionId::new(source_unit, expr);
    let mut receipts = Vec::new();
    let success = typed_facts.types().builtin(success_type).unwrap();
    for &(producer_name, spelling) in originals {
        let producer = declaration(producer_name);
        let call_spelling = format!("show({spelling})");
        let candidates: Vec<_> = ast
            .expressions()
            .iter()
            .filter(|(_, node)| {
                node.span().start() >= main_span.start()
                    && node.span().end() <= main_span.end()
                    && sources.slice(node.span()) == Ok(call_spelling.as_str())
            })
            .collect();
        let (consumer_expr, node) = *contextual_one(
            &candidates,
            format_args!("{root} {call_spelling} within {main_span:?} source expressions"),
        );
        let Expression::Call { arguments, .. } = node.payload() else {
            panic!("actual source consumer");
        };
        let [operand] = arguments.as_slice() else {
            panic!("one source operand");
        };
        assert!(operand.mode_marker.is_none() && operand.named_prefix.is_none());
        let producer_node = ast.expressions().get(operand.value).unwrap();
        assert_eq!(sources.slice(producer_node.span()), Ok(spelling));
        let Expression::Call {
            arguments: producer_arguments,
            ..
        } = producer_node.payload()
        else {
            panic!("actual producer");
        };
        let call = ids(consumer_expr);
        let temporary = ids(operand.value);
        eprintln!(
            "n08-main-receipt {root} {call_spelling}: call={call:?} source={:?} producer={temporary:?} source={:?}",
            node.span(),
            producer_node.span()
        );
        let cons = typed_facts.call(call).unwrap();
        let prod = typed_facts.call(temporary).unwrap();
        for (descriptor, target) in [(cons, show.id()), (prod, producer.id())] {
            assert_eq!(descriptor.target(), UnitCallTarget::Declaration(target));
            assert!(descriptor.receiver().is_none());
            assert!(!descriptor.aborts() && !descriptor.prints_line());
            assert!(descriptor.text_primitive().is_none());
            assert!(descriptor.instance().type_arguments().is_empty());
            assert_eq!(descriptor.result_source(), CallableResultSource::Owned);
            assert_eq!(facts.call_may_dispatch(descriptor.expression()), Some(true));
            eprintln!(
                "n08-main-receipt {root} {call_spelling}: checking frozen source plan expression {:?}, target={target:?}",
                descriptor.expression()
            );
            let site = plan.call_site(caller, descriptor.expression()).unwrap();
            assert!(site.delegation().is_empty());
            let key = site.dispatch_key().unwrap();
            assert!(!key.is_specialized());
            assert_eq!(key.target(), UnitCallableTarget::Declaration(target));
            assert!(
                plan.checked_registered_direct_source(
                    main.id(),
                    caller,
                    descriptor.expression(),
                    target
                )
                .is_some()
            );
        }
        let carrier = prod.return_type();
        let Some(UnitTypeKind::Nominal {
            declaration,
            arguments,
        }) = typed_facts.types().get(carrier)
        else {
            panic!("trusted Result carrier");
        };
        assert_eq!(Some(*declaration), names.builtin_result_declaration());
        assert_eq!(arguments.as_slice(), [success, string]);
        assert_eq!(typed_facts.copyability(carrier), Copyability::MoveOnly);
        assert_eq!(cons.return_type(), unit_type);
        let [mapping] = cons.arguments() else {
            panic!("one mapped borrow");
        };
        assert_eq!(mapping.mode(), ParameterMode::Borrow);
        assert_eq!(mapping.category(), ExpressionCategory::Temporary);
        assert_eq!(mapping.argument_index(), 0);
        assert_eq!(mapping.parameter_index(), 0);
        assert_eq!(mapping.parameter_type(), carrier);
        assert!(!mapping.crosses_thread());
        assert_eq!(typed_facts.expression_type(temporary), Some(carrier));
        assert_eq!(
            typed_facts.expression_category(temporary),
            Some(ExpressionCategory::Temporary)
        );
        assert!(facts.call_argument_completed(temporary));

        assert_eq!(producer_arguments.len(), prod.arguments().len());
        for (position, argument) in producer_arguments.iter().enumerate() {
            let mapped = &prod.arguments()[position];
            let id = ids(argument.value);
            let argument_node = ast.expressions().get(argument.value).unwrap();
            let ty = match argument_node.payload() {
                Expression::Literal(LiteralKind::Boolean(_)) => boolean,
                Expression::Literal(LiteralKind::Integer(IntegerLiteralKind::Unsuffixed)) => int,
                Expression::Prefix {
                    operator: PrefixOperator::Minus,
                    operand,
                    ..
                } => {
                    assert_eq!(sources.slice(argument_node.span()), Ok("-1"));
                    assert!(matches!(
                        ast.expressions().get(*operand).unwrap().payload(),
                        Expression::Literal(LiteralKind::Integer(IntegerLiteralKind::Unsuffixed))
                    ));
                    assert_eq!(typed_facts.expression_type(ids(*operand)), Some(int));
                    int
                }
                _ => panic!("only the original scalar literals"),
            };
            assert!(argument.mode_marker.is_none() && argument.named_prefix.is_none());
            assert_eq!(mapped.argument_index(), position);
            assert_eq!(mapped.parameter_index(), position);
            assert!(matches!(
                mapped.mode(),
                ParameterMode::Value | ParameterMode::Borrow
            ));
            assert_eq!(mapped.category(), ExpressionCategory::Temporary);
            assert!(!mapped.crosses_thread());
            assert_eq!(mapped.parameter_type(), ty);
            assert_eq!(typed_facts.expression_type(id), Some(ty));
            assert!(facts.call_argument_completed(id));
        }
        let loans: Vec<_> = facts
            .loans()
            .iter()
            .filter(|loan| loan.call() == call)
            .collect();
        let point = UnitDropPoint::CallReturn(call);
        let ends: Vec<_> = facts
            .direct_call_loan_ends()
            .iter()
            .filter(|end| end.point() == point)
            .collect();
        let drops: Vec<_> = facts
            .drops()
            .iter()
            .filter(|drop| drop.point() == point)
            .collect();
        // Read all three actual source-qualified slices before asserting any
        // of them. Alternate points for this exact loan/drop target are useful
        // diagnostics, never substitutes for the required CallReturn evidence.
        let related_ends: Vec<_> = facts
            .direct_call_loan_ends()
            .iter()
            .filter(|end| end.loan().call() == call || end.loan().argument() == temporary)
            .collect();
        let related_drops: Vec<_> = facts
            .drops()
            .iter()
            .filter(|drop| drop.target() == UnitDropTarget::Temporary(temporary))
            .collect();
        eprintln!(
            "n08-main-receipt {root} {call_spelling} point={point:?}: loans={} {loans:?}; ends={} {ends:?}; drops={} {drops:?}; related ends={related_ends:?}; related drops={related_drops:?}",
            loans.len(),
            ends.len(),
            drops.len()
        );
        let loan = *contextual_one(
            &loans,
            format_args!(
                "{root} {call_spelling} Shared temporary loan at {:?}",
                node.span()
            ),
        );
        assert_eq!(loan.argument(), temporary);
        assert_eq!(loan.kind(), SourceLoanKind::Shared);
        assert_eq!(loan.target(), &UnitLoanTarget::Temporary(temporary));
        assert_eq!(loan.begin_span(), producer_node.span());
        assert_eq!(loan.end_span(), node.span());
        let end = *contextual_one(
            &ends,
            format_args!("{root} {call_spelling} direct loan end at {point:?}"),
        );
        assert_eq!(end.loan(), loan);
        assert_eq!(end.preceding_drops(), 0);
        assert_eq!(end.preceding_call_loan_ends(), 0);
        let drop = *contextual_one(
            &drops,
            format_args!("{root} {call_spelling} unconditional drop at {point:?}"),
        );
        assert_eq!(drop.target(), UnitDropTarget::Temporary(temporary));
        assert_eq!(drop.value_origin(), loan.begin_span());
        assert!(!drop.is_conditional_temporary());
        receipts.push((producer.id(), producer_node.span(), node.span()));
    }

    let view = owned_compilation_unit_view(sources, &inputs, names, &types, &typed, &owned)
        .unwrap()
        .with_final_types(&final_types)
        .unwrap();
    let (lowered, routes) = observe(|| lower_owned_unit_with_entry(&view, main.id()));
    let (program, entry) = lowered.expect("actual original Unit emits");
    crate::ssa::verify::verify_program(&program).expect("actual original SSA");
    let module = program.module(entry.module()).unwrap();
    let body = module.function(entry).unwrap();
    assert_eq!(body.origin, Origin::Source(main_span));
    let key = (body.name.clone(), main_span.start(), main_span.end());
    let completed: Vec<_> = routes
        .iter()
        .filter_map(|(&route, entries)| entries.contains(&key).then_some(route))
        .collect();
    let route = *contextual_one(
        &completed,
        format_args!("{root} actual main {key:?} completed route"),
    );
    println!(
        "n08-main-temporary\t{root}\t{route}\t{}\t{}..{}",
        body.name,
        main_span.start(),
        main_span.end()
    );
    assert_eq!(route, "refine", "actual ordinary entry {key:?}");
    let emitted = |declaration: DeclarationId| {
        let decl = &names.names().index().declarations()[declaration.index()];
        let origin = Origin::Source(ast.items().get(decl.root()).unwrap().span());
        let rows: Vec<_> = module
            .functions
            .iter()
            .filter(|function| function.origin == origin)
            .collect();
        contextual_one(
            &rows,
            format_args!("{root} emitted declaration {declaration:?} source {origin:?}"),
        )
        .id()
    };
    let show = emitted(show.id());
    assert_eq!(
        body.instructions
            .iter()
            .filter(|row| matches!(row.operation,
        Operation::DirectCall { callee, .. } if callee == show))
            .count(),
        receipts.len()
    );
    for (producer, producer_span, consumer_span) in receipts {
        let producer = emitted(producer);
        let calls: Vec<_> = body.instructions.iter().filter(|row|
            row.origin.span() == consumer_span && matches!(row.operation, Operation::DirectCall { callee, .. } if callee == show)).collect();
        let call = *contextual_one(
            &calls,
            format_args!("{root} actual consumer {show:?} at {consumer_span:?}"),
        );
        let Operation::DirectCall {
            arguments,
            receiver: None,
            ..
        } = &call.operation
        else {
            panic!("actual direct borrowed consumer");
        };
        let [EntityId::Loan(loan)] = arguments.as_slice() else {
            panic!("actual Shared loan operand");
        };
        let rows: Vec<_> = body
            .block(call.block)
            .unwrap()
            .instructions
            .iter()
            .map(|&id| body.instruction(id).unwrap())
            .collect();
        let pos = |stage: &str, pred: &dyn Fn(&Instruction) -> bool| {
            let matches: Vec<_> = rows
                .iter()
                .enumerate()
                .filter_map(|(i, row)| pred(row).then_some(i))
                .collect();
            *contextual_one(
                &matches,
                format_args!(
                    "{root} actual SSA {stage} for consumer {show:?} at {consumer_span:?}, producer {producer:?} at {producer_span:?}, block {:?}",
                    call.block
                ),
            )
        };
        let start = pos("loan definition", &|row| {
            row.results.as_slice() == [EntityId::Loan(*loan)]
        });
        let Operation::BorrowBegin {
            place,
            kind: LoanKind::Shared,
        } = rows[start].operation
        else {
            panic!("actual Shared temporary loan");
        };
        let place_at = pos("place definition", &|row| {
            row.results.as_slice() == [EntityId::Place(place)]
        });
        let Operation::RootPlace { owner } = rows[place_at].operation else {
            panic!("actual owning Result root");
        };
        let produced = pos("producer", &|row| {
            row.results.as_slice() == [EntityId::Value(owner)]
        });
        assert!(
            matches!(rows[produced].operation, Operation::DirectCall { callee, receiver: None, .. } if callee == producer)
        );
        assert_eq!(rows[produced].origin.span(), producer_span);
        let invoked = pos("consumer", &|row| row.id == call.id);
        let ended = pos("loan end", &|row| {
            row.operation == Operation::BorrowEnd { loan: *loan }
        });
        let dropped = pos("drop", &|row| row.operation == Operation::Drop { owner });
        assert!(
            produced < place_at
                && place_at < start
                && start < invoked
                && invoked < ended
                && ended < dropped
        );
        assert_eq!(
            body.instructions
                .iter()
                .filter(|row| row.operation == Operation::Drop { owner })
                .count(),
            1
        );
    }
}

#[test]
fn scalar_string_result_unproven_producer_operands_stay_compatibility() {
    let original = original_source();
    for (producer, extra) in [
        ("single(3 + 2)", ""),
        ("single(x = 5)", ""),
        (
            "single(effect())",
            "\nfun effect(): Int {\n    println(\"side\")\n    return 5\n}\n",
        ),
    ] {
        let consumer = format!("show({producer})");
        let text = original.replacen("show(single(5))", &consumer, 1);
        assert_ne!(text, original);
        let text = text + extra;
        for root in ["single", "src"] {
            let (unit, types, source) = load_main(root, &text);
            let names = unit.validated_names().expect("valid variant names");
            let sources = unit.sources();
            let inputs = unit.inputs();
            let main = names
                .names()
                .index()
                .declarations()
                .iter()
                .find(|d| {
                    d.kind() == SymbolKind::Function
                        && d.name() == "main"
                        && d.name_span().source_id() == source
                })
                .unwrap();
            let parsed = unit
                .parsed_files()
                .iter()
                .find(|parsed| parsed.source_id() == source)
                .unwrap();
            let span = parsed.ast().items().get(main.root()).unwrap().span();
            let typed = check_compilation_unit_types(sources, &inputs, names, &types).unwrap();
            let final_types =
                complete_compilation_unit_types(sources, &inputs, names, &types, &typed)
                    .expect("variant remains well typed")
                    .to_owned_receipt();
            let (checked, special) = analyze_final_basic_unit_ownership(
                sources,
                &inputs,
                names,
                &types,
                typed,
                &final_types,
            )
            .unwrap();
            assert!(special.is_none());
            let (typed, owned) = checked.into_result().expect("ordinary variant ownership");
            assert!(owned.diagnostics().is_empty());
            let owned = owned.validate().expect("ordinary variant ownership");
            let facts = owned.ownership();
            let loans: Vec<_> = facts
                .loans()
                .iter()
                .filter(|loan| {
                    sources.slice(loan.end_span()) == Ok(consumer.as_str())
                        && sources.slice(loan.begin_span()) == Ok(producer)
                })
                .collect();
            let loan = *contextual_one(
                &loans,
                format_args!("{root} {consumer} actual variant loan"),
            );
            assert_eq!(loan.kind(), SourceLoanKind::Shared);
            assert_eq!(loan.target(), &UnitLoanTarget::Temporary(loan.argument()));
            let point = UnitDropPoint::CallReturn(loan.call());
            assert!(
                !facts
                    .direct_call_loan_ends()
                    .iter()
                    .any(|end| end.point() == point || end.loan() == loan),
                "{root} {consumer}: unproven producer must not receive this receipt"
            );
            let drops: Vec<_> = facts
                .drops()
                .iter()
                .filter(|drop| drop.point() == point)
                .collect();
            let drop = *contextual_one(
                &drops,
                format_args!("{root} {consumer} actual variant drop"),
            );
            assert_eq!(drop.target(), UnitDropTarget::Temporary(loan.argument()));
            assert_eq!(drop.value_origin(), loan.begin_span());
            assert!(!drop.is_conditional_temporary());

            let view = owned_compilation_unit_view(sources, &inputs, names, &types, &typed, &owned)
                .unwrap()
                .with_final_types(&final_types)
                .unwrap();
            let (lowered, routes) = observe(|| lower_owned_unit_with_entry(&view, main.id()));
            let (program, entry) = lowered.expect("variant still emits through the ordinary entry");
            crate::ssa::verify::verify_program(&program).expect("actual variant verifies");
            let module = program.module(entry.module()).unwrap();
            let body = module.function(entry).unwrap();
            assert_eq!(body.origin, Origin::Source(span));
            let key = (body.name.clone(), span.start(), span.end());
            let completed: Vec<_> = routes
                .iter()
                .filter_map(|(&route, entries)| entries.contains(&key).then_some(route))
                .collect();
            assert_eq!(
                completed,
                ["compatibility"],
                "{root} {consumer}: {routes:?}"
            );
        }
    }
}
