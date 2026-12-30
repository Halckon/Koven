//! V1-1490: original String conditional owner joined before an empty if or
//! delivered as the last operand to a Nothing function, and both original
//! working rearrangements. No native execution (all drivers intentionally exit 2).
use super::*;
use crate::ssa::{refine::route_gate_trace, unit_lower::observe_final_verifier};
use lang_frontend::{
    name_resolution::UnitSymbolId,
    parser::Expression,
    type_checking::{BuiltinType, UnitExpressionId},
};

struct Case {
    id: &'static str,
    raw: &'static str,
    bytes: [usize; 2],
    sha: [&'static str; 2],
    fnv: [u64; 2],
    control: bool,
}

const CASES: [Case; 4] = [
    Case {
        id: "second_empty",
        raw: include_str!("v1_string_terminal/second_empty.ko.in"),
        bytes: [122, 134],
        sha: [
            "fea2f10c448ed4854f51dc72523ec3c9da501c816e84f15660e293df3e321c39",
            "a543250bec636dfeceba98f77f03dc35f5e912c37b1e1215e9507fb804260712",
        ],
        fnv: [0xcd297b3d5a1e380b, 0xe2f5e400c5c69218],
        control: false,
    },
    Case {
        id: "order_swap",
        raw: include_str!("v1_string_terminal/order_swap.ko.in"),
        bytes: [122, 134],
        sha: [
            "cd267727cafad10569ed55c54558f0787d5a29767326c6185250b7a06aacd40a",
            "69f2d21eb052a89dc57f98be3540431d58c39fa09470589638329bb452c81e4e",
        ],
        fnv: [0x8b257537a2386241, 0x6533d7c41af28d2a],
        control: true,
    },
    Case {
        id: "arg_last",
        raw: include_str!("v1_string_terminal/arg_last.ko.in"),
        bytes: [183, 195],
        sha: [
            "88df740f5fe9e51c995baf3a35cb20ef9cfee7ffe28adbfb8532f6312c2dd7af",
            "69d3f3ead8770732c249ebbff0688a42204105f32d9b3aee2fbe276e658e42df",
        ],
        fnv: [0x6488cbc6a01a4593, 0x6e6d672bde26c3da],
        control: false,
    },
    Case {
        id: "bound_arg",
        raw: include_str!("v1_string_terminal/bound_arg.ko.in"),
        bytes: [207, 219],
        sha: [
            "90af99922c79a117edbac1a8a11edfc4ad74e530c8c502676b25059469fdf8ef",
            "d6fd76682eb1ca080a77e66feab4c973ff81764d25b51be12947220f3e048f5e",
        ],
        fnv: [0x63b0fb419b1f955f, 0x63f4fb19128a6eaa],
        control: true,
    },
];

#[test]
#[ignore = "V1-1490 original actual ordinary lowering/final verifier observation; no native execution"]
fn v1_1490_string_conditional_terminal_actual_failure_boundary() {
    inspect_cases(false);
}

// The regression is distinct from the historical observation: the actual
// emitted SSA must verify and the formerly failing authored actor must still
// be on the ordinary Refine route. No fallback is credited as a repair.
#[test]
fn v1_1490_string_conditional_terminal_strict_verified_regression() {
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
        "V1-1490 case={} layout={root} source={source:?} path={path} bytes={} SHA256={} text={text:?}",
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
    let _final_types =
        complete_compilation_unit_types(sources, &inputs, names, &env, &raw).unwrap();
    let string = raw.types().builtin(BuiltinType::String).unwrap();
    let source_row = &names.names().source_units()[owner.index()];
    assert_eq!(source_row.source_unit(), owner);
    assert_eq!(
        names.names().index().source_units()[owner.index()].source_id(),
        source
    );
    for symbol in source_row.resolution().symbols() {
        let id = UnitSymbolId::new(owner, symbol.id());
        println!(
            "real symbol {id:?} {} {:?} {:?} type={:?}",
            symbol.name(),
            symbol.kind(),
            symbol.span(),
            raw.symbol_type(id)
        );
    }
    let selected = ast
        .expressions()
        .iter()
        .filter_map(|(id, node)| {
            (sources.slice(node.span()) == Ok(r#"if (true) "a" else "b""#)
                && matches!(node.payload(), Expression::If { .. }))
            .then_some(UnitExpressionId::new(owner, id))
        })
        .collect::<Vec<_>>();
    let [selected] = selected.as_slice() else {
        panic!("one actual authored String selector")
    };
    assert_eq!(raw.expression_type(*selected), Some(string));
    println!("actual selected String expression={selected:?}");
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
        if matches!(node.payload(), Expression::If { .. }) {
            println!(
                "actual if {id:?} syntactic outcomes={:?} ordinary outcomes={:?}",
                raw.syntactic_if_outcomes(id),
                raw.ordinary_boolean_outcomes(id)
            );
        }
        if let Some(call) = raw.call(id) {
            println!(
                "actual call argument mapping/evaluation {id:?}: {:?}",
                call.arguments()
            );
        }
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
        "string effects={:#?}",
        facts
            .string_effects()
            .iter()
            .filter(|row| row.expression().source_unit() == owner)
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
    assert!(verifier.len() <= 1, "one original final verifier at most");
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
                let failing_actor = "main";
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
                "strict original or working rearrangement control should lower normally: {error:?}"
            );
        }
    }
}
