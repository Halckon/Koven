//! Derived minimal ordinary readBytes Result-to-Elvis diagnostic, not the
//! Benchmark raw fixture. No native object emission, stdin reads or execution.
//! Reference: Koven-Benchmarks 670e19ca924709ee1a4bc857b156934eadab1508,
//! bench/v1/coverage.md 2105–2107; Koven 057d5d296 io_error_reasons.rs
//! COUNT_BODY supplies the split control's original structure.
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
    analysis::{UnitSourceDescriptor, analyze_final_basic_unit_ownership, analyze_unit_names},
    name_resolution::SymbolKind,
    ownership_checking::owned_compilation_unit_view,
    source::SourceMap,
    type_checking::{
        BuiltinType, CallableResultSource, Copyability, IntrinsicTypeConstructor, UnitExpressionId,
        UnitTypeKind, check_compilation_unit_types, complete_compilation_unit_types,
        standard_environments,
    },
};

// Deliberately no awaitBytes or file receiver; the only difference between
// the split and direct forms is removal of the intermediate nullable binding.
const SPLIT: &str = r#"import koven.io.IoError
import koven.io.stdin
fun count(): Result<Int, IoError> {
    var total = 0
    while (true) {
        val maybe = stdin.readBytes(4)?
        val bytes = maybe ?: break
        total = total + bytes.size
    }
    return Ok(total)
}
fun main(): Result<Unit, IoError> {
    val total = count()?
    println("${total}")
    return Ok(Unit)
}
"#;
const SPLIT_SITE: &str = "val maybe = stdin.readBytes(4)?\n        val bytes = maybe ?: break";
const DIRECT_SITE: &str = "val bytes = stdin.readBytes(4)? ?: break";

#[test]
#[ignore = "E3 Result/nullable/Elvis direct break actual first-gate diagnostic; no native execution"]
fn ordinary_read_bytes_result_elvis_direct_and_split_observe_actual_gates() {
    assert_eq!(SPLIT.matches(SPLIT_SITE).count(), 1);
    let direct = SPLIT.replace(SPLIT_SITE, DIRECT_SITE);
    assert_eq!(direct.matches(DIRECT_SITE).count(), 1);
    let mut failures = Vec::new();
    for (case, raw) in [("split", SPLIT), ("direct", direct.as_str())] {
        let project = format!("package app\n{raw}");
        for (root, path, source) in [
            ("single", "main.ko", raw),
            ("src", "app/main.ko", project.as_str()),
        ] {
            let label = format!("{case}/{root}");
            println!(
                "derived-read-elvis {label} source-bytes={} fnv1a64={:016x} source={source:?}",
                source.len(),
                fingerprint(source)
            );
            match inspect(root, path, source, case == "direct") {
                Ok(()) => println!("derived-read-elvis {label} verified SSA/LLVM only"),
                Err(stage) => {
                    println!("derived-read-elvis {label} first-rejection={stage}");
                    failures.push((label, stage));
                }
            }
        }
    }
    // A diagnostic run must not hide broken split controls or report the
    // direct UnsupportedNode as a successful compilation. Log all layouts
    // before failing, so the first error does not mask the other observations.
    assert!(failures.is_empty(), "actual rejected cases: {failures:?}");
}

