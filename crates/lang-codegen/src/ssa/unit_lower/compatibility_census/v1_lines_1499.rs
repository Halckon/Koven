//! Exact V1-1499 temporary String.lines provider versus named owner control.
//! Actual ordinary Unit frontend, loop-specific gate observation and eventual
//! verified SSA/LLVM. No native execution or inferred exit-path coverage.
use super::{
    canonical_std_graph::{fingerprint, register_standard},
    observe,
};
use crate::{
    llvm::render_verified_program_with_entry_plan,
    native::owned_unit_process_program,
    ssa::{model::Origin, refine::route_gate_trace, verify::verify_program},
};
use lang_frontend::{
    analysis::{UnitSourceDescriptor, analyze_basic_unit_ownership, analyze_unit_names},
    name_resolution::{SymbolKind, UnitReferenceTarget},
    ownership_checking::{
        UnitDropPoint, UnitDropTarget, UnitIterationCleanupAction, UnitIterationExitKind,
        UnitLoanTarget, UnitReceiverOwnershipKind, owned_compilation_unit_view,
    },
    parser::{Expression, Statement},
    source::SourceMap,
    type_checking::{
        BuiltinType, CallableResultSource, IntrinsicTypeConstructor, IterationProvider,
        ParameterMode, SequentialContainerKind, UnitCallReceiverOrigin, UnitCallTarget,
        UnitExpressionId, UnitStatementId, UnitTypeKind, check_compilation_unit_types,
        complete_compilation_unit_types, standard_environments,
    },
};

mod adjacent;
mod strict_physical;

struct Case<'a> {
    label: &'static str,
    raw: &'a str,
    temporary_provider: bool,
    initial_name: &'static str,
    value_name: &'static str,
    bytes: usize,
    sha: [&'static str; 2],
    fnv: [u64; 2],
}
const CASES: [Case<'static>; 2] = [
    Case {
        label: "direct",
        temporary_provider: true,
        initial_name: "initial",
        value_name: "value",
        raw: include_str!("v1_lines_1499/direct.ko.in"),
        bytes: 418,
        sha: [
            "8cb04b3935c4fa3b441895ef2c120ec6fcae38270fc7930a1d6858e2bbfca2f0",
            "988b1c730295a2f2e19c26264a2cc7e2f6e3a1df20141555981813a5bc591600",
        ],
        fnv: [0x504a145d84b869c9, 0xbfba93c86b1d0bce],
    },
    Case {
        label: "alternative",
        temporary_provider: false,
        initial_name: "initial",
        value_name: "value",
        raw: include_str!("v1_lines_1499/alternative.ko.in"),
        bytes: 440,
        sha: [
            "ab425ab1cabff27a8e027513d4b4301edab49323eab806a27c63f5bd534421cf",
            "ea7ea583315255048aff145cb9aa567f4aeedbeac6a1388e8399811c09d53f13",
        ],
        fnv: [0x752f7ac2e2a8cc31, 0x5c3338b7ff8f3c32],
    },
];

#[test]
#[ignore = "V1-1499 original String.lines temporary provider and named control actual first gate"]
fn v1_1499_lines_provider_reports_actual_return_cleanup_and_first_boundary() {
    observe_cases(&CASES, false);
}

#[test]
fn v1_1499_lines_provider_strict_originals() {
    observe_cases(&CASES, true);
}

#[test]
fn v1_1499_lines_provider_strict_renamed_helpers() {
    let original = CASES[0].raw;
    assert_eq!(original.matches("initial(").count(), 2);
    assert_eq!(original.matches("value(").count(), 2);
    let renamed = original
        .replace("initial(", "makeEnv(")
        .replace("value(", "fetchValue(");
    assert_eq!(
        renamed
            .replace("makeEnv(", "initial(")
            .replace("fetchValue(", "value("),
        original
    );
    observe_cases(
        &[Case {
            label: "renamed-helpers",
            raw: &renamed,
            temporary_provider: true,
            initial_name: "makeEnv",
            value_name: "fetchValue",
            bytes: 428,
            sha: [
                "a84261a411a7c943987ea64403befcff63b17d2c6cd721b006ef23fbd98f0149",
                "24cdaf71c053d11de6d1c0d934e234e491007c1aa9578de1584a9b88782eb4d2",
            ],
            fnv: [0x9c5aa25ff685b26d, 0x355e24088b23713e],
        }],
        true,
    );
}

