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
            assert!(
                !explicit && matches!(case, Case::String),
                "Float and explicit-return controls must lower"
            );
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
            if !explicit && matches!(case, Case::Float) {
                assert_float_selection(&program, entry, pick_span, &routes);
            } else {
                assert!(
                    explicit,
                    "String failure did not reproduce in this canonical source graph"
                );
            }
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

/// Walk each actual acyclic CFG edge with its own block-parameter transport.
/// A copy/read never invents a new origin; each path must select its exact formal.
fn assert_float_selection(
    program: &Program,
    entry: crate::ssa::model::FunctionId,
    source: lang_frontend::source::Span,
    routes: &Counts,
) {
    use crate::ssa::model::{EntityId, EntityType, LoanKind, Origin, SsaTypeKind};
    let module = program.module(entry.module()).unwrap();
    let [worker] = module
        .functions
        .iter()
        .filter(|f| f.origin == Origin::Source(source))
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual source-qualified Float specialization")
    };
    let caller = module.function(entry).unwrap();
    let calls = caller.instructions.iter().filter(|row| matches!(row.operation, Operation::DirectCall { callee, .. } if callee == worker.id())).count();
    assert_eq!(calls, 2, "both actual original demands select this worker");
    let key = (worker.name.clone(), source.start(), source.end());
    assert!(routes.get("refine").is_some_and(|rows| rows.contains(&key)));
    assert!(
        !routes
            .get("compatibility")
            .is_some_and(|rows| rows.contains(&key))
    );
    let [flag, a, b] = worker
        .block(worker.entry_block().unwrap())
        .unwrap()
        .parameters
        .as_slice()
    else {
        panic!("actual distinct flag/a/b formals")
    };
    assert_ne!(a, b);
    let ty = |id| worker.entity(id).unwrap().ty;
    assert!(
        matches!(ty(*flag), EntityType::Loan { kind: LoanKind::Shared, target } if module.type_kind(target) == Some(&SsaTypeKind::Boolean))
            || matches!(ty(*flag), EntityType::Value(t) if module.type_kind(t) == Some(&SsaTypeKind::Boolean))
    );
    let [result] = worker.return_types.as_slice() else {
        panic!("one Float result")
    };
    assert_eq!(module.type_kind(*result), Some(&SsaTypeKind::Float32));
    assert_eq!(ty(*a), EntityType::Value(*result));
    assert_eq!(ty(*b), EntityType::Value(*result));
    assert!(matches!(a, EntityId::Value(_)) && matches!(b, EntityId::Value(_)));
    assert!(worker.instructions.iter().all(|row| !matches!(
        row.operation,
        Operation::Drop { .. } | Operation::NullableWrap { .. } | Operation::NullableNull { .. }
    )));
    assert_eq!(selected_source(worker, true), Some(*a));
    assert_eq!(selected_source(worker, false), Some(*b));
    // Reject branch inversion even when both sources have the same type.
    let mut swapped = worker.clone();
    let mut count = 0;
    for block in &mut swapped.blocks {
        if let Some(term) = block.terminator.as_mut()
            && let crate::ssa::model::TerminatorKind::Conditional {
                when_true,
                when_false,
                ..
            } = &mut term.kind
        {
            std::mem::swap(when_true, when_false);
            count += 1;
        }
    }
    assert_eq!(count, 1);
    assert_ne!(selected_source(&swapped, true), Some(*a));
    assert_ne!(selected_source(&swapped, false), Some(*b));
}

fn selected_source(function: &Function, flag_value: bool) -> Option<crate::ssa::model::EntityId> {
    use crate::ssa::model::{EntityId, PlaceAccess, TerminatorKind};
    let mut block = function.entry_block()?;
    let [flag, a, b] = function.block(block)?.parameters.as_slice() else {
        return None;
    };
    let mut roots = BTreeMap::from([(*flag, *flag), (*a, *a), (*b, *b)]);
    let mut seen = BTreeSet::new();
    let mut choices = 0;
    loop {
        if !seen.insert(block) {
            return None;
        }
        let row = function.block(block)?;
        for id in &row.instructions {
            let instruction = function.instruction(*id)?;
            let [result] = instruction.results.as_slice() else {
                return None;
            };
            let source = match instruction.operation {
                Operation::Copy { source } => EntityId::Value(source),
                Operation::Read {
                    source: PlaceAccess::Loan(loan),
                } => EntityId::Loan(loan),
                _ => return None,
            };
            let root = *roots.get(&source)?;
            roots.insert(*result, root);
        }
        let edge = match &row.terminator.as_ref()?.kind {
            TerminatorKind::Conditional {
                condition,
                when_true,
                when_false,
            } => {
                if roots.get(&EntityId::Value(*condition)) != Some(flag) || choices != 0 {
                    return None;
                }
                choices += 1;
                if flag_value { when_true } else { when_false }
            }
            TerminatorKind::Branch(edge) => edge,
            TerminatorKind::Return { values } => {
                let [value] = values.as_slice() else {
                    return None;
                };
                if choices != 1 {
                    return None;
                }
                return roots.get(&EntityId::Value(*value)).copied();
            }
            _ => return None,
        };
        let next = function.block(edge.target)?;
        if next.parameters.len() != edge.arguments.len() {
            return None;
        }
        let transported = edge
            .arguments
            .iter()
            .map(|id| roots.get(id).copied())
            .collect::<Option<Vec<_>>>()?;
        for (&parameter, root) in next.parameters.iter().zip(transported) {
            roots.insert(parameter, root);
        }
        block = edge.target;
    }
}
