//! Frozen V1 1501 branch-local borrow versus hoisted alternative.
//! Actual frontend facts and ordinary lowering only; no forced route, native
//! replay, or transfer authority. A rejected Unit cannot prove an emitted route.
use super::{
    canonical_std_graph::{fingerprint, register_standard},
    observe,
};
use crate::{
    llvm::render_verified_program_with_entry_plan,
    native::owned_unit_process_program,
    ssa::{
        model::Origin,
        refine::{build::v1_1501_observation, route_gate_trace},
        verify::verify_program,
    },
};
use lang_frontend::{
    analysis::{UnitSourceDescriptor, analyze_basic_unit_ownership, analyze_unit_names},
    name_resolution::{SymbolKind, UnitReferenceTarget},
    ownership_checking::{
        OwnershipBindingKind, UnitDropTarget, UnitLoanAction, owned_compilation_unit_view,
    },
    parser::Expression,
    source::SourceMap,
    type_checking::{
        BuiltinType, ParameterMode, UnitAggregateProjectionReceiver, UnitExpressionId,
        check_compilation_unit_types, complete_compilation_unit_types, standard_environments,
    },
};

const DIRECT: &str = include_str!("v1_borrow_try_1501/direct.ko.in");
const ALTERNATIVE: &str = include_str!("v1_borrow_try_1501/alternative.ko.in");

#[test]
#[ignore = "V1-1501 exact original branch borrow and alternative actual first-gate observation"]
fn v1_1501_branch_borrow_try_reports_actual_first_gate_and_cleanup() {
    inspect_cases(false);
}

#[test]
fn v1_1501_branch_borrow_try_strict_verified_regression() {
    inspect_cases(true);
}

