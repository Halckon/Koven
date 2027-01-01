//! Strict actual Refine route and temporary cleanup of the unchanged SPEC-1283 main caller.
use super::*;
#[path = "n08_result_payload_census.rs"]
mod payload_census;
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

// The exact four authored capability probes (single source) used for the
// historical native replay on main 9d6c1adc. The project layout splits that
// source immediately before main and adds the original package declaration
// to each file; it does not rewrite bodies or narrow the input.
const RESULT_LONG: &str = r#"fun mk(ok: Boolean): Result<Long, String> = if (ok) Ok(7L) else Err("err")
fun show(x: Result<Long, String>): Unit {
    when (x) {
        is Ok -> if (x.success == 7L) { println("ok") } else { error("bad payload") }
        is Err -> println(x.error)
    }
}
fun main(): Unit {
    show(mk(true))
    show(mk(false))
}
"#;

const RESULT_FLOAT: &str = r#"fun mk(ok: Boolean): Result<Float, String> = if (ok) Ok(7.25f) else Err("err")
fun show(x: Result<Float, String>): Unit {
    when (x) {
        is Ok -> if (x.success == 7.25f) { println("ok") } else { error("bad payload") }
        is Err -> println(x.error)
    }
}
fun main(): Unit {
    show(mk(true))
    show(mk(false))
}
"#;

const RESULT_STRING: &str = r#"fun mk(ok: Boolean): Result<String, String> = if (ok) Ok("ok text") else Err("err text")
fun show(x: Result<String, String>): Unit {
    when (x) {
        is Ok -> println(x.success)
        is Err -> println(x.error)
    }
}
fun main(): Unit {
    show(mk(true))
    show(mk(false))
}
"#;

const RESULT_RESOURCE: &str = r#"class Fresh(val n: Int) { deinit() { println("drop ${this.n}") } }
fun mkA(ok: Boolean): Result<Fresh, String> = if (ok) Ok(Fresh(7)) else Err("error A")
fun mkB(ok: Boolean): Result<String, Fresh> = if (ok) Ok("ok B") else Err(Fresh(8))
fun showA(x: Result<Fresh, String>): Unit { when (x) {
    is Ok -> println("ok A")
    is Err -> println(x.error)
} }
fun showB(x: Result<String, Fresh>): Unit { when (x) {
    is Ok -> println(x.success)
    is Err -> println("err B")
} }
fun main(): Unit {
    showA(mkA(true))
    showA(mkA(false))
    showB(mkB(true))
    showB(mkB(false))
}
"#;

