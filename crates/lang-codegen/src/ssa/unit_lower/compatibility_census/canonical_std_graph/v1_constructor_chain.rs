//! V1-1498: original constructor-chain and working value-class helper.
//! Read the actual normal graph's final verification, not a synthesized SSA.
use super::*;
use crate::ssa::{
    model::{EntityId, Function, Instruction, LoanKind, Origin, ScalarConstant},
    refine::{RefineDropIndex, route_gate_trace},
};
use lang_frontend::{source::Span, type_checking::UnitExpressionId};

struct Case {
    id: &'static str,
    raw: &'static str,
    bytes: [usize; 2],
    sha: [&'static str; 2],
    fnv: [u64; 2],
    control: bool,
}

const CASES: [Case; 2] = [
    Case {
        id: "constructor-chain",
        raw: include_str!("v1_constructor_chain/constructor-chain.ko.in"),
        bytes: [112, 124],
        sha: [
            "a0db819598f459fff8735461b3f98482d50b367269c34d4ed26246ee30d6ca88",
            "164f8f1c106c18365c6c715807b94c00a68487e1f867035c6588ce89d8846c9a",
        ],
        fnv: [0xec7c7ded9d1f2156, 0xe9eff7945b70f595],
        control: false,
    },
    Case {
        id: "value-chain",
        raw: include_str!("v1_constructor_chain/value-chain.ko.in"),
        bytes: [115, 127],
        sha: [
            "d73f8eb2b25f9ab7bb9f2e3f554e579a8e0591f71188625ba0a986a50f87e55b",
            "63dacaf7e491f3076578b5dd5d434c15d21c3a7de3c61f6c8f972b8e33d94555",
        ],
        fnv: [0xb9f019362facbc79, 0xbff1bdf106a77e90],
        control: true,
    },
];

const FACTORY: Case = Case {
    id: "factory-chain",
    raw: include_str!("v1_constructor_chain/factory-chain.ko.in"),
    bytes: [109, 121],
    sha: [
        "053043ba6965658ec7d852bfc2ba035662e112ae519e65046a0ea598ad82f2aa",
        "4e5a948ae8c15b3ddddc44481ad9417548925525611210e4bbd77f24f4eaa8ec",
    ],
    fnv: [0xdbf31d76f9597f78, 0xaba6a3fbb0312279],
    control: false,
};

#[test]
fn v1_factory_long_display_actual_refine() {
    let case = &FACTORY;
    let project = format!("package app\n{}", case.raw);
    for (layout, (root, path, text)) in [
        ("single", "main.ko", case.raw),
        ("src", "app/Main.ko", project.as_str()),
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(text.len(), case.bytes[layout]);
        assert_eq!(fingerprint(text), case.fnv[layout]);
        inspect(case, root, path, text, layout);
    }
}

#[test]
#[ignore = "V1-1498 strict constructor-chain actual ordinary SSA/LLVM; native separately"]
fn v1_1498_constructor_chain_actual_failure_boundary() {
    for case in &CASES {
        let project = format!("package app\n{}", case.raw);
        for (layout, (root, path, text)) in [
            ("single", "main.ko", case.raw),
            ("src", "app/Main.ko", project.as_str()),
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(text.len(), case.bytes[layout]);
            assert_eq!(fingerprint(text), case.fnv[layout]);
            inspect(case, root, path, text, layout);
        }
    }
}

fn inspect(case: &Case, root: &str, path: &str, text: &str, layout: usize) {
    let mut sources = SourceMap::new();
    let source = sources.add_source(path, text).unwrap();
    let mut descriptors = vec![UnitSourceDescriptor::new(root, path, source)];
    let (mut names, mut env) = standard_environments();
    register_standard(&mut sources, &mut descriptors, &mut names, &mut env);
    let snapshot = analyze_unit_names(sources, descriptors, names).unwrap();
    let names = snapshot
        .validated_names()
        .expect("prior legal original names");
    let sources = snapshot.sources();
    assert_eq!(sources.source_text(source), Ok(text));
    let inputs = snapshot.inputs();
    let [input] = inputs
        .iter()
        .filter(|input| input.source_id() == source)
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual authored source input");
    };
    assert_eq!(input.root_identity(), Some(root));
    assert_eq!(input.logical_path(), Some(path));
    let ast = input.parsed().ast();
    println!(
        "V1-1498 case={} layout={root} source={source:?} path={path} bytes={} SHA256={} text={text:?}",
        case.id,
        text.len(),
        case.sha[layout]
    );