fn inspect_cases(strict: bool) {
    for (label, raw, bytes, raw_sha, wrapped_sha, fnv) in [
        (
            "direct",
            DIRECT,
            472,
            "bccbb0a22993eb1afc0ebb15a445b14d99c2e408be681a50d7c9b2dac95be387",
            "954f8171f27c407332f08e969e3c6812d33ba26ecc8e5c131a6cb609e38ff3b8",
            [0x637a9ec9db6bc304, 0x43e4ce3347d6ddef],
        ),
        (
            "alternative",
            ALTERNATIVE,
            468,
            "4b66e081771f5999b56d968f49b6c10b684b116dad82e2c8aa73df6cc90da0cb",
            "8a057c542f0a8733e872bd94962897939c88e62fff46616f583d5c187b29735b",
            [0x4fb853cf2e3b6dbe, 0x95cedfe99b9881d1],
        ),
    ] {
        // Exact archived probe bytes and historical Project header. These are
        // checked against the replay manifest independently of this observer.
        assert_eq!(raw.len(), bytes);
        let source = format!("package app\n{raw}");
        assert_eq!(source.len(), bytes + 12);
        println!(
            "V1-1501 case={label} exact-raw-sha={raw_sha} package-sha={wrapped_sha} source={source:?}"
        );
        for (layout, (root_name, path, source)) in [
            ("single", "main.ko", raw),
            ("src", "app/Main.ko", source.as_str()),
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(source.len(), bytes + 12 * layout);
            assert_eq!(fingerprint(source), fnv[layout]);
            println!("V1-1501 case={label} layout={root_name} path={path} source={source:?}");
            // The real CLI uses the canonical Result declaration. A memory
            // document with no standard graph only diagnoses missing names.
            let mut sources = SourceMap::new();
            let source_id = sources.add_source(path, source).unwrap();
            let mut descriptors = vec![UnitSourceDescriptor::new(root_name, path, source_id)];
            let (mut names, mut env) = standard_environments();
            register_standard(&mut sources, &mut descriptors, &mut names, &mut env);
            let snapshot = analyze_unit_names(sources, descriptors, names).unwrap();
            assert!(
                snapshot.names().diagnostics().is_empty(),
                "original legal name diagnostics: {:?}",
                snapshot.names().diagnostics()
            );
            let names = snapshot
                .validated_names()
                .expect("original legal names in actual standard graph");
            let sources = snapshot.sources();
            assert_eq!(sources.source_text(source_id), Ok(source));
            let inputs = snapshot.inputs();
            let [input] = inputs
                .iter()
                .filter(|row| row.source_id() == source_id)
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual authored source");
            };
            assert_eq!(input.root_identity(), Some(root_name));
            assert_eq!(input.logical_path(), Some(path));
            let ast = input.parsed().ast();
            let raw_types = check_compilation_unit_types(sources, &inputs, names, &env).unwrap();
            assert!(
                raw_types.diagnostics().is_empty(),
                "actual type diagnostics: {:?}",
                raw_types.diagnostics()
            );
            complete_compilation_unit_types(sources, &inputs, names, &env, &raw_types).unwrap();
            let (typed, owned) =
                analyze_basic_unit_ownership(sources, &inputs, names, &env, raw_types)
                    .unwrap()
                    .into_result()
                    .expect("ordinary ownership analysis");
            assert!(
                owned.diagnostics().is_empty(),
                "actual ownership diagnostics: {:?}",
                owned.diagnostics()
            );
            assert!(
                owned.deferred().is_empty(),
                "original ordinary Unit, actual deferred={:?}",
                owned.deferred()
            );
            let owned = owned.validate().expect("actual normal validated ownership");
            let view =
                owned_compilation_unit_view(sources, &inputs, names, &env, &typed, &owned).unwrap();
            let typed = view.types();
            let owned = view.ownership();
            let names = names.names();
            let actors = ["read", "collect", "main"].map(|name| {
                let [row] = names
                    .index()
                    .declarations()
                    .iter()
                    .filter(|row| {
                        row.kind() == SymbolKind::Function
                            && row.name() == name
                            && row.name_span().source_id() == source_id
                    })
                    .collect::<Vec<_>>()[..]
                else {
                    panic!("one actual user declaration {name}");
                };
                let decl = row.id();
                let span = ast.items().get(row.root()).unwrap().span();
                let start = source.find(&format!("fun {name}(")).unwrap();
                let end = source[start..]
                    .find("\n\nfun ")
                    .map_or(source.len(), |offset| start + offset);
                assert_eq!(span.source_id(), source_id);
                assert_eq!(
                    (span.start(), span.end()),
                    (start, source[..end].trim_end().len())
                );
                (name, decl, span)
            });
            let (_, read, _) = actors[0];
            let (_, collect, scope) = actors[1];
            let (_, main, _) = actors[2];
            let record = &names.index().declarations()[collect.index()];
            assert_eq!(record.id(), collect);
            let source_unit = record.source_unit();
            let signature = typed
                .signatures()
                .declaration(collect)
                .unwrap()
                .callable()
                .unwrap();
            let [formal] = signature.parameters() else {
                panic!("actual one-parameter collect");
            };
            let root = formal.symbol().expect("actual collect formal");
            assert_eq!(root.source_unit(), source_unit);
            // The source has an implicit Borrow receiver parameter, not own.
            // Its Node temporaries belong to main; they cannot be dropped by collect.
            assert_eq!(formal.mode(), ParameterMode::Borrow);
            assert_eq!(owned.binding_kind(root), Some(OwnershipBindingKind::Shared));

            let at = |start: usize, text: &str| {
                assert_eq!(&source[start..start + text.len()], text);
                let [id] = ast
                    .expressions()
                    .iter()
                    .filter_map(|(id, node)| {
                        let span = node.span();
                        (span.source_id() == scope.source_id()
                            && span.start() == start
                            && span.end() == start + text.len())
                        .then_some(id)
                    })
                    .collect::<Vec<_>>()[..]
                else {
                    panic!("one source-qualified authored expression {text:?} at {start}");
                };
                UnitExpressionId::new(source_unit, id)
            };
            let exact = |text: &str| {
                let start = source.find(text).unwrap();
                assert_eq!(source.matches(text).count(), 1, "{text}");
                at(start, text)
            };
            let marker_text = "borrow val items = ";
            let marker_start = source.find(marker_text).unwrap();
            let initializer = at(marker_start + marker_text.len(), "node.items");
            let receiver = at(marker_start + marker_text.len(), "node");
            let field = typed
                .aggregate_projection(initializer)
                .expect("actual typed field");
            assert_eq!(field.expression(), initializer);
            assert_eq!(
                field.receiver(),
                UnitAggregateProjectionReceiver::Expression(receiver)
            );
            let node = ast.expressions().get(receiver.expression()).unwrap();
            assert!(matches!(node.payload(), Expression::Name));
            let [reference] = names.references_at(source_unit, node.span()) else {
                panic!("one actual root reference");
            };
            assert_eq!(reference.target(), &UnitReferenceTarget::Symbol(root));

            let condition = exact("node.items.size > 0");
            let selected_return = exact("return Ok(items.size)");
            let propagation = exact("read(0)?");
            let call = at(source.find("read(0)?").unwrap(), "read(0)");
            let final_return = exact("return Ok(n)");
            let branch_local = marker_start > source.find("node.items.size > 0").unwrap();
            assert_eq!(branch_local, label == "direct");
            let descriptor = typed
                .result_propagation(propagation)
                .expect("actual checked ?");
            assert_eq!(descriptor.operand(), call);
            assert_eq!(descriptor.return_carrier(), signature.return_type());
            let int = typed.types().builtin(BuiltinType::Int).unwrap();
            assert_eq!(descriptor.success_type(), int);
            assert_eq!(descriptor.error_type(), int);
            let read_call = typed.call(call).expect("actual read call");
            assert_eq!(read_call.expression(), call);
            assert_eq!(
                read_call.target(),
                lang_frontend::type_checking::UnitCallTarget::Declaration(read)
            );
            println!(
                "actual collect root={root:?} field={field:?} cond={condition:?} outcomes={:?} branch_local={branch_local} true_return={selected_return:?} propagation={propagation:?}/{descriptor:?} final_return={final_return:?}",
                typed.ordinary_boolean_outcomes(condition)
            );

            let bindings = owned
                .borrow_results()
                .bindings()
                .iter()
                .filter(|fact| fact.initializer() == initializer)
                .collect::<Vec<_>>();
            println!("actual initializer {initializer:?} binding-candidates={bindings:?}");
            let [binding] = bindings.as_slice() else {
                panic!("one actual lexical binding")
            };
            let binding_symbol = binding.binding();
            for binding in bindings {
                let end_rows = owned
                    .borrow_results()
                    .ends()
                    .iter()
                    .filter(|end| end.binding() == binding.binding())
                    .collect::<Vec<_>>();
                println!("actual lexical binding={binding:?} end rows={end_rows:?}");
            }
            let collect_drops = owned
                .drops()
                .iter()
                .filter(|drop| drop.target() == UnitDropTarget::Named(root))
                .collect::<Vec<_>>();
            println!("actual collect formal drops={collect_drops:?}");
            assert!(
                collect_drops.is_empty(),
                "incoming Borrow Node belongs to caller"
            );
            for (call_text, node_text) in [
                (
                    "collect(Node(mutableListOf(1,2,3)))",
                    "Node(mutableListOf(1,2,3))",
                ),
                (
                    "collect(Node(mutableListOf<Int>()))",
                    "Node(mutableListOf<Int>())",
                ),
            ] {
                let actor_call = exact(call_text);
                let owner = exact(node_text);
                let descriptor = typed.call(actor_call).expect("actual caller dispatch");
                assert_eq!(
                    descriptor.target(),
                    lang_frontend::type_checking::UnitCallTarget::Declaration(collect)
                );
                let [parameter] = descriptor.arguments() else {
                    panic!("one actual caller borrow");
                };
                assert_eq!(
                    (
                        parameter.argument_index(),
                        parameter.parameter_index(),
                        parameter.mode()
                    ),
                    (0, 0, ParameterMode::Borrow)
                );
                println!(
                    "actual caller Node owner={owner:?} call={actor_call:?} construction={:?} loans={:?} normal loan ends={:?} temporary drops={:?}",
                    typed.construction(owner),
                    owned
                        .loans()
                        .iter()
                        .filter(|row| row.call() == actor_call)
                        .collect::<Vec<_>>(),
                    owned
                        .direct_call_loan_ends()
                        .iter()
                        .filter(|row| row.loan().call() == actor_call)
                        .collect::<Vec<_>>(),
                    owned
                        .drops()
                        .iter()
                        .filter(|row| row.target() == UnitDropTarget::Temporary(owner))
                        .collect::<Vec<_>>(),
                );
            }
            // Record actual source-local planner order, never cross-call or
            // cross-branch dynamic order. The catalog is explicitly partial.
            for catalog in owned
                .loan_action_observations()
                .iter()
                .filter(|row| row.source() == source_unit)
            {
                println!("actual loan catalog coverage={:?}", catalog.coverage());
                for (i, action) in catalog.actions().iter().enumerate() {
                    if matches!(
                        action,
                        UnitLoanAction::BorrowBindingEnd(_)
                            | UnitLoanAction::Cleanup { .. }
                            | UnitLoanAction::Begin(_)
                    ) {
                        println!("  planner ordinal={i} actual action={action:?}");
                    }
                }
            }
            for (name, decl, scope) in actors {
                let record = &names.index().declarations()[decl.index()];
                assert_eq!(record.id(), decl);
                assert_eq!(record.source_unit(), source_unit);
                println!(
                    "actual actor {name} {decl:?}/{scope:?} signature={:?}",
                    typed.signatures().declaration(decl)
                );
                for (id, node) in ast.expressions().iter() {
                    let span = node.span();
                    if span.source_id() != scope.source_id()
                        || span.start() < scope.start()
                        || span.end() > scope.end()
                    {
                        continue;
                    }
                    let id = UnitExpressionId::new(source_unit, id);
                    println!(
                        "actual expression {id:?}/{span:?} text={:?} type={:?} call={:?} construction={:?} projection={:?} falls={:?}",
                        sources.slice(span),
                        typed.expression_type(id),
                        typed.call(id),
                        typed.construction(id),
                        typed.aggregate_projection(id),
                        typed.expression_falls_through(id)
                    );
                }
                println!(
                    "actual actor drops={:?}",
                    owned
                        .drops()
                        .iter()
                        .filter(|row| {
                            let span = row.value_origin();
                            span.source_id() == scope.source_id()
                                && span.start() >= scope.start()
                                && span.end() <= scope.end()
                        })
                        .collect::<Vec<_>>()
                );
            }

            let [control] = ast
                .expressions()
                .iter()
                .filter_map(|(id, node)| {
                    matches!(node.payload(), Expression::If { condition: actual, .. }
                    if *actual == condition.expression())
                    .then_some(UnitExpressionId::new(source_unit, id))
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual if control");
            };
            let (((lowered, routes), visited), guard_rows) = v1_1501_observation::observe(
                scope,
                control,
                selected_return,
                propagation,
                binding_symbol,
                || {
                    route_gate_trace::observe_partial(&[scope, actors[0].2, actors[2].2], || {
                        observe(|| owned_unit_process_program(&view, main.into()))
                    })
                },
            );
            println!("actual V1-1501 builder state={guard_rows:#?}");
            let [true_before, true_after, false_before, false_after] = guard_rows.arms.as_slice()
            else {
                panic!("four actual ordered arm observations: {guard_rows:?}");
            };
            assert_eq!(
                (true_before.index, true_before.before, true_before.continues),
                (0, true, None)
            );
            assert_eq!(
                (true_after.index, true_after.before, true_after.continues),
                (0, false, Some(false))
            );
            assert_eq!(
                (
                    false_before.index,
                    false_before.before,
                    false_before.continues
                ),
                (1, true, None)
            );
            assert_eq!(
                (false_after.index, false_after.before, false_after.continues),
                (1, false, Some(true))
            );
            assert!(true_before.block.is_some() && true_after.block.is_none());
            assert!(false_before.block.is_some() && false_after.block.is_some());
            let local = |arm: &v1_1501_observation::Arm| {
                arm.bindings
                    .iter()
                    .find(|row| row.symbol == binding_symbol)
                    .cloned()
            };
            assert_eq!(local(true_before).is_some(), !branch_local);
            let [guard] = guard_rows.guards.as_slice() else {
                panic!("one actual propagation guard");
            };
            assert_eq!(guard.expression, propagation);
            assert_eq!(sources.slice(guard.span), Ok("read(0)?"));
            assert!(guard.block.is_some());
            println!(
                "actual propagation component results={:?}, pending={:?}",
                guard.predicates, guard.pending
            );
            let transfer =
                lang_frontend::ownership_checking::UnitDropPoint::ControlTransfer(selected_return);
            let [ended] = guard_rows
                .ends
                .iter()
                .filter(|row| row.point == transfer)
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual true return End");
            };
            let formed = &ended.binding;
            assert_eq!(formed.root, Some(root));
            if let Some(after) = local(true_after) {
                assert_eq!(&after, formed);
            }
            let mut expected_end = vec![formed.loan];
            expected_end.extend(
                formed
                    .sources
                    .as_ref()
                    .expect("actual source chain")
                    .iter()
                    .rev(),
            );
            assert!(ended.emitted.ends_with(&expected_end));
            assert_ne!(Some(ended.block), guard.block);
            let live = guard
                .bindings
                .iter()
                .find(|row| row.symbol == binding_symbol);
            if let Some(live) = live {
                assert_eq!(live.root, Some(root));
                assert_eq!(live.loan, formed.loan);
                assert_eq!(live.sources, formed.sources);
                assert_eq!(Some(live.clone()), local(false_after));
            }
            let propagation_point =
                lang_frontend::ownership_checking::UnitDropPoint::ControlTransfer(propagation);
            let actual_end = formed.ends.contains(&propagation_point);
            assert_eq!(actual_end, !branch_local, "actual frontend lexical scope");
            if !guard.predicates[2] && live.is_some() && !actual_end {
                println!(
                    "observed stale branch-local binding at actual propagation guard; no fabricated edge End"
                );
            }
            if strict && branch_local {
                assert!(guard.predicates.into_iter().all(|value| value));
                assert!(
                    local(true_after).is_none()
                        && local(false_before).is_none()
                        && local(false_after).is_none()
                        && live.is_none(),
                    "only already-ended lexical arm state is removed"
                );
                assert!(
                    !guard_rows
                        .ends
                        .iter()
                        .any(|row| row.point == propagation_point),
                    "no artificial Err edge retirement"
                );
            }
            if !branch_local {
                assert!(guard.predicates.into_iter().all(|value| value));
                assert!(live.is_some());
                let [failure_end] = guard_rows
                    .ends
                    .iter()
                    .filter(|row| row.point == propagation_point)
                    .collect::<Vec<_>>()[..]
                else {
                    panic!("actual outer binding Err edge end");
                };
                assert!(failure_end.emitted.ends_with(&expected_end));
                assert_ne!(Some(failure_end.block), guard.block);
            }
            println!("actual relevant-entry-visited={visited} completed-events={routes:?}");
            if strict {
                assert!(
                    visited && lowered.is_ok(),
                    "strict source must lower: {:?}",
                    lowered.as_ref().err()
                );
            }
            match lowered {
                Err(error) => {
                    if !guard.predicates.into_iter().all(|value| value) {
                        assert_eq!(error.span(), Some(guard.span));
                    }
                    println!(
                        "actual lowering refusal={error:?} exact-source={:?}; no verified emitted route claimed",
                        error.span().map(|span| sources.slice(span))
                    );
                    assert_ne!(
                        label, "alternative",
                        "working original alternative should lower normally"
                    );
                }
                Ok((program, plan)) => {
                    let entry = plan.function();
                    // Only an actual verified whole program provides physical
                    // route evidence. A later verifier/LLVM failure is recorded.
                    if let Err(error) = verify_program(&program) {
                        println!("actual SSA refusal {error:?}");
                        assert!(!strict && label != "alternative");
                        continue;
                    }
                    match render_verified_program_with_entry_plan(&program, plan) {
                        Ok(_) => println!("actual SSA and LLVM verified"),
                        Err(error) => {
                            println!("actual LLVM refusal {error:?}");
                            assert!(!strict && label != "alternative");
                            continue;
                        }
                    }
                    let functions = || program.modules.iter().flat_map(|m| &m.functions);
                    for (name, decl, span) in actors {
                        let actual = functions()
                            .filter(|row| row.origin == Origin::Source(span))
                            .collect::<Vec<_>>();
                        let [function] = actual.as_slice() else {
                            panic!("one source-qualified actor {name}, actual={}", actual.len());
                        };
                        if decl == main {
                            assert_eq!(function.id, entry);
                        }
                        let key = (function.name.clone(), span.start(), span.end());
                        let matches = routes
                            .iter()
                            .filter_map(|(&route, rows)| rows.contains(&key).then_some(route))
                            .collect::<Vec<_>>();
                        assert!(
                            matches.len() <= 1,
                            "ambiguous actual completed identity {key:?}: {matches:?}"
                        );
                        if strict {
                            assert_eq!(
                                matches.as_slice(),
                                ["refine"],
                                "actual source-qualified actor {name}"
                            );
                        }
                        println!(
                            "actual verified actor={name} span={span:?} id={:?} completed={matches:?}",
                            function.id
                        );
                        for block in &function.blocks {
                            println!(
                                "actual block {:?} parameters={:?}",
                                block.id, block.parameters
                            );
                            for id in &block.instructions {
                                let row = function
                                    .instruction(*id)
                                    .expect("real physical instruction");
                                println!(
                                    "actual {:?} source={:?} results={:?}",
                                    row.operation,
                                    sources.slice(row.origin.span()),
                                    row.results
                                );
                            }
                            println!("actual terminator={:?}", block.terminator);
                        }
                    }
                }
            }
        }
    }
}
