//! Row03 actual deferred publication vs named Err-payload control. No execution
//! of unreachable poll, fake entry, premerge claims or admission changes.
use super::*;
use crate::ssa::{model::Origin, refine::route_gate_trace};
use lang_frontend::{
    name_resolution::{UnitReferenceTarget, UnitSymbolId},
    ownership_checking::{LoanKind, UnitDropPoint, UnitDropTarget, UnitLoanTarget},
    parser::{
        BinaryOperator, Expression, Item, NameMarker, Statement, VariableKind, WhenCondition,
    },
    source::Span,
    type_checking::{
        BuiltinType, CallableResultSource, ParameterMode, UnitAggregateProjectionReceiver,
        UnitCallReceiverOrigin, UnitCallTarget, UnitExpressionId, UnitStatementId, UnitTypeKind,
    },
};

struct Case {
    label: &'static str,
    raw: &'static str,
    bytes: usize,
    sha: [&'static str; 2],
    fnv: [u64; 2],
}

const CASES: [Case; 2] = [
    Case {
        label: "direct",
        raw: include_str!("v1_terminal_loop_when/direct.ko.in"),
        bytes: 638,
        sha: [
            "7288982f854b6e8cb6cc4721dae2b992d7c5076e2f2211928bf25b403ff2058c",
            "2267b91d97d0a450c59b34a043223b439fd26388b669017e7df2d44dfaf50092",
        ],
        fnv: [0x2ed3fc5a43bdaf85, 0x02447266de016336],
    },
    Case {
        label: "alternative",
        raw: include_str!("v1_terminal_loop_when/alternative.ko.in"),
        bytes: 674,
        sha: [
            "e3d8c3e87830ed54be1a73f23ed67560663f3fb7d8a9baa8537146ca130c646c",
            "89b171f8471f184455eaf9c7bc627bbb69558172be7d8dd1c8e06462b0832c17",
        ],
        fnv: [0x13a47c797ea35995, 0xdca92e5b227e4d02],
    },
];

#[test]
#[ignore = "Row03 actual ordinary Unit deferred first boundary; compile-only empty main, never execute poll"]
fn row03_terminal_loop_when_actual_first_boundary() {
    let mut failures = Vec::new();
    for case in &CASES {
        let project = format!("package app\n{}", case.raw);
        for (layout, (root, path, text)) in [
            ("single", "main.ko", case.raw),
            ("src", "app/Main.ko", project.as_str()),
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(text.len(), case.bytes + 12 * layout);
            assert_eq!(fingerprint(text), case.fnv[layout]);
            println!(
                "row03 {} {root} {path} SHA256={} text={text:?}",
                case.label, case.sha[layout]
            );
            match inspect(case, root, path, text) {
                Ok(()) => println!(
                    "row03 {} {root} ordinary Unit validated; actual empty-main SSA/LLVM verified; no poll/native claim",
                    case.label
                ),
                Err(error) => {
                    println!("row03 {} {root} FAILED: {error}", case.label);
                    failures.push(format!("{} {root}: {error}", case.label));
                }
            }
        }
    }
    assert!(
        failures.is_empty(),
        "row03 ordinary check/lowering failures: {failures:#?}"
    );
}

fn contains(parent: Span, child: Span) -> bool {
    parent.source_id() == child.source_id()
        && parent.start() <= child.start()
        && child.end() <= parent.end()
}

fn inspect(case: &Case, root: &str, path: &str, text: &str) -> Result<(), String> {
    let mut sources = SourceMap::new();
    let source = sources.add_source(path, text).unwrap();
    let mut descriptors = vec![UnitSourceDescriptor::new(root, path, source)];
    let (mut names, mut env) = standard_environments();
    register_standard(&mut sources, &mut descriptors, &mut names, &mut env);
    let snapshot = analyze_unit_names(sources, descriptors, names)
        .map_err(|error| format!("earlier Unit/name analysis: {error:?}"))?;
    if !snapshot.names().diagnostics().is_empty() {
        return Err(format!(
            "earlier names: {:?}",
            snapshot.names().diagnostics()
        ));
    }
    let validated_names = snapshot.validated_names().expect("actual legal names");
    let sources = snapshot.sources();
    assert_eq!(sources.source_text(source), Ok(text));
    let inputs = snapshot.inputs();
    let [input] = inputs
        .iter()
        .filter(|r| r.source_id() == source)
        .collect::<Vec<_>>()[..]
    else {
        panic!("one exact authored source");
    };
    assert_eq!(input.root_identity(), Some(root));
    assert_eq!(input.logical_path(), Some(path));
    let parsed = input.parsed();
    let ast = parsed.ast();
    let raw = check_compilation_unit_types(sources, &inputs, validated_names, &env)
        .map_err(|error| format!("earlier type analysis: {error:?}"))?;
    if !raw.diagnostics().is_empty() {
        return Err(format!("earlier type diagnostics: {:?}", raw.diagnostics()));
    }
    complete_compilation_unit_types(sources, &inputs, validated_names, &env, &raw)
        .map_err(|error| format!("earlier type completion: {error:?}"))?;
    let (validated_types, owned) =
        analyze_basic_unit_ownership(sources, &inputs, validated_names, &env, raw)
            .map_err(|error| format!("earlier ownership analysis: {error:?}"))?
            .into_result()
            .map_err(|error| format!("earlier NotBasic: {:?}", error.diagnostics()))?;
    // Examine real raw product even when ordinary validation is impossible.
    let typed = validated_types.types();
    let names = validated_names.names();
    println!(
        "actual raw FE diagnostics={:?} deferred={:?}",
        owned.diagnostics(),
        owned.deferred()
    );
    println!(
        "actual ordinary deferred-when receipt={:?}; private raw merge predecessor and owner generation UNKNOWN (not exposed by existing product)",
        owned.deferred_when_resource(&validated_types)
    );
    for (index, marker) in owned.deferred().iter().enumerate() {
        let id = marker.expression();
        let source_id = names.index().source_units()[id.source_unit().index()].source_id();
        let [input] = inputs
            .iter()
            .filter(|r| r.source_id() == source_id)
            .collect::<Vec<_>>()[..]
        else {
            panic!("actual deferred source");
        };
        let marker_span = input
            .parsed()
            .ast()
            .expressions()
            .get(id.expression())
            .unwrap()
            .span();
        println!(
            "actual published deferred[{index}] reason={:?} expression={id:?} span={marker_span:?} text={:?} (published order, not traversal chronology)",
            marker.reason(),
            sources.slice(marker_span)
        );
    }
    let actors = ["poll", "main", "timeout"].map(|name| {
        let [row] = names
            .index()
            .declarations()
            .iter()
            .filter(|r| {
                r.name() == name
                    && r.kind() == SymbolKind::Function
                    && r.name_span().source_id() == source
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual authored {name}");
        };
        let (_, _, span) = crate::ssa::unit_lower::unwrap_modified(parsed, row.root()).unwrap();
        assert_eq!(span.source_id(), source);
        (row, span)
    });
    let (poll, poll_span) = actors[0];
    let (main, main_span) = actors[1];
    let (timeout, _) = actors[2];
    let unit = poll.source_unit();
    assert!(actors.iter().all(|(row, _)| row.source_unit() == unit));
    assert_eq!(
        names.index().source_units()[unit.index()].source_id(),
        source
    );
    assert_eq!(sources.slice(main_span), Ok("fun main(): Unit {}"));
    let at = |id: UnitExpressionId| {
        assert_eq!(id.source_unit(), unit);
        let span = ast.expressions().get(id.expression()).unwrap().span();
        assert!(contains(poll_span, span));
        span
    };
    let exact = |s: &str| {
        let [id] = ast
            .expressions()
            .iter()
            .filter_map(|(id, node)| {
                (contains(poll_span, node.span()) && sources.slice(node.span()) == Ok(s))
                    .then_some(id)
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one authored poll expression {s}");
        };
        UnitExpressionId::new(unit, id)
    };
    let reference = |id: UnitExpressionId| -> UnitSymbolId {
        let [row] = names.references_at(unit, at(id)) else {
            panic!("one actual lexical reference {id:?}");
        };
        let UnitReferenceTarget::Symbol(symbol) = row.target() else {
            panic!("actual lexical symbol");
        };
        assert_eq!(symbol.source_unit(), unit);
        *symbol
    };
    let symbol_span = |symbol: UnitSymbolId| {
        let row = &names.source_units()[symbol.source_unit().index()]
            .resolution()
            .symbols()[symbol.symbol().index()];
        assert_eq!(row.id(), symbol.symbol());
        row.span()
    };
    let std_path = |source_id| {
        let [row] = inputs
            .iter()
            .filter(|r| r.source_id() == source_id)
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual provider source");
        };
        row.logical_path().expect("rooted provider")
    };

    let [(loop_id, while_node)] = ast
        .statements()
        .iter()
        .filter(|(_, node)| {
            contains(poll_span, node.span()) && matches!(node.payload(), Statement::While { .. })
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one authored while");
    };
    let Statement::While {
        condition, body, ..
    } = while_node.payload()
    else {
        unreachable!();
    };
    let condition = UnitExpressionId::new(unit, *condition);
    let loop_statement = UnitStatementId::new(unit, loop_id);
    assert_eq!(sources.slice(at(condition)), Ok("true"));
    assert!(matches!(
        ast.expressions()
            .get(condition.expression())
            .unwrap()
            .payload(),
        Expression::Literal(lang_frontend::parser::LiteralKind::Boolean(true))
    ));
    // Ordinary Boolean outcomes intentionally do not fold literal constants.
    // The actual published outcomes below are observations, not a proof of an
    // impossible false edge or a nonterminating loop.
    let body = ast.statements().get(*body).unwrap();
    let Statement::Block { elements } = body.payload() else {
        panic!("actual loop block");
    };
    let [local, terminal] = elements.as_slice() else {
        panic!("actual two-statement loop round");
    };
    let Statement::LocalVariable { declaration } = ast.statements().get(*local).unwrap().payload()
    else {
        panic!("actual fresh round binding");
    };
    let local = ast.items().get(*declaration).unwrap();
    let Item::Variable {
        kind: VariableKind::Val,
        name: NameMarker::Present(marker),
        initializer,
        ..
    } = local.payload()
    else {
        panic!("immutable fresh root");
    };
    assert_eq!(sources.slice(*marker), Ok("connection"));
    let accept = UnitExpressionId::new(unit, *initializer);
    assert_eq!(
        sources.slice(at(accept)),
        Ok("listener.accept(1.milliseconds)")
    );
    let Statement::Expression {
        expression: control,
    } = ast.statements().get(*terminal).unwrap().payload()
    else {
        panic!("actual terminal when statement");
    };
    let control = UnitExpressionId::new(unit, *control);
    let Expression::When {
        subject: Some(subject),
        entries,
        ..
    } = ast
        .expressions()
        .get(control.expression())
        .unwrap()
        .payload()
    else {
        panic!("actual subjectful when");
    };
    let subject = UnitExpressionId::new(unit, *subject);
    let connection = reference(subject);
    assert_eq!(symbol_span(connection), *marker);
    assert_eq!(sources.slice(at(subject)), Ok("connection"));
    let [ok, err] = entries.as_slice() else {
        panic!("two actual when arms");
    };
    for (entry, label) in [(ok, "Ok"), (err, "Err")] {
        assert!(matches!(
            entry.conditions.as_slice(),
            [WhenCondition::TypeTest { negated: false, .. }]
        ));
        assert!(entry.else_span.is_none());
        assert!(
            sources
                .slice(entry.span)
                .unwrap()
                .starts_with(&format!("is {label}"))
        );
    }
    assert_eq!(typed.when_closed_after(control), Some(2));
    println!(
        "actual terminal when published deferred matches={:?}",
        owned
            .deferred()
            .iter()
            .filter(|marker| marker.expression() == control)
            .collect::<Vec<_>>()
    );

    println!(
        "actual loop={loop_statement:?} span={:?} body={:?} ordinary condition={:?} loop falls={:?} terminal when={control:?} span={:?} closed={:?}",
        while_node.span(),
        body.span(),
        typed.ordinary_boolean_outcomes(condition),
        typed.loop_falls_through(loop_statement),
        at(control),
        typed.when_closed_after(control)
    );

    let call = typed
        .call(accept)
        .ok_or_else(|| "missing actual accept call descriptor".to_string())?;
    assert_eq!(call.result_source(), CallableResultSource::Owned);
    let result_type = call.return_type();
    assert_eq!(typed.symbol_type(connection), Some(result_type));
    assert_eq!(typed.expression_type(accept), Some(result_type));
    assert_eq!(typed.is_resource_type(result_type), Some(true));
    let Some(UnitTypeKind::Nominal {
        declaration,
        arguments,
    }) = typed.types().get(result_type)
    else {
        return Err("actual accept is not a checked nominal Result".into());
    };
    let result_decl = &names.index().declarations()[declaration.index()];
    assert_eq!(result_decl.id(), *declaration);
    assert_eq!(result_decl.name(), "Result");
    assert_eq!(
        std_path(result_decl.name_span().source_id()),
        "koven/core/result.ko"
    );
    let [stream_type, error_type] = arguments.as_slice() else {
        panic!("actual Result type arguments");
    };
    assert_eq!(typed.is_resource_type(*stream_type), Some(true));
    for (ty, label) in [(*stream_type, "TcpStream"), (*error_type, "NetError")] {
        let Some(UnitTypeKind::Nominal { declaration, .. }) = typed.types().get(ty) else {
            return Err(format!("actual Result payload {label} is not nominal"));
        };
        let payload = &names.index().declarations()[declaration.index()];
        assert_eq!(payload.id(), *declaration);
        assert_eq!(payload.name(), label);
        assert_eq!(
            std_path(payload.name_span().source_id()),
            "koven/net/net.ko"
        );
    }

    let target_span = match call.target() {
        UnitCallTarget::Symbol(symbol) => symbol_span(symbol),
        UnitCallTarget::Declaration(id) => names.index().declarations()[id.index()].name_span(),
        other => return Err(format!("unexpected actual accept target {other:?}")),
    };
    assert_eq!(sources.slice(target_span), Ok("accept"));
    assert_eq!(std_path(target_span.source_id()), "koven/net/net.ko");
    let receiver = call.receiver().expect("actual accept receiver");
    assert_eq!(receiver.mode(), ParameterMode::Borrow);
    let UnitCallReceiverOrigin::Expression(listener_id) = receiver.origin() else {
        panic!("actual listener receiver");
    };
    let listener = reference(listener_id);
    assert_eq!(sources.slice(at(listener_id)), Ok("listener"));
    let Expression::Call { arguments, .. } = ast
        .expressions()
        .get(accept.expression())
        .unwrap()
        .payload()
    else {
        panic!("actual accept AST");
    };
    let [duration] = arguments.as_slice() else {
        panic!("one duration actual");
    };
    let duration = UnitExpressionId::new(unit, duration.value);
    assert_eq!(sources.slice(at(duration)), Ok("1.milliseconds"));
    println!(
        "actual accept={accept:?} call={call:?} selected span={target_span:?} duration={duration:?} entered={} duration-completed={} dispatch={:?} formed-root={} binding={:?} resource={result_type:?}",
        owned.call_site_was_entered(accept),
        owned.call_argument_completed(duration),
        owned.call_may_dispatch(accept),
        owned.formed_owned_locals().contains(&connection),
        owned.binding_kind(connection)
    );

    let success = exact("connection.success");
    let error = exact("connection.error");
    let success_projection = typed
        .aggregate_projection(success)
        .ok_or_else(|| "missing actual success projection".to_string())?;
    let error_projection = typed
        .aggregate_projection(error)
        .ok_or_else(|| "missing actual error projection".to_string())?;
    for (expr, projection, entry, payload, field_name) in [
        (success, success_projection, ok, *stream_type, "success"),
        (error, error_projection, err, *error_type, "error"),
    ] {
        assert!(contains(entry.span, at(expr)));
        assert_eq!(projection.expression(), expr);
        assert_eq!(projection.ty(), payload);
        let UnitAggregateProjectionReceiver::Expression(receiver) = projection.receiver() else {
            panic!("actual explicit subject receiver");
        };
        assert_eq!(reference(receiver), connection);
        let field = projection.field();
        assert_eq!(sources.slice(symbol_span(field)), Ok(field_name));
        assert_eq!(
            std_path(symbol_span(field).source_id()),
            "koven/core/result.ko"
        );
        println!(
            "actual when field={expr:?} projection={projection:?} arm={:?}",
            entry.span
        );
    }
    assert_ne!(success_projection.field(), error_projection.field());
    let append_id = exact("peers.add(stream)");
    let append = typed
        .container_append(append_id)
        .ok_or_else(|| "missing actual MutableList append".to_string())?;
    assert_eq!(append.expression(), append_id);
    assert_eq!(append.element_type(), *stream_type);
    assert_eq!(sources.slice(at(append.element())), Ok("stream"));
    assert_eq!(sources.slice(at(append.receiver())), Ok("peers"));
    assert!(contains(ok.span, at(append_id)));
    let stream = reference(append.element());
    let peers = reference(append.receiver());
    println!(
        "actual append={append:?} deliveries={:?} receiver={:?}",
        owned
            .value_deliveries()
            .iter()
            .filter(|r| r.call() == append_id)
            .collect::<Vec<_>>(),
        owned.receiver_fact(append_id)
    );
    println!(
        "actual listener and peers bindings={:?}/{:?}",
        owned.binding_kind(listener),
        owned.binding_kind(peers)
    );

    let call_text = if case.label == "direct" {
        "timeout(connection.error)"
    } else {
        "timeout(reason)"
    };
    let timeout_id = exact(call_text);
    let timeout_call = typed
        .call(timeout_id)
        .ok_or_else(|| "missing actual authored timeout call".to_string())?;
    assert_eq!(
        timeout_call.target(),
        UnitCallTarget::Declaration(timeout.id())
    );
    assert_eq!(
        Some(timeout_call.return_type()),
        typed.types().builtin(BuiltinType::Boolean)
    );
    let [parameter] = timeout_call.arguments() else {
        panic!("one actual timeout parameter");
    };
    assert_eq!(parameter.mode(), ParameterMode::Borrow);
    let Expression::Call { arguments, .. } = ast
        .expressions()
        .get(timeout_id.expression())
        .unwrap()
        .payload()
    else {
        panic!("actual timeout call AST");
    };
    let [arg] = arguments.as_slice() else {
        panic!("one actual timeout operand");
    };
    let arg = UnitExpressionId::new(unit, arg.value);
    let borrowed_root = if case.label == "direct" {
        assert_eq!(arg, error);
        connection
    } else {
        assert_eq!(sources.slice(at(arg)), Ok("reason"));
        reference(arg)
    };
    let expected_fields = if case.label == "direct" {
        vec![error_projection.field()]
    } else {
        vec![]
    };
    let loans = owned
        .loans()
        .iter()
        .filter(|loan| loan.call() == timeout_id && loan.argument() == arg)
        .collect::<Vec<_>>();
    assert!(loans.len() <= 1, "no duplicate exact timeout loan");
    let exact_shared=loans.first().is_some_and(|loan|loan.kind()==LoanKind::Shared && matches!(loan.target(),UnitLoanTarget::Place(place) if place.root()==borrowed_root && place.as_field_path()==Some(expected_fields.as_slice())));
    let ends = owned
        .direct_call_loan_ends()
        .iter()
        .filter(|end| end.loan().call() == timeout_id && end.loan().argument() == arg)
        .collect::<Vec<_>>();
    println!(
        "OBSERVED actual timeout entered={} arg-completed={} dispatch={:?} exact-shared={exact_shared} loans={loans:?} published ends={ends:?}; missing row is UNKNOWN, not a loan receipt",
        owned.call_site_was_entered(timeout_id),
        owned.call_argument_completed(arg),
        owned.call_may_dispatch(timeout_id)
    );
    for end in ends {
        assert!(
            loans.contains(&end.loan()),
            "actual matching loan-end identity"
        );
        println!(
            "actual loan end point={:?} call-return={}",
            end.point(),
            end.point() == UnitDropPoint::CallReturn(timeout_id)
        );
    }
    let guard = exact(&format!("peers.size == 0 || !{call_text}"));
    let Expression::Binary {
        left,
        operator: BinaryOperator::LogicalOr,
        right,
        ..
    } = ast.expressions().get(guard.expression()).unwrap().payload()
    else {
        panic!("actual short-circuit OR");
    };
    let left = UnitExpressionId::new(unit, *left);
    let right = UnitExpressionId::new(unit, *right);
    assert_eq!(sources.slice(at(left)), Ok("peers.size == 0"));
    assert!(contains(at(right), at(timeout_id)));
    let abort = exact("exitProcess(3)");
    assert!(contains(err.span, at(abort)));
    let abort_call = typed
        .call(abort)
        .ok_or_else(|| "missing actual exitProcess call".to_string())?;
    assert_eq!(
        Some(abort_call.return_type()),
        typed.types().builtin(BuiltinType::Nothing)
    );
    println!(
        "actual OR left={left:?} right={right:?} guard={guard:?} abort={abort:?} falls={:?}; no inferred loan on bypass or runtime execution",
        typed.expression_falls_through(abort)
    );

    println!("actual named root/stream/peer/listener drops={:?}",owned.drops().iter().filter(|row|matches!(row.target(),UnitDropTarget::Named(s) if [connection,stream,peers,listener,borrowed_root].contains(&s))).collect::<Vec<_>>());
    if !owned.diagnostics().is_empty() || !owned.deferred().is_empty() {
        return Err(
            "ordinary ownership refused (above actual published markers); no SSA attempted".into(),
        );
    }
    let owned = owned
        .validate()
        .map_err(|error| format!("ordinary ownership validation refused: {error:?}"))?;
    let view = owned_compilation_unit_view(
        sources,
        &inputs,
        validated_names,
        &env,
        &validated_types,
        &owned,
    )
    .map_err(|error| format!("ordinary Unit view refused: {error:?}"))?;
    let (((lowered, routes), visited), verifier) =
        crate::ssa::unit_lower::observe_final_verifier(|| {
            route_gate_trace::observe_partial(&[main_span], || {
                observe(|| owned_unit_process_program(&view, main.id().into()))
            })
        });
    println!(
        "actual empty-main route visited={visited} completed={routes:?} final-verifier-calls={}",
        verifier.len()
    );
    assert!(verifier.len() <= 1);
    for capture in &verifier {
        println!(
            "actual original final verifier: {}",
            capture
                .split("END_SECTION final.verify_result")
                .next()
                .unwrap()
        );
    }
    let (program, plan) =
        lowered.map_err(|error| format!("actual empty-main lowering refused: {error:?}"))?;
    assert!(visited);
    assert_eq!(verifier.len(), 1);
    verify_program(&program).map_err(|error| format!("actual SSA refused: {error:?}"))?;
    render_verified_program_with_entry_plan(&program, plan)
        .map_err(|error| format!("actual LLVM refused: {error:?}"))?;
    let entry = program
        .module(plan.function().module())
        .unwrap()
        .function(plan.function())
        .unwrap();
    assert_eq!(entry.origin, Origin::Source(main_span));
    let key = (entry.name.clone(), main_span.start(), main_span.end());
    let matched = routes
        .iter()
        .filter_map(|(&route, rows)| rows.contains(&key).then_some(route))
        .collect::<Vec<_>>();
    assert_eq!(matched.len(), 1);
    println!(
        "actual registered empty main route={matched:?}; no poll reachability/native or FD claim"
    );
    Ok(())
}