    let actors: Vec<_> = names
        .names()
        .index()
        .declarations()
        .iter()
        .filter(|row| row.kind() == SymbolKind::Function && row.name_span().source_id() == source)
        .map(|row| {
            let span = ast.items().get(row.root()).unwrap().span();
            assert_eq!(span.source_id(), source);
            (row, span)
        })
        .collect();
    let [main] = actors
        .iter()
        .filter(|(row, _)| row.name() == "main")
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual authored main");
    };
    let owner = main.0.source_unit();
    for (row, span) in &actors {
        assert_eq!(row.source_unit(), owner);
        println!(
            "actor {} id={:?} span={span:?} text={:?}",
            row.name(),
            row.id(),
            sources.slice(*span).unwrap()
        );
    }
    let raw = check_compilation_unit_types(sources, &inputs, names, &env).unwrap();
    assert!(
        raw.diagnostics().is_empty(),
        "actual typed diagnostics: {:?}",
        raw.diagnostics()
    );
    complete_compilation_unit_types(sources, &inputs, names, &env, &raw).unwrap();
    // Actual source expression IDs, exact spans and type/dispatch/projection
    // facts let the original verifier's SSA IDs be correlated with the frontend.
    for (id, node) in ast.expressions().iter() {
        let id = UnitExpressionId::new(owner, id);
        let span = node.span();
        assert_eq!(span.source_id(), source);
        println!(
            "expression {id:?} {span:?} text={:?} ast={:?} type={:?} kind={:?} category={:?} falls={:?} call={:?} construction={:?} projection={:?}",
            sources.slice(span).unwrap(),
            node.payload(),
            raw.expression_type(id),
            raw.expression_type(id).and_then(|ty| raw.types().get(ty)),
            raw.expression_category(id),
            raw.expression_falls_through(id),
            raw.call(id),
            raw.construction(id),
            raw.aggregate_projection(id)
        );
        for row in names.names().references_at(owner, span) {
            println!("reference {id:?} span={span:?} target={:?}", row.target());
        }
    }
    for (id, node) in ast.statements().iter() {
        let span = node.span();
        assert_eq!(span.source_id(), source);
        println!(
            "statement {id:?} {span:?} text={:?} ast={:?}",
            sources.slice(span).unwrap(),
            node.payload()
        );
    }
    let factory = case.id == FACTORY.id;
    let parent_text = if case.control || factory {
        "make()"
    } else {
        "Value(3L)"
    };
    let projection_text = if case.control || factory {
        "make().n"
    } else {
        "Value(3L).n"
    };
    let conversion_text = if case.control || factory {
        "make().n.toString()"
    } else {
        "Value(3L).n.toString()"
    };
    let unique_in_main = |expected: &str| {
        let ids = ast
            .expressions()
            .iter()
            .filter_map(|(id, node)| {
                let span = node.span();
                (span.start() >= main.1.start()
                    && span.end() <= main.1.end()
                    && sources.slice(span).ok() == Some(expected))
                .then_some(UnitExpressionId::new(owner, id))
            })
            .collect::<Vec<_>>();
        let [id] = ids.as_slice() else {
            panic!("unique exact expression {expected}: {ids:?}")
        };
        *id
    };
    let parent = unique_in_main(parent_text);
    let projection_id = unique_in_main(projection_text);
    let conversion = unique_in_main(conversion_text);
    let projection = raw
        .aggregate_projection(projection_id)
        .expect("actual field projection");
    assert_eq!(
        projection.receiver(),
        lang_frontend::type_checking::UnitAggregateProjectionReceiver::Expression(parent)
    );
    let conversion_call = raw.call(conversion).expect("actual conversion call");
    let receiver = conversion_call
        .receiver()
        .expect("actual conversion receiver");
    assert_eq!(
        receiver.origin(),
        lang_frontend::type_checking::UnitCallReceiverOrigin::Expression(projection_id)
    );
    if case.control || factory {
        assert!(raw.call(parent).is_some());
        if factory {
            let call = raw.call(parent).unwrap();
            assert!(matches!(
                call.target(),
                lang_frontend::type_checking::UnitCallTarget::Declaration(_)
            ));
            assert_eq!(
                call.result_source(),
                lang_frontend::type_checking::CallableResultSource::Owned
            );
            assert!(call.receiver().is_none() && call.arguments().is_empty());
            assert!(raw.construction(parent).is_none());
        }
    } else {
        assert!(raw.construction(parent).is_some());
    }
    println!("actual chain parent={parent:?} field={projection_id:?} conversion={conversion:?}");
    let (typed, owned) = analyze_basic_unit_ownership(sources, &inputs, names, &env, raw)
        .unwrap()
        .into_result()
        .expect("ordinary ownership analysis");
    println!(
        "ownership diagnostics={:?} deferred={:?}",
        owned.diagnostics(),
        owned.deferred()
    );
    assert!(owned.diagnostics().is_empty());
    assert!(
        owned.deferred().is_empty(),
        "original ordinary Unit, not a forced prepared driver"
    );
    let owned = owned.validate().expect("actual ordinary ownership");
    let view = owned_compilation_unit_view(sources, &inputs, names, &env, &typed, &owned).unwrap();
    let facts = view.ownership();
    let parent_span = ast.expressions().get(parent.expression()).unwrap().span();
    let drops = facts
        .drops()
        .iter()
        .filter(|row| {
            row.target() == lang_frontend::ownership_checking::UnitDropTarget::Temporary(parent)
        })
        .collect::<Vec<_>>();
    println!(
        "actual chain parent={parent:?} span={parent_span:?} temporary drops count={} rows={drops:?}",
        drops.len()
    );
    if !case.control {
        use lang_frontend::ownership_checking::UnitDropTarget;
        let parent_span = ast.expressions().get(parent.expression()).unwrap().span();
        let projection_span = ast
            .expressions()
            .get(projection_id.expression())
            .unwrap()
            .span();
        let outer_call = unique_in_main(if factory {
            "println(make().n.toString())"
        } else {
            "println(Value(3L).n.toString())"
        });
        let check =
            |facts: &[lang_frontend::ownership_checking::UnitDropFact], parent, call, origin| {
                RefineDropIndex::default().exact_display_parent_drop(facts, parent, call, origin)
            };
        assert!(check(facts.drops(), parent, conversion, parent_span));
        if factory {
            use lang_frontend::{
                ownership_checking::{
                    UnitReceiverOwnershipFact, UnitReceiverOwnershipKind,
                    UnitReceiverOwnershipTarget,
                },
                type_checking::{BuiltinType, UnitCallReceiverOrigin, UnitCallTarget},
            };
            let [receiver] = facts
                .receiver_facts()
                .iter()
                .filter(|row| row.call() == conversion)
                .collect::<Vec<_>>()[..]
            else {
                panic!(
                    "one actual display receiver row: {:?}",
                    facts.receiver_facts()
                );
            };
            assert!(
                !facts.loans().iter().any(|loan| loan.call() == conversion),
                "ordinary Display has no explicit argument loan"
            );
            let conversion_span = ast
                .expressions()
                .get(conversion.expression())
                .unwrap()
                .span();
            let display = view.types().call(conversion).expect("actual typed Display");
            let typed_receiver = display.receiver().expect("actual Display receiver");
            assert!(display.is_display_requirement() && display.arguments().is_empty());
            assert_eq!(
                typed_receiver.origin(),
                UnitCallReceiverOrigin::Expression(projection_id)
            );
            assert_eq!(
                typed_receiver.mode(),
                lang_frontend::type_checking::ParameterMode::Borrow
            );
            assert_eq!(
                typed_receiver.category(),
                lang_frontend::type_checking::ExpressionCategory::Place
            );
            println!("actual ordinary display receiver fact={receiver:?}");
            let long = view.types().types().builtin(BuiltinType::Long).unwrap();
            let string = view.types().types().builtin(BuiltinType::String).unwrap();
            assert_eq!(
                receiver.source(),
                UnitCallReceiverOrigin::Expression(projection_id)
            );
            assert_eq!(receiver.kind(), UnitReceiverOwnershipKind::SharedLoan);
            assert_eq!(
                receiver.target(),
                &UnitReceiverOwnershipTarget::Temporary(parent)
            );
            assert_eq!(receiver.receiver_type(), long);
            assert_eq!(
                (receiver.begin_span(), receiver.end_span()),
                (projection_span, conversion_span)
            );
            let receiver_check =
                |rows: &[UnitReceiverOwnershipFact], call, operand, parent, ty, spans| {
                    RefineDropIndex::default()
                        .exact_display_parent_receiver(rows, call, operand, parent, ty, spans)
                };
            let rows = facts.receiver_facts();
            let spans = (projection_span, conversion_span);
            assert!(receiver_check(
                rows,
                conversion,
                projection_id,
                parent,
                long,
                spans
            ));
            let mut duplicate = rows.to_vec();
            duplicate.push((*receiver).clone());
            assert!(!receiver_check(
                &duplicate,
                conversion,
                projection_id,
                parent,
                long,
                spans
            ));
            let missing = rows
                .iter()
                .filter(|row| row.call() != conversion)
                .cloned()
                .collect::<Vec<_>>();
            assert!(!receiver_check(
                &missing,
                conversion,
                projection_id,
                parent,
                long,
                spans
            ));
            assert!(!receiver_check(
                rows,
                outer_call,
                projection_id,
                parent,
                long,
                spans
            ));
            assert!(!receiver_check(
                rows, conversion, parent, parent, long, spans
            ));
            assert!(!receiver_check(
                rows,
                conversion,
                projection_id,
                projection_id,
                long,
                spans
            ));
            assert!(!receiver_check(
                rows,
                conversion,
                projection_id,
                parent,
                string,
                spans
            ));
            assert!(!receiver_check(
                rows,
                conversion,
                projection_id,
                parent,
                long,
                (parent_span, conversion_span)
            ));
            assert!(!receiver_check(
                rows,
                conversion,
                projection_id,
                parent,
                long,
                (projection_span, projection_span)
            ));
            let UnitCallTarget::Symbol(display_symbol) = display.target() else {
                panic!("actual standard Display requirement symbol");
            };
            assert_ne!(display_symbol.source_unit(), owner);
            let foreign_operand =
                UnitExpressionId::new(display_symbol.source_unit(), projection_id.expression());
            assert!(!receiver_check(
                rows,
                conversion,
                foreign_operand,
                parent,
                long,
                spans
            ));
        }
        let [drop] = drops.as_slice() else {
            panic!("one actual parent retirement")
        };
        let mut duplicate = facts.drops().to_vec();
        duplicate.push(**drop);
        assert!(!check(&duplicate, parent, conversion, parent_span));
        let missing = facts
            .drops()
            .iter()
            .copied()
            .filter(|d| d.target() != UnitDropTarget::Temporary(parent))
            .collect::<Vec<_>>();
        assert!(!check(&missing, parent, conversion, parent_span));
        if factory {
            let selected = |rows: &[lang_frontend::ownership_checking::UnitDropFact],
                            call,
                            origin| {
                RefineDropIndex::default().selected_display_parent_drop(rows, parent, call, origin)
            };
            assert_eq!(selected(facts.drops(), conversion, parent_span), Some(true));
            assert_eq!(selected(&duplicate, conversion, parent_span), Some(false));
            assert_eq!(
                selected(facts.drops(), conversion, projection_span),
                Some(false)
            );
            assert_eq!(selected(&missing, conversion, parent_span), None);
            assert_eq!(selected(facts.drops(), outer_call, parent_span), None);
        }

        assert!(!check(facts.drops(), parent, outer_call, parent_span));
        assert!(!check(facts.drops(), parent, conversion, projection_span));
        assert!(!check(
            facts.drops(),
            projection_id,
            conversion,
            parent_span
        ));
    }
    println!(
        "formed owners={:?}",
        facts
            .formed_owned_locals()
            .iter()
            .filter(|row| row.source_unit() == owner)
            .collect::<Vec<_>>()
    );
    println!(
        "drops={:#?}",
        facts
            .drops()
            .iter()
            .filter(|row| row.value_origin().source_id() == source)
            .collect::<Vec<_>>()
    );
    println!(
        "deliveries={:#?}",
        facts
            .value_deliveries()
            .iter()
            .filter(|row| row.call().source_unit() == owner)
            .collect::<Vec<_>>()
    );
    println!(
        "constructions={:#?}",
        facts
            .construction_plans()
            .iter()
            .filter(|row| row.construction().source_unit() == owner)
            .collect::<Vec<_>>()
    );
    println!(
        "loans={:#?}",
        facts
            .loans()
            .iter()
            .filter(|row| row.call().source_unit() == owner)
            .collect::<Vec<_>>()
    );
    println!(
        "call-loan ends={:#?}",
        facts
            .direct_call_loan_ends()
            .iter()
            .filter(|row| row.loan().call().source_unit() == owner)
            .collect::<Vec<_>>()
    );

    // Observe the original, ordinary native-entry lowering invocation once
    // (SSA/LLVM only). Even failure retains the original final verifier's full
    // Debug model, including exact function/block/instruction/Value IDs and
    // Source origins. No extra verifier run on invalid SSA.
    let mut actor_spans: Vec<_> = actors.iter().map(|(_, span)| *span).collect();
    let first = actors
        .iter()
        .position(|(row, _)| row.name() == "main")
        .unwrap();
    actor_spans.swap(0, first);
    let lower = || {
        route_gate_trace::observe_partial(&actor_spans, || {
            generated_routes::observe(|| {
                observe(|| owned_unit_process_program(&view, main.0.id().into()))
            })
        })
    };
    #[cfg(feature = "loan-observation-test-support")]
    let ((((lowered, completed), generated), visited), verifier) =
        crate::ssa::unit_lower::observe_final_verifier(lower);
    #[cfg(not(feature = "loan-observation-test-support"))]
    let (((lowered, completed), generated), visited) = lower();
    println!(
        "actual first route visited={visited} completed={completed:?} generated={generated:?}"
    );
    println!(
        "actual lowering={:?}",
        lowered.as_ref().map(|(_, plan)| plan.function())
    );
    #[cfg(feature = "loan-observation-test-support")]
    {
        println!("actual final verifier invocations={}", verifier.len());
        assert!(verifier.len() <= 1, "at most one original final verifier");
        for captured in &verifier {
            println!("{captured}");
        }
    }
    match lowered {
        Ok((program, plan)) => {
            assert!(visited, "actual route observation");
            #[cfg(feature = "loan-observation-test-support")]
            assert_eq!(
                verifier.len(),
                1,
                "successful original final verifier observation"
            );
            assert!(verify_program(&program).is_ok());
            let entry = program
                .module(plan.function().module())
                .unwrap()
                .function(plan.function())
                .unwrap();
            assert_eq!(entry.origin, Origin::Source(main.1));
            let key = (entry.name.clone(), main.1.start(), main.1.end());
            assert!(
                completed
                    .get("refine")
                    .is_some_and(|rows| rows.contains(&key))
            );
            assert!(
                !completed
                    .iter()
                    .any(|(&route, rows)| route != "refine" && rows.contains(&key))
            );
            if !case.control {
                let conversion_span = ast
                    .expressions()
                    .get(conversion.expression())
                    .unwrap()
                    .span();
                let projection_span = ast
                    .expressions()
                    .get(projection_id.expression())
                    .unwrap()
                    .span();
                if factory {
                    let [(make, scope)] = actors
                        .iter()
                        .filter(|(row, _)| row.name() == "make")
                        .collect::<Vec<_>>()[..]
                    else {
                        panic!("one actual maker declaration");
                    };
                    let [maker] = program
                        .modules
                        .iter()
                        .flat_map(|module| &module.functions)
                        .filter(|function| function.origin == Origin::Source(*scope))
                        .collect::<Vec<_>>()[..]
                    else {
                        panic!("one actual maker body {}", make.name());
                    };
                    let key = (maker.name.clone(), scope.start(), scope.end());
                    assert!(
                        completed
                            .get("refine")
                            .is_some_and(|rows| rows.contains(&key))
                    );
                    assert!(
                        !completed
                            .iter()
                            .any(|(&route, rows)| route != "refine" && rows.contains(&key))
                    );
                    // Authenticate the producer's own transfer, not merely its
                    // route label. The sole allocation must reach the return
                    // unchanged; the caller's short borrow/drop is separate.
                    let maker_expression = |text| {
                        let [span] = ast
                            .expressions()
                            .iter()
                            .filter_map(|(_, node)| {
                                let span = node.span();
                                (span.start() >= scope.start()
                                    && span.end() <= scope.end()
                                    && sources.slice(span) == Ok(text))
                                .then_some(span)
                            })
                            .collect::<Vec<_>>()[..]
                        else {
                            panic!("one maker expression {text}");
                        };
                        span
                    };
                    let literal = one_operation(maker, maker_expression("3L"), |op| {
                        *op == Operation::Constant(ScalarConstant::Integer(3))
                    });
                    let construction = maker_expression("Value(3L)");
                    let payload = one_operation(maker, construction, |op| {
                        matches!(op, Operation::AggregateConstruct { fields, .. }
                            if fields.as_slice() == [value(literal)])
                    });
                    let allocation = one_operation(maker, construction, |op| {
                        matches!(op, Operation::HeapAllocate { payload: actual, .. }
                            if *actual == value(payload))
                    });
                    let owner = value(allocation);
                    assert_eq!(
                        maker
                            .instructions
                            .iter()
                            .filter(|row| matches!(row.operation, Operation::HeapAllocate { .. }))
                            .count(),
                        1
                    );
                    assert!(
                        !maker
                            .instructions
                            .iter()
                            .any(|row| row.operation == (Operation::Drop { owner }))
                    );
                    let block = maker.block(allocation.block).unwrap();
                    let rows = [literal, payload, allocation];
                    let ordinals = rows.map(|row| {
                        assert_eq!(row.block, block.id);
                        block
                            .instructions
                            .iter()
                            .position(|id| *id == row.id)
                            .unwrap()
                    });
                    assert!(ordinals.windows(2).all(|pair| pair[0] < pair[1]));
                    let [terminator] = maker
                        .blocks
                        .iter()
                        .filter_map(|block| block.terminator.as_ref())
                        .filter(|terminator| {
                            matches!(
                                terminator.kind,
                                crate::ssa::model::TerminatorKind::Return { .. }
                            )
                        })
                        .collect::<Vec<_>>()[..]
                    else {
                        panic!("one real maker return");
                    };
                    assert!(matches!(&terminator.kind,
                        crate::ssa::model::TerminatorKind::Return { values }
                            if values.as_slice() == [owner]));
                    let actual = one_operation(
                        entry,
                        parent_span,
                        |op| matches!(op, Operation::DirectCall { callee, receiver: None, arguments, .. } if *callee == maker.id() && arguments.is_empty()),
                    );
                    assert_eq!(entry.instructions.iter().filter(|row| matches!(row.operation, Operation::DirectCall { callee, .. } if callee == maker.id())).count(), 1);
                    check_physical_tail(
                        entry,
                        parent_span,
                        projection_span,
                        conversion_span,
                        &[actual],
                        value(actual),
                    );
                } else {
                    let argument = unique_in_main("3L");
                    let argument_span =
                        ast.expressions().get(argument.expression()).unwrap().span();
                    check_physical_parent(
                        entry,
                        argument_span,
                        parent_span,
                        projection_span,
                        conversion_span,
                    );
                }
            } else {
                let [(make, scope)] = actors
                    .iter()
                    .filter(|(row, _)| row.name() == "make")
                    .collect::<Vec<_>>()[..]
                else {
                    panic!("one real helper declaration");
                };
                let [function] = program
                    .modules
                    .iter()
                    .flat_map(|module| &module.functions)
                    .filter(|function| function.origin == Origin::Source(*scope))
                    .collect::<Vec<_>>()[..]
                else {
                    panic!("actual helper actor {}", make.name());
                };
                let key = (function.name.clone(), scope.start(), scope.end());
                assert!(
                    completed
                        .get("refine")
                        .is_some_and(|rows| rows.contains(&key))
                );
                assert!(
                    !completed
                        .iter()
                        .any(|(&route, rows)| route != "refine" && rows.contains(&key))
                );
            }
            render_verified_program_with_entry_plan(&program, plan)
                .expect("actual verified SSA must reach LLVM");
            println!("actual SSA+LLVM verified, native not executed");
        }
        Err(error) => {
            println!("actual error={error:?}");
            panic!("legal original must lower through ordinary Refine: {error:?}");
        }
    }
}