fn census_capability_source(source: &str, cases: &[CallCase<'_>], project: bool) {
    if project {
        let (provider, tail) = source.split_once("fun main(): Unit {").unwrap();
        let provider = format!("package app\n{provider}");
        let main = format!("package app\nfun main(): Unit {{{tail}");
        check_main_cases("src", &main, Some(&provider), cases, false);
    } else {
        check_main_cases("single", source, None, cases, false);
    }
}

fn simple_capability_source(source: &str, success: BuiltinType, project: bool) {
    let cases = ["mk(true)", "mk(false)"].map(|spelling| CallCase {
        consumer: "show",
        producer: "mk",
        spelling,
        payloads: [
            Payload::Builtin(success),
            Payload::Builtin(BuiltinType::String),
        ],
    });
    census_capability_source(source, &cases, project);
}

#[test]
#[ignore = "explicit TM02 actual ordinary route and physical cleanup census"]
fn tm02_long_result_temporary_single_actual_route() {
    simple_capability_source(RESULT_LONG, BuiltinType::Long, false);
}

#[test]
#[ignore = "explicit TM02 actual ordinary route and physical cleanup census"]
fn tm02_long_result_temporary_project_actual_route() {
    simple_capability_source(RESULT_LONG, BuiltinType::Long, true);
}

#[test]
#[ignore = "explicit TM02 actual ordinary route and physical cleanup census"]
fn tm02_float_result_temporary_single_actual_route() {
    simple_capability_source(RESULT_FLOAT, BuiltinType::Float, false);
}

#[test]
#[ignore = "explicit TM02 actual ordinary route and physical cleanup census"]
fn tm02_float_result_temporary_project_actual_route() {
    simple_capability_source(RESULT_FLOAT, BuiltinType::Float, true);
}

#[test]
#[ignore = "explicit TM02 actual ordinary route and physical cleanup census"]
fn tm02_string_result_temporary_single_actual_route() {
    simple_capability_source(RESULT_STRING, BuiltinType::String, false);
}

#[test]
#[ignore = "explicit TM02 actual ordinary route and physical cleanup census"]
fn tm02_string_result_temporary_project_actual_route() {
    simple_capability_source(RESULT_STRING, BuiltinType::String, true);
}

#[test]
#[ignore = "explicit TM02 actual ordinary route and physical cleanup census"]
fn tm02_resource_result_temporary_single_actual_route() {
    resource_capability_source(false);
}

#[test]
#[ignore = "explicit TM02 actual ordinary route and physical cleanup census"]
fn tm02_resource_result_temporary_project_actual_route() {
    resource_capability_source(true);
}

fn resource_capability_source(project: bool) {
    let string = Payload::Builtin(BuiltinType::String);
    let cases = [
        ("showA", "mkA", "mkA(true)", [Payload::Fresh, string]),
        ("showA", "mkA", "mkA(false)", [Payload::Fresh, string]),
        ("showB", "mkB", "mkB(true)", [string, Payload::Fresh]),
        ("showB", "mkB", "mkB(false)", [string, Payload::Fresh]),
    ]
    .map(|(consumer, producer, spelling, payloads)| CallCase {
        consumer,
        producer,
        spelling,
        payloads,
    });
    census_capability_source(RESULT_RESOURCE, &cases, project);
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
    let (unit, types, source, _) = load_main_with_provider(root, text, None);
    (unit, types, source)
}

fn load_main_with_provider(
    root: &str,
    text: &str,
    provider: Option<&str>,
) -> (UnitNameSnapshot, TypeEnvironment, SourceId, SourceId) {
    const STD: &str = "koven-std";
    const RESULT_PATH: &str = "koven/core/result.ko";
    let mut sources = SourceMap::new();
    let main_path = if provider.is_some() {
        "app/Main.ko"
    } else {
        "main.ko"
    };
    let source = sources.add_source(main_path, text).unwrap();
    let result = sources
        .add_source(
            "koven-std/koven/core/result.ko",
            include_str!("../../../../../lang-std/koven/core/result.ko"),
        )
        .unwrap();
    let mut descriptors = vec![
        UnitSourceDescriptor::new(root, main_path, source),
        UnitSourceDescriptor::new(STD, RESULT_PATH, result),
    ];
    let provider_source = if let Some(text) = provider {
        let path = "app/Provider.ko";
        let id = sources.add_source(path, text).unwrap();
        descriptors.push(UnitSourceDescriptor::new(root, path, id));
        id
    } else {
        source
    };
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
    (unit, types, source, provider_source)
}

#[derive(Clone, Copy)]
enum Payload {
    Builtin(BuiltinType),
    Fresh,
}

#[derive(Clone, Copy)]
struct CallCase<'a> {
    consumer: &'a str,
    producer: &'a str,
    spelling: &'a str,
    payloads: [Payload; 2],
}

fn check_main(root: &str, text: &str, success_type: BuiltinType, originals: &[(&str, &str)]) {
    let calls: Vec<_> = originals
        .iter()
        .map(|&(producer, spelling)| CallCase {
            consumer: "show",
            producer,
            spelling,
            payloads: [
                Payload::Builtin(success_type),
                Payload::Builtin(BuiltinType::String),
            ],
        })
        .collect();
    check_main_cases(root, text, None, &calls, true);
}