fn inspect(root: &str, path: &str, source: &str, direct: bool) -> Result<(), String> {
    let mut sources = SourceMap::new();
    let user = sources.add_source(path, source).unwrap();
    let mut descriptors = vec![UnitSourceDescriptor::new(root, path, user)];
    let (mut names, mut env) = standard_environments();
    register_standard(&mut sources, &mut descriptors, &mut names, &mut env);
    let snapshot = analyze_unit_names(sources, descriptors, names)
        .map_err(|error| format!("names: {error:?}"))?;
    if !snapshot.names().diagnostics().is_empty() {
        return Err(format!("names: {:?}", snapshot.names().diagnostics()));
    }
    let names = snapshot.validated_names().unwrap();
    let sources = snapshot.sources();
    let inputs = snapshot.inputs();
    assert_eq!(sources.source_text(user), Ok(source));
    let [input] = inputs
        .iter()
        .filter(|input| input.source_id() == user)
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual authored source");
    };
    assert_eq!(input.root_identity(), Some(root));
    assert_eq!(input.logical_path(), Some(path));
    let ast = input.parsed().ast();
    let declarations = names.names().index().declarations();
    let actor = |name| {
        let [row] = declarations
            .iter()
            .filter(|row| {
                row.kind() == SymbolKind::Function
                    && row.name() == name
                    && row.name_span().source_id() == user
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual authored function {name}");
        };
        row
    };
    let count = actor("count");
    let main = actor("main");
    let scope = ast.items().get(count.root()).unwrap().span();
    let main_span = ast.items().get(main.root()).unwrap().span();
    let exact = |fragment| {
        let [id] = ast
            .expressions()
            .iter()
            .filter_map(|(id, node)| {
                let span = node.span();
                (span.source_id() == user
                    && scope.start() <= span.start()
                    && span.end() <= scope.end()
                    && sources.slice(span) == Ok(fragment))
                .then_some(id)
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one exact source expression {fragment:?}");
        };
        UnitExpressionId::new(count.source_unit(), id)
    };

    let raw = check_compilation_unit_types(sources, &inputs, names, &env)
        .map_err(|error| format!("types: {error:?}"))?;
    if !raw.diagnostics().is_empty() {
        return Err(format!("types: {:?}", raw.diagnostics()));
    }
    let final_types = complete_compilation_unit_types(sources, &inputs, names, &env, &raw)
        .map_err(|error| format!("final types: {error:?}"))?
        .to_owned_receipt();
    let (outcome, special) =
        analyze_final_basic_unit_ownership(sources, &inputs, names, &env, raw, &final_types)
            .map_err(|error| format!("ownership: {error:?}"))?;
    if special.is_some() {
        return Err("ownership: unexpected specialized product".into());
    }
    let (typed, owned) = outcome
        .into_result()
        .map_err(|_| "ownership: not ordinary Basic".to_owned())?;
    if !owned.diagnostics().is_empty() || !owned.deferred().is_empty() {
        return Err(format!(
            "ownership: diagnostics={:?} deferred={:?}",
            owned.diagnostics(),
            owned.deferred()
        ));
    }
    let owned = owned
        .validate()
        .map_err(|_| "ownership: ordinary validation rejected".to_owned())?;
    let view = owned_compilation_unit_view(sources, &inputs, names, &env, &typed, &owned)
        .map_err(|error| format!("ordinary view: {error:?}"))?;
    let typed = view.types();
    let owned = view.ownership();

    let read = exact("stdin.readBytes(4)");
    let propagate = exact("stdin.readBytes(4)?");
    let branch = exact("break");
    let elvis = exact(if direct {
        "stdin.readBytes(4)? ?: break"
    } else {
        "maybe ?: break"
    });
    let call = typed.call(read).expect("actual read call descriptor");
    let propagation = typed
        .result_propagation(propagate)
        .expect("actual postfix Result propagation descriptor");
    assert_eq!(call.result_source(), CallableResultSource::Owned);
    assert_eq!(propagation.operand(), read);
    assert_eq!(call.return_type(), propagation.operand_carrier());
    assert_eq!(
        typed.expression_type(propagate),
        Some(propagation.success_type())
    );
    let signature = typed
        .signatures()
        .declaration(count.id())
        .unwrap()
        .callable()
        .unwrap();
    assert_eq!(propagation.return_carrier(), signature.return_type());
    let payload = typed.expression_type(elvis).expect("Elvis payload type");
    assert_eq!(
        typed.types().get(propagation.success_type()),
        Some(&UnitTypeKind::Nullable(payload))
    );
    assert!(matches!(
        typed.types().get(payload),
        Some(UnitTypeKind::Intrinsic {
            constructor: IntrinsicTypeConstructor::Array,
            arguments
        }) if arguments.len() == 1 && typed.types().get(arguments[0]) == Some(&UnitTypeKind::Builtin(BuiltinType::UByte))
    ));
    assert_eq!(typed.copyability(payload), Copyability::MoveOnly);
    assert_eq!(typed.expression_falls_through(propagate), Some(true));
    assert_eq!(typed.expression_falls_through(branch), Some(false));
    assert_eq!(typed.expression_falls_through(elvis), Some(true));
    println!(
        "derived-read-elvis ordinary validated FE actor={:?}/{scope:?} read={read:?} call={call:?} propagation={propagate:?}/{propagation:?} elvis={elvis:?} payload={payload:?} break={branch:?}",
        count.id()
    );
    // These rows are actual source-qualified FE observations. They are not
    // physical cleanup proof and do not infer any dynamic path was executed.
    println!(
        "derived-read-elvis count drop rows={:?}",
        owned
            .drops()
            .iter()
            .filter(|row| {
                let span = row.value_origin();
                span.source_id() == user
                    && scope.start() <= span.start()
                    && span.end() <= scope.end()
            })
            .collect::<Vec<_>>()
    );

    let ((lowered, routes), visited) =
        route_gate_trace::observe_partial(&[scope, main_span], || {
            observe(|| owned_unit_process_program(&view, main.id().into()))
        });
    println!("derived-read-elvis actual completed={routes:?} visited={visited}");
    let (program, plan) = lowered.map_err(|error| {
        format!(
            "lowering: {:?} span={:?} {error:?}",
            error.kind(),
            error.span()
        )
    })?;
    verify_program(&program).map_err(|error| format!("SSA verifier: {error:?}"))?;
    render_verified_program_with_entry_plan(&program, plan)
        .map_err(|error| format!("LLVM: {error:?}"))?;
    let [function] = program
        .modules
        .iter()
        .flat_map(|module| &module.functions)
        .filter(|function| function.origin == Origin::Source(scope))
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual emitted count function");
    };
    let identity = (function.name.clone(), scope.start(), scope.end());
    let actual: Vec<_> = routes
        .iter()
        .filter_map(|(&route, rows)| rows.contains(&identity).then_some(route))
        .collect();
    assert_eq!(actual.len(), 1, "one actual completed count route");
    println!(
        "derived-read-elvis emitted count={:?}/{scope:?} route={actual:?}",
        function.id()
    );
    Ok(())
}