fn one_operation(
    function: &Function,
    span: Span,
    predicate: impl Fn(&Operation) -> bool,
) -> &Instruction {
    let [row] = function
        .instructions
        .iter()
        .filter(|row| row.origin == Origin::Source(span) && predicate(&row.operation))
        .collect::<Vec<_>>()[..]
    else {
        panic!(
            "one exact authored operation at {span:?}: {:#?}",
            function.instructions
        );
    };
    row
}

fn value(row: &Instruction) -> crate::ssa::model::ValueId {
    let [EntityId::Value(value)] = row.results.as_slice() else {
        panic!("one actual Value: {row:?}")
    };
    *value
}

fn check_physical_parent(
    function: &Function,
    literal_span: Span,
    parent_span: Span,
    field_span: Span,
    conversion_span: Span,
) {
    let constant = one_operation(function, literal_span, |op| {
        *op == Operation::Constant(ScalarConstant::Integer(3))
    });
    let literal = value(constant);
    let aggregate = one_operation(
        function,
        parent_span,
        |op| matches!(op, Operation::AggregateConstruct { fields, .. } if fields.as_slice() == [literal]),
    );
    let payload = value(aggregate);
    let allocate = one_operation(
        function,
        parent_span,
        |op| matches!(op, Operation::HeapAllocate { payload: actual, .. } if *actual == payload),
    );
    let owner = value(allocate);
    check_physical_tail(
        function,
        parent_span,
        field_span,
        conversion_span,
        &[constant, aggregate, allocate],
        owner,
    );
}

