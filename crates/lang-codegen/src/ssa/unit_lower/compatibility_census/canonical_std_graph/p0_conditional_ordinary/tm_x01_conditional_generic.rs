//! TM-X01: source-aware observation of the original CLI failures, not a route
//! change. The ordinary Unit's first lowering error keeps its source span.
use super::super::*;
use crate::ssa::{
    LoweringErrorKind, refine::route_gate_trace, unit_lower::lower_owned_unit_with_entry,
};
use lang_frontend::{
    ownership_checking::{
        OwnershipBindingKind, OwnershipDeferredReason, UnitConditionalOwnerEdge, UnitDropTarget,
        check_compilation_unit_conditional_ownership,
    },
    parser::Expression,
    type_checking::{BuiltinType, ParameterMode, UnitCallTarget, UnitExpressionId},
};

const CLI: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../lang-cli/tests/native_cli/conditional_owner_drop.rs"
));

#[derive(Clone, Copy, Debug)]
enum Case {
    Float,
    String,
}

impl Case {
    fn builtin(self) -> BuiltinType {
        match self {
            Self::Float => BuiltinType::Float,
            Self::String => BuiltinType::String,
        }
    }
}

// Extract the actual CLI strings, including the scalar format substitutions
// and Rust escaped braces, instead of creating a different repro.
fn source(case: Case, explicit: bool) -> String {
    let census = CLI.split_once("mod generic_return_census {").unwrap().1;
    let constant = if explicit { "EXPLICIT" } else { "EXPRESSION" };
    let marker = format!("const {constant}: &str =");
    assert_eq!(census.matches(&marker).count(), 1);
    let definition = census
        .split_once(&marker)
        .unwrap()
        .1
        .split_once('"')
        .unwrap()
        .1
        .split_once('"')
        .unwrap()
        .0
        .replace("\\n", "\n");
    let function = match case {
        Case::Float => "fn scalar(definition:",
        Case::String => "fn string(definition:",
    };
    assert_eq!(census.matches(function).count(), 1);
    let caller = census
        .split_once(function)
        .unwrap()
        .1
        .split_once("r#\"")
        .unwrap()
        .1
        .split_once("\"#")
        .unwrap()
        .0;
    let caller = match case {
        Case::Float => {
            assert_eq!(caller.matches("{ty}").count(), 2);
            assert_eq!(caller.matches("{left}").count(), 3);
            assert_eq!(caller.matches("{right}").count(), 3);
            caller
                .replace("{ty}", "Float")
                .replace("{left}", "1.25f")
                .replace("{right}", "-0.5f")
                .replace("{{", "{")
                .replace("}}", "}")
        }
        Case::String => caller.to_owned(),
    };
    format!("{definition}{caller}")
}

fn inside(scope: lang_frontend::source::Span, span: lang_frontend::source::Span) -> bool {
    scope.source_id() == span.source_id()
        && scope.start() <= span.start()
        && span.end() <= scope.end()
}