fn check_main_cases(
    root: &str,
    text: &str,
    provider: Option<&str>,
    originals: &[CallCase<'_>],
    strict_original: bool,
) {
    let (unit, types, source, provider_source) = load_main_with_provider(root, text, provider);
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
    let declaration = |kind, name, declared_source| {
        let rows: Vec<_> = names
            .names()
            .index()
            .declarations()
            .iter()
            .filter(|d| {
                d.kind() == kind && d.name_span().source_id() == declared_source && d.name() == name
            })
            .collect();
        *contextual_one(
            &rows,
            format_args!("{root} {name} declaration in {declared_source:?}"),
        )
    };
    let main = declaration(SymbolKind::Function, "main", source);
    let main_span = ast.items().get(main.root()).unwrap().span();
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
    let boolean = typed_facts.types().builtin(BuiltinType::Boolean).unwrap();
    let unit_type = typed_facts.types().builtin(BuiltinType::Unit).unwrap();
    let ids = |expr| UnitExpressionId::new(source_unit, expr);
    let mut receipts = Vec::new();
    let mut front_end_receipts = Vec::new();
    for &CallCase {
        consumer,
        producer: producer_name,
        spelling,
        payloads,
    } in originals
    {
        let producer = declaration(SymbolKind::Function, producer_name, provider_source);
        let show = declaration(SymbolKind::Function, consumer, provider_source);
        let call_spelling = format!("{consumer}({spelling})");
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
            declaration: carrier_declaration,
            arguments,
        }) = typed_facts.types().get(carrier)
        else {
            panic!("trusted Result carrier");
        };
        assert_eq!(
            Some(*carrier_declaration),
            names.builtin_result_declaration()
        );
        assert_eq!(arguments.len(), 2);
        for (&actual, expected) in arguments.iter().zip(payloads) {
            match expected {
                Payload::Builtin(builtin) => {
                    assert_eq!(typed_facts.types().builtin(builtin), Some(actual))
                }
                Payload::Fresh => {
                    let fresh = declaration(SymbolKind::Classifier, "Fresh", provider_source);
                    assert!(matches!(typed_facts.types().get(actual),
                        Some(UnitTypeKind::Nominal { declaration, arguments })
                            if *declaration == fresh.id() && arguments.is_empty()));
                    assert_eq!(typed_facts.copyability(actual), Copyability::MoveOnly);
                    assert_eq!(typed_facts.is_resource_type(actual), Some(true));
                }
            }
        }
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
        front_end_receipts.push((
            call_spelling,
            temporary,
            producer_node.span(),
            node.span(),
            loans,
            ends,
            drops,
        ));
        let boolean = if strict_original {
            None
        } else {
            let [argument] = producer_arguments.as_slice() else {
                panic!("one authored Boolean operand")
            };
            let literal = ast.expressions().get(argument.value).unwrap();
            let Expression::Literal(LiteralKind::Boolean(expected)) = literal.payload() else {
                panic!("actual authored Boolean operand")
            };
            Some((literal.span(), *expected))
        };
        receipts.push((
            producer.id(),
            show.id(),
            producer_node.span(),
            node.span(),
            boolean,
        ));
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
    let emitted = |declaration: DeclarationId| {
        let decl = &names.names().index().declarations()[declaration.index()];
        let parsed = unit
            .parsed_files()
            .iter()
            .find(|parsed| parsed.source_id() == decl.name_span().source_id())
            .unwrap();
        let origin = Origin::Source(parsed.ast().items().get(decl.root()).unwrap().span());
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
    if !strict_original {
        let callees: BTreeSet<_> = receipts
            .iter()
            .flat_map(|&(producer, consumer, _, _, _)| [emitted(producer), emitted(consumer)])
            .collect();
        for callee in callees {
            let function = module.function(callee).unwrap();
            let span = function.origin.span();
            let key = (function.name.clone(), span.start(), span.end());
            let completed: Vec<_> = routes
                .iter()
                .filter_map(|(&route, entries)| entries.contains(&key).then_some(route))
                .collect();
            let actual = contextual_one(
                &completed,
                format_args!("{root} actual source-qualified {callee:?} route"),
            );
            println!(
                "tm02-callee-route\t{root}\t{actual}\t{}\t{span:?}",
                function.name
            );
        }
    }
    // Census rows require valid actual emission, but do not pre-assign Refine.
    if strict_original {
        assert_eq!(route, "refine", "actual ordinary entry {key:?}");
    } else {
        crate::llvm::render_verified_program_with_entry(&program, entry)
            .expect("actual ordinary Unit LLVM");
    }
    for (call_spelling, temporary, producer_span, consumer_span, loans, ends, drops) in
        front_end_receipts
    {
        let loan = *contextual_one(
            &loans,
            format_args!("{root} {call_spelling} Shared temporary loan at {consumer_span:?}"),
        );
        assert_eq!(loan.argument(), temporary);
        assert_eq!(loan.kind(), SourceLoanKind::Shared);
        assert_eq!(loan.target(), &UnitLoanTarget::Temporary(temporary));
        assert_eq!(loan.begin_span(), producer_span);
        assert_eq!(loan.end_span(), consumer_span);
        // The direct-end receipt is a bounded admission proof, not an inference
        // from the actual route. The physical End -> Drop is always checked below.
        if strict_original || !ends.is_empty() {
            let end = *contextual_one(
                &ends,
                format_args!("{root} {call_spelling} direct call loan end"),
            );
            assert_eq!(end.loan(), loan);
            assert_eq!(end.preceding_drops(), 0);
            assert_eq!(end.preceding_call_loan_ends(), 0);
        }
        let drop = *contextual_one(
            &drops,
            format_args!("{root} {call_spelling} unconditional call-return drop"),
        );
        assert_eq!(drop.target(), UnitDropTarget::Temporary(temporary));
        assert_eq!(drop.value_origin(), loan.begin_span());
        assert!(!drop.is_conditional_temporary());
        if !strict_original {
            println!(
                "tm02-source-receipt\t{root}\t{call_spelling}\tdirect-end={}\tcall-return-drop=1",
                ends.len()
            );
        }
    }
    let mut consumers = BTreeMap::new();
    for &(_, consumer, _, _, _) in &receipts {
        *consumers.entry(emitted(consumer)).or_insert(0) += 1;
    }
    for (consumer, count) in consumers {
        assert_eq!(
            body.instructions
                .iter()
                .filter(|row| matches!(row.operation,
            Operation::DirectCall { callee, .. } if callee == consumer))
                .count(),
            count
        );
    }
    for (producer, consumer, producer_span, consumer_span, boolean) in receipts {
        let producer = emitted(producer);
        let show = emitted(consumer);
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
        if let Some((literal_span, expected)) = boolean {
            payload_census::assert_boolean_argument(body, rows[produced], literal_span, expected);
        }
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
        if !strict_original {
            assert_eq!(
                body.instructions
                    .iter()
                    .filter(|row| row.operation == Operation::BorrowEnd { loan: *loan })
                    .count(),
                1
            );
            println!(
                "tm02-physical-receipt\t{root}\t{producer_span:?}\t{consumer_span:?}\tshared-end=1\towner-drop=1"
            );
        }
    }
    if !strict_original {
        // Only the String-valued arms actually read a MoveOnly payload.
        // The Fresh arms print literals; they are not field-borrow evidence.
        let mut payloads = BTreeSet::new();
        for case in originals {
            let consumer = declaration(SymbolKind::Function, case.consumer, provider_source);
            for (variant, payload) in case.payloads.iter().enumerate() {
                if matches!(payload, Payload::Builtin(BuiltinType::String)) {
                    payloads.insert((emitted(consumer.id()), variant));
                }
            }
        }
        for (consumer, variant) in payloads {
            payload_census::assert_string_payload_cleanup(
                module.function(consumer).unwrap(),
                &unit,
                typed_facts,
                variant,
            );
        }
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
