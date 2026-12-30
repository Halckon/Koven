//! V1-1502: original local Result join failures and the working helper control.
//! Read the actual normal graph's final verification, not a synthesized SSA.
use super::*;
use crate::ssa::{refine::route_gate_trace, unit_lower::observe_final_verifier};
use lang_frontend::type_checking::UnitExpressionId;

struct Case {
    id: &'static str,
    raw: &'static str,
    bytes: [usize; 2],
    sha: [&'static str; 2],
    fnv: [u64; 2],
    control: bool,
}

const CASES: [Case; 3] = [
    Case {
        id: "minimal",
        raw: include_str!("v1_result_join/minimal.ko.in"),
        bytes: [121, 133],
        sha: [
            "9351b665b1f45dfd32d7efa9f890fa3489aa9651382cc7ef42e60e8c1fc5ee98",
            "7e80f105d6e59a2e74624568cdb84ef4b2120a3d4490b00a966388e7f8549c73",
        ],
        fnv: [0xaf4c2f2c7246eef4, 0xe7ca7ebf3fcca7a5],
        control: false,
    },
    Case {
        id: "direct",
        raw: include_str!("v1_result_join/direct.ko.in"),
        bytes: [217, 229],
        sha: [
            "8e8b889ef6f1ee5682b793aec3da7abb8f33a018777cf8edd1db1465c6981367",
            "d374a86b716f95194f70762473e1f725bcc43c98816a999df998596d12e65b8f",
        ],
        fnv: [0x923b4b6af376c24c, 0x818faad8adf3245d],
        control: false,
    },
    Case {
        id: "alternative",
        raw: include_str!("v1_result_join/alternative.ko.in"),
        bytes: [254, 266],
        sha: [
            "141dbc0c47f16954a75f8e4b97c9b454380e0e890e7ba964321bb04bb3bf7ece",
            "97b5f7a926a885507365d19a45efe9a6bca1794fbfe386f9389591df4017e05c",
        ],
        fnv: [0x9d2e168fb364eaaa, 0x8b2f583099d79cb5],
        control: true,
    },
];

#[test]
#[ignore = "V1-1502 original actual ordinary lowering/final verifier observation; no native execution"]
fn v1_1502_local_result_join_actual_failure_boundary() {
    inspect_cases(false);
}

// The regression is distinct from the historical observation: the actual
// emitted SSA must verify and the formerly failing authored actor must still
// be on the ordinary Refine route. No fallback is credited as a repair.
#[test]
fn v1_1502_local_result_join_strict_verified_regression() {
    inspect_cases(true);
}

fn inspect_cases(strict: bool) {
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
            inspect(case, root, path, text, layout, strict);
        }
    }
}

fn inspect(case: &Case, root: &str, path: &str, text: &str, layout: usize, strict: bool) {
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
        "V1-1502 case={} layout={root} source={source:?} path={path} bytes={} SHA256={} text={text:?}",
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
        .position(|(row, _)| row.name() == "report")
        .unwrap_or_else(|| {
            actors
                .iter()
                .position(|(row, _)| row.name() == "main")
                .unwrap()
        });
    actor_spans.swap(0, first);
    let ((((lowered, verifier), completed), generated), visited) =
        route_gate_trace::observe_partial(&actor_spans, || {
            generated_routes::observe(|| {
                observe(|| {
                    observe_final_verifier(|| owned_unit_process_program(&view, main.0.id().into()))
                })
            })
        });
    println!(
        "actual first route visited={visited} completed={completed:?} generated={generated:?}"
    );
    println!(
        "actual lowering={:?}",
        lowered.as_ref().map(|(_, plan)| plan.function())
    );
    println!("actual final verifier invocations={}", verifier.len());
    assert!(verifier.len() <= 1, "at most one original final verifier");
    for captured in &verifier {
        println!("{captured}");
    }
    match lowered {
        Ok((program, plan)) => {
            assert!(visited, "actual route observation");
            assert_eq!(
                verifier.len(),
                1,
                "successful original final verifier observation"
            );
            assert!(verify_program(&program).is_ok());

            if strict {
                // The observed route key alone has no SourceId. Match it to
                // exactly one physical source-origin function in this program,
                // and reject any colliding key or second recorded route.
                let functions = || program.modules.iter().flat_map(|m| &m.functions);
                let failing_actor = if case.id == "direct" {
                    "report"
                } else {
                    "main"
                };
                for (row, span) in &actors {
                    let [function] = functions()
                        .filter(|f| f.origin == crate::ssa::model::Origin::Source(*span))
                        .collect::<Vec<_>>()[..]
                    else {
                        panic!("one emitted source-qualified actor {}", row.name());
                    };
                    if row.name() == "main" {
                        assert_eq!(function.id, plan.function());
                    }
                    let identity = key(function);
                    assert_eq!(functions().filter(|f| key(f) == identity).count(), 1);
                    let routes = completed
                        .iter()
                        .filter_map(|(&route, rows)| rows.contains(&identity).then_some(route))
                        .collect::<Vec<_>>();
                    let [route] = routes.as_slice() else {
                        panic!("one actual ordinary route for {identity:?}: {routes:?}");
                    };
                    println!(
                        "strict actor {} source={span:?} function={:?} route={route}",
                        row.name(),
                        function.id
                    );
                    if !case.control && row.name() == failing_actor {
                        assert_eq!(
                            *route, "refine",
                            "formerly failing exact actor must not fall back"
                        );
                    }
                }
                assert_eq!(
                    actors
                        .iter()
                        .filter(|(row, _)| row.name() == failing_actor)
                        .count(),
                    1
                );
            }
            render_verified_program_with_entry_plan(&program, plan)
                .expect("actual verified SSA must reach LLVM");
            println!("actual SSA+LLVM verified, native not executed");
        }
        Err(error) => {
            println!("actual error={error:?}");
            assert!(
                !strict && !case.control,
                "strict original or working helper control should lower normally: {error:?}"
            );
        }
    }
}