fn inspect(case: Case, explicit: bool, project: bool) {
    let original = source(case, explicit);
    let project_text = format!("package app\n{original}");
    let (root, path, text) = if project {
        ("src", "app/Main.ko", project_text.as_str())
    } else {
        ("single", "single.ko", original.as_str())
    };
    println!(
        "TM-X01 {case:?} explicit={explicit} project={project} bytes={} fingerprint={:016x} source={text:?}",
        text.len(),
        fingerprint(text)
    );
    let mut sources = SourceMap::new();
    let source = sources.add_source(path, text).unwrap();
    let mut descriptors = vec![UnitSourceDescriptor::new(root, path, source)];
    let (mut names, mut env) = standard_environments();
    // Same ordinary canonical assets; no on-demand Math.big/environment import.
    register_standard_roster(&mut sources, &mut descriptors, &mut names, &mut env, false);
    let snapshot = analyze_unit_names(sources, descriptors, names).unwrap();
    let names = snapshot.validated_names().expect("actual clean names");
    let sources = snapshot.sources();
    assert_eq!(sources.source_text(source), Ok(text));
    let inputs = snapshot.inputs();
    let [input] = inputs
        .iter()
        .filter(|input| input.source_id() == source)
        .collect::<Vec<_>>()[..]
    else {
        panic!("unique actual user source input");
    };
    assert_eq!(input.root_identity(), Some(root));
    assert_eq!(input.logical_path(), Some(path));
    let ast = input.parsed().ast();
    let actor = |name| {
        let [actor] = names
            .names()
            .index()
            .declarations()
            .iter()
            .filter(|row| {
                row.name() == name
                    && row.kind() == SymbolKind::Function
                    && row.name_span().source_id() == source
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("unique source-qualified actor {name}");
        };
        let span = ast.items().get(actor.root()).unwrap().span();
        assert_eq!(span.source_id(), source);
        (actor, span)
    };
    let (pick, pick_span) = actor("pick");
    let (main, main_span) = actor("main");
    let owner = pick.source_unit();
    assert_eq!(main.source_unit(), owner);
    let [control] = ast
        .expressions()
        .iter()
        .filter_map(|(id, node)| {
            (inside(pick_span, node.span()) && matches!(node.payload(), Expression::If { .. }))
                .then_some(UnitExpressionId::new(owner, id))
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("unique actual authored conditional");
    };
    let raw = check_compilation_unit_types(sources, &inputs, names, &env).unwrap();
    assert!(
        raw.diagnostics().is_empty(),
        "actual type diagnostics: {:?}",
        raw.diagnostics()
    );
    complete_compilation_unit_types(sources, &inputs, names, &env, &raw).unwrap();
    let concrete = raw.types().builtin(case.builtin()).unwrap();
    let signature = raw
        .signatures()
        .declaration(pick.id())
        .unwrap()
        .callable()
        .unwrap();
    let [flag, a, b] = signature.parameters() else {
        panic!("three actual formals");
    };
    assert_eq!(
        flag.ty(),
        raw.types().builtin(BuiltinType::Boolean).unwrap()
    );
    assert_eq!(
        (a.mode(), b.mode()),
        (ParameterMode::Value, ParameterMode::Value)
    );
    assert_eq!(a.ty(), b.ty());
    assert_eq!(a.ty(), signature.return_type());
    let roots = [a.symbol().unwrap(), b.symbol().unwrap()];
    assert_ne!(roots[0], roots[1]);
    assert!(roots.iter().all(|root| root.source_unit() == owner));
    let calls = raw
        .calls()
        .iter()
        .filter(|row| row.target() == UnitCallTarget::Declaration(pick.id()))
        .collect::<Vec<_>>();
    assert_eq!(calls.len(), 2);
    for call in calls {
        assert_eq!(call.instance().type_arguments(), &[concrete]);
        assert_eq!(call.return_type(), concrete);
        println!("actual generic demand={call:?}");
    }
    for (id, node) in ast
        .expressions()
        .iter()
        .filter(|(_, node)| inside(pick_span, node.span()))
    {
        let id = UnitExpressionId::new(owner, id);
        println!(
            "actual expression={id:?} span={:?} source={:?} ast={:?} typed={:?} kind={:?} category={:?} falls={:?} refs={:?}",
            node.span(),
            sources.slice(node.span()),
            node.payload(),
            raw.expression_type(id),
            raw.expression_type(id).and_then(|ty| raw.types().get(ty)),
            raw.expression_category(id),
            raw.expression_falls_through(id),
            names.names().references_at(owner, node.span())
        );
    }
    let (typed, ordinary) = analyze_basic_unit_ownership(sources, &inputs, names, &env, raw)
        .unwrap()
        .into_result()
        .expect("original basic ownership analysis");
    println!(
        "actual ordinary diagnostics={:?} deferred={:?}",
        ordinary.diagnostics(),
        ordinary.deferred()
    );
    assert!(ordinary.diagnostics().is_empty());
    let owned = if ordinary.deferred().is_empty() {
        ordinary.validate().expect("ordinary ownership product")
    } else {
        // Only the real ordinary ADR-0053 fallback; no prepared/forced driver.
        assert!(
            ordinary
                .deferred()
                .iter()
                .all(|marker| marker.expression() == control
                    && marker.reason() == OwnershipDeferredReason::ResourceLifetime)
        );
        check_compilation_unit_conditional_ownership(
            sources, &inputs, names, &env, &typed, &ordinary,
        )
        .unwrap()
        .expect("actual ordinary conditional owner fallback")
    };
    let product = owned.ownership();
    assert!(product.diagnostics().is_empty() && product.deferred().is_empty());
    let conditional = product.conditional_owners();
    for root in roots {
        assert_eq!(
            product.binding_kind(root),
            Some(OwnershipBindingKind::Owned)
        );
        println!(
            "actual root={root:?} conditional={}",
            conditional.symbols().contains(&root)
        );
        for drop in product
            .drops()
            .iter()
            .filter(|row| row.target() == UnitDropTarget::Named(root))
        {
            println!(
                "actual root drop={drop:?} source={:?} conditional={}",
                sources.slice(drop.value_origin()),
                conditional.drops_at(drop.point(), root)
            );
        }
    }
    for branch in [0, 1] {
        let edge = UnitConditionalOwnerEdge::Branch { control, branch };
        println!(
            "actual conditional edge={edge:?} rows={:?}",
            conditional.edge(edge)
        );
    }
    for drop in product
        .drops()
        .iter()
        .filter(|row| inside(pick_span, row.value_origin()))
    {
        println!(
            "actual scoped drop={drop:?} source={:?}",
            sources.slice(drop.value_origin())
        );
    }
    let view = owned_compilation_unit_view(sources, &inputs, names, &env, &typed, &owned)
        .expect("actual sealed ordinary Unit");
    let lower = || {
        route_gate_trace::observe_partial(&[pick_span, main_span], || {
            observe(|| lower_owned_unit_with_entry(&view, main.id()))
        })
    };
    #[cfg(feature = "loan-observation-test-support")]
    let (((lowered, routes), visited), verifier) =
        crate::ssa::unit_lower::observe_final_verifier(lower);
    #[cfg(not(feature = "loan-observation-test-support"))]
    let ((lowered, routes), visited) = lower();
    println!("actual route visited={visited} routes={routes:?}");
    #[cfg(feature = "loan-observation-test-support")]
    {
        println!("actual final verifier count={}", verifier.len());
        assert!(verifier.len() <= 1);
        for row in &verifier {
            println!("{row}");
        }
    }
    match lowered {
        Err(error) => {
            println!(
                "actual first lowering error={error:?} source={:?}",
                error.span.map(|span| sources.slice(span))
            );
            println!("actual SSA/LLVM/native not run: lowering failed");
            assert!(!explicit, "explicit-return control must lower");
            assert_eq!(
                error.kind,
                LoweringErrorKind::MissingFact,
                "first actual error must match CLI category"
            );
            let span = error.span.expect("actual first source-qualified error");
            assert!(
                inside(pick_span, span) || inside(main_span, span),
                "first rejection must belong to an actual user actor"
            );
            assert!(visited, "actual route entry observed");
        }
        Ok((program, entry)) => {
            assert!(visited);
            verify_program(&program).expect("actual ordinary SSA");
            crate::llvm::render_verified_program_with_entry(&program, entry)
                .expect("actual ordinary LLVM");
            println!("actual SSA/LLVM verified; native not run (observation only)");
            assert!(
                explicit,
                "failure did not reproduce in this canonical source graph"
            );
        }
    }
}

macro_rules! observation {
    ($name:ident, $case:expr, $explicit:expr, $project:expr) => {
        #[test]
        #[ignore = "TM-X01 original ordinary lowering diagnostic; not a capability acceptance"]
        fn $name() {
            inspect($case, $explicit, $project);
        }
    };
}
observation!(float_expression_single, Case::Float, false, false);
observation!(float_expression_project, Case::Float, false, true);
observation!(string_expression_single, Case::String, false, false);
observation!(string_expression_project, Case::String, false, true);
observation!(float_explicit_control, Case::Float, true, false);
observation!(string_explicit_control, Case::String, true, false);