fn observe_cases(cases: &[Case<'_>], strict: bool) {
    let mut accepted = 0;
    for case in cases {
        let package = format!("package app\n{}", case.raw);
        for (layout, (root, path, text)) in [
            ("single", "main.ko", case.raw),
            ("src", "app/Main.ko", package.as_str()),
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(text.len(), case.bytes + layout * 12);
            assert_eq!(fingerprint(text), case.fnv[layout]);
            println!(
                "V1-1499 {} {root} {path} SHA256={} text={text:?}",
                case.label, case.sha[layout]
            );
            let mut sources = SourceMap::new();
            let source = sources.add_source(path, text).unwrap();
            let mut descriptors = vec![UnitSourceDescriptor::new(root, path, source)];
            let (mut names, mut env) = standard_environments();
            register_standard(&mut sources, &mut descriptors, &mut names, &mut env);
            let snapshot = analyze_unit_names(sources, descriptors, names).unwrap();
            if !snapshot.names().diagnostics().is_empty() {
                println!(
                    "actual name refusal={:?}; no lowering attempted",
                    snapshot.names().diagnostics()
                );
                assert!(
                    !strict,
                    "strict original/renamed name or type analysis must succeed: {} {root} {path}",
                    case.label
                );
                assert_ne!(case.label, "alternative", "known legal named control");
                continue;
            }
            let names = snapshot.validated_names().expect("actual legal names");
            let sources = snapshot.sources();
            assert_eq!(sources.source_text(source), Ok(text));
            let inputs = snapshot.inputs();
            let [input] = inputs
                .iter()
                .filter(|r| r.source_id() == source)
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual authored source")
            };
            assert_eq!(input.root_identity(), Some(root));
            assert_eq!(input.logical_path(), Some(path));
            let ast = input.parsed().ast();
            let raw = check_compilation_unit_types(sources, &inputs, names, &env).unwrap();
            if !raw.diagnostics().is_empty() {
                println!(
                    "actual type refusal={:?}; no lowering attempted",
                    raw.diagnostics()
                );
                assert!(
                    !strict,
                    "strict original/renamed name or type analysis must succeed: {} {root} {path}",
                    case.label
                );
                assert_ne!(case.label, "alternative", "known legal named control");
                continue;
            }
            complete_compilation_unit_types(sources, &inputs, names, &env, &raw).unwrap();
            let (typed, owned) = analyze_basic_unit_ownership(sources, &inputs, names, &env, raw)
                .unwrap()
                .into_result()
                .expect("actual ordinary ownership analysis");
            println!(
                "actual FE diagnostics={:?} deferred={:?}",
                owned.diagnostics(),
                owned.deferred()
            );
            if !owned.diagnostics().is_empty() || !owned.deferred().is_empty() {
                assert!(!strict, "original FE must validate");
                println!("actual FE refusal, no route asserted");
                assert_ne!(
                    case.label, "alternative",
                    "named control must reach ordinary lowering"
                );
                continue;
            }
            let owned = owned
                .validate()
                .expect("actual ordinary validated ownership");
            let view =
                owned_compilation_unit_view(sources, &inputs, names, &env, &typed, &owned).unwrap();
            let typed = view.types();
            let owned = view.ownership();
            let names = names.names();
            // Exact lexical scopes; the provider-specific route trace already
            // records source-expression/body/joined-source/transfer/anchor.
            let actors = ["pick", "main", case.initial_name, case.value_name].map(|name| {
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
                    panic!("one actual authored {name}")
                };
                let span = ast.items().get(row.root()).unwrap().span();
                assert_eq!(span.source_id(), source);
                (row, span)
            });
            let (pick, pick_span) = actors[0];
            let (main, main_span) = actors[1];
            let unit = pick.source_unit();
            assert_eq!(
                names.index().source_units()[unit.index()].source_id(),
                source
            );
            let in_pick = |span: lang_frontend::source::Span| {
                span.source_id() == source
                    && span.start() >= pick_span.start()
                    && span.end() <= pick_span.end()
            };
            let exact = |value: &str| {
                let [id] = ast
                    .expressions()
                    .iter()
                    .filter_map(|(id, node)| {
                        (in_pick(node.span()) && sources.slice(node.span()) == Ok(value))
                            .then_some(id)
                    })
                    .collect::<Vec<_>>()[..]
                else {
                    panic!("one actual expression {value}")
                };
                UnitExpressionId::new(unit, id)
            };
            let span = |id: UnitExpressionId| {
                assert_eq!(id.source_unit(), unit);
                let span = ast.expressions().get(id.expression()).unwrap().span();
                assert!(in_pick(span));
                span
            };
            let lines = exact("note.lines()");
            let call = typed.call(lines).expect("actual lines call");
            let UnitCallTarget::Declaration(target) = call.target() else {
                panic!("actual standard extension declaration")
            };
            let decl = &names.index().declarations()[target.index()];
            assert_eq!(decl.id(), target);
            assert_eq!(sources.slice(decl.name_span()), Ok("lines"));
            assert_ne!(decl.source_unit(), unit);
            let std_src = names.index().source_units()[decl.source_unit().index()].source_id();
            let [std_input] = inputs
                .iter()
                .filter(|r| r.source_id() == std_src)
                .collect::<Vec<_>>()[..]
            else {
                panic!("one canonical standard source")
            };
            assert_eq!(std_input.logical_path(), Some("koven/text/text.ko"));
            let std_span = std_input
                .parsed()
                .ast()
                .items()
                .get(decl.root())
                .unwrap()
                .span();
            assert_eq!(std_span.source_id(), std_src);
            assert_eq!(
                sources.slice(std_span),
                Ok("borrow fun String.lines(): Array<String> = textLines(this)")
            );
            let receiver = call.receiver().expect("actual String Borrow receiver");
            assert_eq!(receiver.mode(), ParameterMode::Borrow);
            let UnitCallReceiverOrigin::Expression(note) = receiver.origin() else {
                panic!("actual local note")
            };
            assert_eq!(sources.slice(span(note)), Ok("note"));
            assert!(call.arguments().is_empty());
            assert_eq!(call.result_source(), CallableResultSource::Owned);
            let string = typed.types().builtin(BuiltinType::String).unwrap();
            assert_eq!(receiver.ty(), string);
            let array = call.return_type();
            assert_eq!(typed.expression_type(lines), Some(array));
            assert!(
                matches!(typed.types().get(array),Some(UnitTypeKind::Intrinsic{constructor:IntrinsicTypeConstructor::Array,arguments}) if arguments.as_slice()==[string])
            );
            println!(
                "actual std target={target:?} source={std_src:?} span={std_span:?} call={lines:?} receiver={receiver:?} result={array:?} dispatch={:?}",
                owned.call_may_dispatch(lines)
            );
            if let Some(fact) = owned.receiver_fact(lines) {
                assert_eq!(fact.call(), lines);
                assert_eq!(fact.source(), receiver.origin());
                assert_eq!(fact.kind(), UnitReceiverOwnershipKind::SharedLoan);
                println!(
                    "actual lines Borrow receiver fact={fact:?}; ends={:?}",
                    owned
                        .receiver_call_return_ends()
                        .iter()
                        .filter(|end| end.receiver().call() == lines)
                        .collect::<Vec<_>>()
                );
            } else {
                println!("actual lines receiver fact absent");
            }

            let [(loop_id, for_node)] = ast
                .statements()
                .iter()
                .filter(|(_, node)| {
                    in_pick(node.span()) && matches!(node.payload(), Statement::For { .. })
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual pick for")
            };
            let Statement::For {
                source: provider,
                body,
                ..
            } = for_node.payload()
            else {
                unreachable!()
            };
            let statement = UnitStatementId::new(unit, loop_id);
            let provider = UnitExpressionId::new(unit, *provider);
            let body_span = ast.statements().get(*body).unwrap().span();
            assert!(in_pick(body_span));
            if case.temporary_provider {
                assert_eq!(provider, lines);
            } else {
                assert_eq!(sources.slice(span(provider)), Ok("lines"));
            }
            let describe = typed
                .sequential_iteration(statement)
                .expect("actual typed provider");
            assert_eq!(describe.statement(), statement);
            assert_eq!(describe.source(), provider);
            assert_eq!(describe.source_type(), array);
            assert_eq!(describe.element_type(), string);
            assert_eq!(
                describe.provider(),
                IterationProvider::Sequential(SequentialContainerKind::Array)
            );
            println!(
                "actual loop {statement:?} source={provider:?} span={:?} body={body_span:?} typed={describe:?}",
                span(provider)
            );

            let early = exact("return raw");
            let tail = exact(&format!("return {}(raw,&env)", case.value_name));
            let final_return = exact("return \"\"");
            for (edge, id) in [
                ("true return", early),
                ("false-tail return", tail),
                ("exhaustion return", final_return),
            ] {
                let node = ast.expressions().get(id.expression()).unwrap();
                assert!(matches!(
                    node.payload(),
                    Expression::Return { value: Some(_), .. }
                ));
                println!(
                    "actual authored {edge} expr={id:?} span={:?} text={:?} falls={:?} target cleanup={:?}",
                    span(id),
                    sources.slice(span(id)).unwrap(),
                    typed.expression_falls_through(id),
                    owned.iteration_cleanup_at(UnitDropPoint::ControlTransfer(id))
                );
            }
            let [(branch, guard, then_branch)] = ast
                .expressions()
                .iter()
                .filter_map(|(id, node)| {
                    let Expression::If {
                        condition,
                        then_branch,
                        else_branch: None,
                        ..
                    } = node.payload()
                    else {
                        return None;
                    };
                    (in_pick(node.span())
                        && sources.slice(ast.expressions().get(*condition).unwrap().span())
                            == Ok("!raw.startsWith(\":\")"))
                    .then_some((
                        UnitExpressionId::new(unit, id),
                        UnitExpressionId::new(unit, *condition),
                        *then_branch,
                    ))
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one original guard")
            };
            let then_node = ast.statements().get(then_branch).unwrap();
            assert!(matches!(
                then_node.payload(),
                Statement::Expression { expression } if *expression == early.expression()
            ));
            assert_eq!(then_node.span(), span(early));
            assert_eq!(sources.slice(then_node.span()), Ok("return raw"));
            println!(
                "actual branch id={branch:?} source={:?} syntactic={:?} ordinary={:?}",
                span(branch),
                typed.syntactic_if_outcomes(branch),
                typed.ordinary_boolean_outcomes(guard)
            );
            let value = exact(&format!("{}(raw,&env)", case.value_name));
            let value_call = typed.call(value).expect("actual tail call");
            let value_node = ast.expressions().get(value.expression()).unwrap();
            let Expression::Call { arguments, .. } = value_node.payload() else {
                panic!("actual tail call AST");
            };
            let [raw_node, env_node] = arguments.as_slice() else {
                panic!("two actual tail args");
            };
            for (name, arg) in [("raw", raw_node), ("env", env_node)] {
                let value = UnitExpressionId::new(unit, arg.value);
                let at = span(value);
                assert_eq!(sources.slice(at), Ok(name));
                let [reference] = names.references_at(unit, at) else {
                    panic!("one real lexical reference");
                };
                let UnitReferenceTarget::Symbol(symbol) = reference.target() else {
                    panic!("actual named argument");
                };
                assert_eq!(symbol.source_unit(), unit);
                println!(
                    "actual tail operand {name}={value:?} symbol={symbol:?} marker={:?}",
                    arg.mode_marker
                );
                assert_eq!(arg.mode_marker.is_some(), name == "env");
            }

            let [raw_arg, env_arg] = value_call.arguments() else {
                panic!("two original actual arguments")
            };
            assert_eq!(
                (raw_arg.parameter_index(), raw_arg.mode()),
                (0, ParameterMode::Borrow)
            );
            assert_eq!(
                (env_arg.parameter_index(), env_arg.mode()),
                (1, ParameterMode::Inout)
            );
            let UnitCallTarget::Declaration(value_target) = value_call.target() else {
                panic!("actual value declaration")
            };
            assert_eq!(value_target, actors[3].0.id());
            println!(
                "actual tail call {value:?} mapping={:?} dispatch={:?} loans={:?} ends={:?} deliveries={:?}",
                value_call.arguments(),
                owned.call_may_dispatch(value),
                owned
                    .loans()
                    .iter()
                    .filter(|row| row.call() == value)
                    .collect::<Vec<_>>(),
                owned
                    .direct_call_loan_ends()
                    .iter()
                    .filter(|row| row.loan().call() == value)
                    .collect::<Vec<_>>(),
                owned
                    .value_deliveries()
                    .iter()
                    .filter(|row| row.call() == value)
                    .collect::<Vec<_>>()
            );

            let resolution = names
                .source_units()
                .iter()
                .find(|row| row.source_unit() == unit)
                .unwrap()
                .resolution();
            let symbols = resolution
                .symbols()
                .iter()
                .filter(|row| {
                    !row.is_synthetic()
                        && in_pick(row.span())
                        && matches!(row.name(), "raw" | "env" | "lines" | "row" | "note")
                })
                .map(|row| {
                    (
                        row.name(),
                        lang_frontend::name_resolution::UnitSymbolId::new(unit, row.id()),
                        row.span(),
                    )
                })
                .collect::<Vec<_>>();
            for (name, symbol, at) in &symbols {
                println!(
                    "actual lexical symbol={name} {symbol:?} origin={at:?} type={:?} binding={:?} formed={}",
                    typed.symbol_type(*symbol),
                    owned.binding_kind(*symbol),
                    owned.formed_owned_locals().contains(symbol)
                );
            }
            println!(
                "actual source and body drops={:?}",
                owned
                    .drops()
                    .iter()
                    .filter(|row| in_pick(row.value_origin()))
                    .collect::<Vec<_>>()
            );
            if let Some(plan) = owned.iteration(statement) {
                if strict && case.temporary_provider {
                    crate::ssa::refine::assert_lines_action_mutations(plan, span(provider));
                }

                assert_eq!(plan.descriptor(), describe);
                println!(
                    "actual iterator access={:?} source={:?} bindings={:?}",
                    plan.source_access(),
                    plan.source(),
                    plan.bindings()
                );
                match plan.source() {
                    Some(UnitLoanTarget::Temporary(id)) => {
                        assert_eq!(*id, provider);
                        println!("actual temporary provider owner={id:?}");
                    }
                    Some(UnitLoanTarget::Place(place)) => println!(
                        "actual named provider root={:?} place={place:?}",
                        place.root()
                    ),
                    source => println!("actual other provider target={source:?}"),
                }
                for exit in plan.exits() {
                    if let UnitIterationExitKind::Return(id) = exit.kind() {
                        assert!(
                            [early, tail].contains(&id),
                            "actual own loop Return identity"
                        );
                        assert_eq!(exit.point(), UnitDropPoint::ControlTransfer(id));
                    }
                    println!("actual exit={:?} point={:?}", exit.kind(), exit.point());
                    for (order, action) in exit.actions().iter().enumerate() {
                        match action {
                            UnitIterationCleanupAction::Drop(drop) => {
                                let named = match drop.target() {
                                    UnitDropTarget::Named(symbol) => symbols
                                        .iter()
                                        .find(|(_, id, _)| *id == symbol)
                                        .map(|(name, _, _)| *name),
                                    _ => None,
                                };
                                println!("actual cleanup[{order}] named={named:?} Drop={drop:?}");
                            }
                            UnitIterationCleanupAction::EndElement(id)
                            | UnitIterationCleanupAction::FinishProvider(id)
                            | UnitIterationCleanupAction::EndSource(id) => {
                                assert_eq!(*id, statement);
                                println!("actual cleanup[{order}] {action:?}");
                            }
                            _ => println!("actual cleanup[{order}] {action:?}"),
                        }
                    }
                }
            } else {
                println!("actual ordinary iteration ownership plan absent");
            }
            // Source-specific sequential_for existing actual macro hooks are
            // included in the pick route row only if production reaches them.
            let spans = actors.map(|(_, span)| span);
            let lower = || {
                route_gate_trace::observe_partial(&spans, || {
                    observe(|| {
                        let result = owned_unit_process_program(&view, main.id().into());
                        if strict && case.temporary_provider {
                            assert_eq!(
                                route_gate_trace::observed_factory_stage(
                                    pick_span,
                                    span(provider),
                                    "lines-explicit-return-anchor"
                                ),
                                [true],
                                "actual source-specific anchor must admit"
                            );
                        }
                        result
                    })
                })
            };
            #[cfg(feature = "loan-observation-test-support")]
            let (((lowered, routes), visited), verifier) =
                crate::ssa::unit_lower::observe_final_verifier(lower);
            #[cfg(not(feature = "loan-observation-test-support"))]
            let ((lowered, routes), visited) = lower();
            println!("actual route first-boundary visited={visited} completed={routes:?}");
            #[cfg(feature = "loan-observation-test-support")]
            {
                println!("actual final verifier invocations={}", verifier.len());
                assert!(
                    verifier.len() <= 1,
                    "at most one original actual final verifier"
                );
                for captured in &verifier {
                    println!("{captured}");
                }
            }
            match lowered {
                Err(error) => {
                    assert!(!strict, "original must lower normally: {error:?}");
                    println!("actual lowering refusal={error:?}, no emitted route asserted");
                    assert_ne!(
                        case.label, "alternative",
                        "named control must lower normally"
                    );
                }
                Ok((program, plan)) => {
                    assert!(visited, "actual route observation");
                    #[cfg(feature = "loan-observation-test-support")]
                    assert_eq!(verifier.len(), 1, "successful actual final verifier");
                    if let Err(error) = verify_program(&program) {
                        assert!(!strict, "original actual SSA must verify: {error:?}");
                        println!("actual SSA refusal={error:?}");
                        assert_ne!(
                            case.label, "alternative",
                            "named control actual SSA must verify"
                        );
                        continue;
                    }
                    if let Err(error) = render_verified_program_with_entry_plan(&program, plan) {
                        assert!(!strict, "original actual LLVM must verify: {error:?}");
                        println!("actual LLVM refusal={error:?}");
                        assert_ne!(
                            case.label, "alternative",
                            "named control actual LLVM must verify"
                        );
                        continue;
                    }
                    let entry = program
                        .module(plan.function().module())
                        .unwrap()
                        .function(plan.function())
                        .unwrap();
                    assert_eq!(entry.origin, Origin::Source(main_span));
                    let functions = || program.modules.iter().flat_map(|m| &m.functions);
                    for (actor, scope) in actors {
                        let [function] = functions()
                            .filter(|f| f.origin == Origin::Source(scope))
                            .collect::<Vec<_>>()[..]
                        else {
                            panic!("one actual source actor {}", actor.name())
                        };
                        let key = (function.name.clone(), scope.start(), scope.end());
                        assert_eq!(
                            functions()
                                .filter(|f| (
                                    f.name.clone(),
                                    f.origin.span().start(),
                                    f.origin.span().end()
                                ) == key)
                                .count(),
                            1
                        );
                        let matched = routes
                            .iter()
                            .filter_map(|(&route, rows)| rows.contains(&key).then_some(route))
                            .collect::<Vec<_>>();
                        assert_eq!(
                            matched.len(),
                            1,
                            "one actual verified authored source route; no preset Refine"
                        );
                        println!(
                            "actual verified actor={} source={scope:?} id={:?} route={matched:?}",
                            actor.name(),
                            function.id
                        );
                        if strict {
                            assert_eq!(
                                matched,
                                ["refine"],
                                "actual original authored callable must be Refine"
                            );
                        }
                        if actor.id() == pick.id() {
                            if strict && case.temporary_provider {
                                let callee_scope = |id: UnitExpressionId| {
                                    let UnitCallTarget::Declaration(target) =
                                        typed.call(id).unwrap().target()
                                    else {
                                        panic!("actual standard target");
                                    };
                                    let record = &names.index().declarations()[target.index()];
                                    let source = names.index().source_units()
                                        [record.source_unit().index()]
                                    .source_id();
                                    let [file] = inputs
                                        .iter()
                                        .filter(|input| input.source_id() == source)
                                        .collect::<Vec<_>>()[..]
                                    else {
                                        panic!("actual standard unit");
                                    };
                                    file.parsed()
                                        .ast()
                                        .items()
                                        .get(record.root())
                                        .unwrap()
                                        .span()
                                };
                                let starts = exact("raw.startsWith(\":\")");
                                let UnitCallReceiverOrigin::Expression(starts_receiver) =
                                    typed.call(starts).unwrap().receiver().unwrap().origin()
                                else {
                                    panic!("actual startsWith receiver")
                                };
                                let Expression::Call {
                                    arguments: marks, ..
                                } = ast
                                    .expressions()
                                    .get(starts.expression())
                                    .unwrap()
                                    .payload()
                                else {
                                    panic!("actual startsWith syntax")
                                };
                                let [colon] = marks.as_slice() else {
                                    panic!("one actual startsWith argument")
                                };
                                let starts_colon = UnitExpressionId::new(unit, colon.value);
                                assert_eq!(sources.slice(span(starts_receiver)), Ok("raw"));
                                assert_eq!(sources.slice(span(starts_colon)), Ok("\":\""));
                                strict_physical::check(
                                    &program,
                                    function,
                                    sources,
                                    strict_physical::Sites {
                                        lines: span(lines),
                                        lines_decl: std_span,
                                        loop_at: for_node.span(),
                                        guard_at: span(branch),
                                        trim: span(exact("row.trim()")),
                                        trim_decl: callee_scope(exact("row.trim()")),
                                        starts: span(exact("raw.startsWith(\":\")")),
                                        starts_decl: callee_scope(exact("raw.startsWith(\":\")")),
                                        starts_receiver: span(starts_receiver),
                                        starts_colon: span(starts_colon),
                                        initial: span(exact(&format!("{}()", case.initial_name))),
                                        initial_decl: actors[2].1,
                                        value: span(value),
                                        value_decl: actors[3].1,
                                        early: span(early),
                                        late: span(tail),
                                        exhausted: span(final_return),
                                    },
                                );
                            }

                            for block in &function.blocks {
                                println!(
                                    "actual pick block={:?} parameters={:?}",
                                    block.id, block.parameters
                                );
                                for id in &block.instructions {
                                    let row = function.instruction(*id).unwrap();
                                    println!(
                                        "actual operation={:?} source={:?} results={:?}",
                                        row.operation,
                                        sources.slice(row.origin.span()),
                                        row.results
                                    );
                                }
                                println!("actual terminator={:?}", block.terminator);
                            }
                        }
                    }
                    accepted += 1;
                    println!("actual SSA/LLVM verified, native not executed");
                }
            }
        }
    }
    if strict {
        assert_eq!(
            accepted,
            cases.len() * 2,
            "all strict case/layout observations must verify"
        );
    }
}