fn check_physical_tail(
    function: &Function,
    parent_span: Span,
    field_span: Span,
    conversion_span: Span,
    prefix: &[&Instruction],
    owner: crate::ssa::model::ValueId,
) {
    let root = one_operation(function, field_span, |op| {
        *op == (Operation::RootPlace { owner })
    });
    let [EntityId::Place(place)] = root.results.as_slice() else {
        panic!("actual owner root place")
    };
    let lent = one_operation(function, field_span, |op| {
        *op == (Operation::BorrowBegin {
            place: *place,
            kind: LoanKind::Shared,
        })
    });
    let [EntityId::Loan(loan)] = lent.results.as_slice() else {
        panic!("actual parent shared loan")
    };
    let read = one_operation(function, field_span, |op| {
        *op == (Operation::HeapFieldRead {
            receiver: *loan,
            field: 0,
        })
    });
    let scalar = value(read);
    let end = one_operation(function, field_span, |op| {
        *op == (Operation::BorrowEnd { loan: *loan })
    });
    let convert = one_operation(function, conversion_span, |op| {
        *op == (Operation::StringFromScalar { scalar })
    });
    let drop = one_operation(function, parent_span, |op| {
        *op == (Operation::Drop { owner })
    });
    assert_eq!(
        function
            .instructions
            .iter()
            .filter(|row| row.operation == (Operation::Drop { owner }))
            .count(),
        1
    );
    assert_eq!(
        function
            .instructions
            .iter()
            .filter(|row| row.operation == (Operation::BorrowEnd { loan: *loan }))
            .count(),
        1
    );
    let rows = prefix
        .iter()
        .copied()
        .chain([root, lent, read, end, convert, drop])
        .collect::<Vec<_>>();
    let block = function.block(prefix[0].block).unwrap();
    let ordinals: Vec<_> = rows
        .iter()
        .map(|row| {
            assert_eq!(row.block, block.id);
            block
                .instructions
                .iter()
                .position(|id| *id == row.id)
                .unwrap()
        })
        .collect();
    assert!(
        ordinals.windows(2).all(|pair| pair[0] < pair[1]),
        "actual parent read→loan end→display→drop order"
    );
}
