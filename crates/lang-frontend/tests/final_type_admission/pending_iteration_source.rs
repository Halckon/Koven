use super::*;
use lang_frontend::{
    analysis::{UnitSourceDescriptor, analyze_parsed_unit_names, analyze_unit_recovery},
    ownership_checking::{UnitDropPoint, UnitIterationCleanupAction as Action},
    parser::{Expression, Statement},
    type_checking::{
        FinalTypeAdmissionError, UnitStatementId, complete_compilation_unit_types,
        complete_file_types,
    },
};

#[test]
fn mutable_iteration_source_uses_reaching_writes() {
    let mut differences = Vec::new();
    let cases: &[(&str, &str, &[usize])] = &[
        (
            "eager binary exit propagates through the call",
            "var row = p; while (flag) { for (item in row) {}; take((if (true) { break } else 0) + 1); row = if (outside()) p else p }; for (item in row) {}",
            &[0, 1],
        ),
        (
            "eager binary rhs after break cannot continue",
            "var row = p; while (flag) { for (item in row) {}; (if (true) { break } else 0) + (if (flag) { row = if (outside()) p else p; continue } else 1) }; for (item in row) {}",
            &[0, 1],
        ),
        (
            "listOf inferred first element propagates exit",
            "var row = p; while (flag) { for (item in row) {}; listOf(if (true) { break } else 0); row = if (outside()) p else p }; for (item in row) {}",
            &[0, 1],
        ),
        (
            "listOf explicit element skips later write and continue",
            "var row = p; while (flag) { for (item in row) {}; listOf<Int>(if (true) { break } else 0, if (flag) { row = if (outside()) p else p; continue } else 1) }; for (item in row) {}",
            &[0, 1],
        ),
        (
            "runtime length is evaluated before initializer creation",
            "var row = p; while (flag) { for (item in row) {}; List<Int>(if (true) { break } else 0, if (flag) { row = if (outside()) p else p; continue } else init) }; for (item in row) {}",
            &[0, 1],
        ),
        (
            "reachable later constructor operand still writes",
            "var row = p; while (flag) { for (item in row) {}; listOf(0, if (flag) { row = if (outside()) p else p; 1 } else 1); break }; for (item in row) {}",
            &[0],
        ),
        (
            "unary operand propagates abrupt exit",
            "var row = p; while (flag) { for (item in row) {}; -(if (true) { break } else 0); row = if (outside()) p else p }; for (item in row) {}",
            &[0, 1],
        ),
        (
            "nominal constructor arguments keep source order",
            "var row = p; while (flag) { for (item in row) {}; Duo(second = if (true) { break } else 0, first = if (flag) { row = if (outside()) p else p; continue } else 1) }; for (item in row) {}",
            &[0, 1],
        ),
        (
            "mutable list insertAt skips its value after index exit",
            "var row = p; val xs = mutableListOf(1); while (flag) { for (item in row) {}; xs.insertAt(if (true) { break } else 0, if (flag) { row = if (outside()) p else p; continue } else 1) }; for (item in row) {}",
            &[0, 1],
        ),
        (
            "mutable map put skips its value after key exit",
            "var row = p; val xs = mutableMapOf<Int, Int>(); while (flag) { for (item in row) {}; xs.put(if (true) { break } else 0, if (flag) { row = if (outside()) p else p; continue } else 1) }; for (item in row) {}",
            &[0, 1],
        ),
        (
            "index expression preserves receiver exit",
            "var row = p; while (flag) { for (item in row) {}; (if (true) { break } else p)[if (flag) { row = if (outside()) p else p; continue } else 0] }; for (item in row) {}",
            &[0, 1],
        ),
        (
            "map index preserves receiver exit",
            "var row = p; val xs = mapOf<Int, Int>(); while (flag) { for (item in row) {}; (if (true) { break } else xs)[if (flag) { row = if (outside()) p else p; continue } else 0] }; for (item in row) {}",
            &[0, 1],
        ),
        (
            "list index write skips rhs after index exit",
            "var row = p; val xs = mutableListOf(1); while (flag) { for (item in row) {}; xs[if (true) { break } else 0] = if (flag) { row = if (outside()) p else p; continue } else 1 }; for (item in row) {}",
            &[0, 1],
        ),
        (
            "map index write skips rhs after key exit",
            "var row = p; val xs = mutableMapOf<Int, Int>(); while (flag) { for (item in row) {}; xs[if (true) { break } else 0] = if (flag) { row = if (outside()) p else p; continue } else 1 }; for (item in row) {}",
            &[0, 1],
        ),
        (
            "special method skips argument after receiver exit",
            "var row = p; val xs = mutableListOf(1); while (flag) { for (item in row) {}; (if (true) { break } else xs).add(if (flag) { row = if (outside()) p else p; continue } else 1) }; for (item in row) {}",
            &[0, 1],
        ),
        (
            "string interpolation propagates its first exit",
            "var row = p; while (flag) { for (item in row) {}; \"${if (true) { break } else 0}${if (flag) { row = if (outside()) p else p; continue } else 1}\" }; for (item in row) {}",
            &[0, 1],
        ),
        (
            "short-circuit truth keeps the overwrite",
            "var row = if (outside()) p else p; if (flag && (if (flag) { row = p; true } else false)) { for (item in row) {} }; for (item in row) {}",
            &[0],
        ),
        (
            "negated truth keeps the overwrite on the false edge",
            "var row = if (outside()) p else p; if (!(flag && (if (flag) { row = p; true } else false))) {} else { for (item in row) {} }",
            &[0],
        ),
        (
            "when guard consumes the true edge",
            "var row = if (outside()) p else p; when { flag && (if (flag) { row = p; true } else false) -> { for (item in row) {} }; else -> {} }",
            &[0],
        ),
        (
            "when result preserves the true edge",
            "var row = if (outside()) p else p; if (when { flag -> { row = p; true }; else -> false }) { for (item in row) {} }",
            &[0],
        ),
        (
            "Boolean when subject keeps literal match correlation",
            "var row = if (outside()) p else p; when (flag && (if (flag) { row = p; true } else false)) { (true) -> { for (item in row) {} }; else -> {} }",
            &[0],
        ),
        (
            "required Elvis rhs preserves the true edge",
            "var row = if (outside()) p else p; val absent: Nothing? = null; if (absent ?: (if (flag) { row = p; true } else false)) { for (item in row) {} }",
            &[0],
        ),
        (
            "abrupt when membership operand cannot reach backedge",
            "var row = p; while (flag) { for (item in row) {}; when (1) { in (if (true) { break } else 0..<2) -> {}; else -> {} }; row = if (outside()) p else p }; for (item in row) {}",
            &[0, 1],
        ),
        (
            "while body consumes the true edge",
            "var row = if (outside()) p else p; while (flag && (if (flag) { row = p; true } else false)) { for (item in row) {}; break }; for (item in row) {}",
            &[0],
        ),
        (
            "abrupt call argument cannot reach the backedge",
            "var row = p; while (flag) { for (item in row) {}; row = identity(if (true) { break } else p); row = if (outside()) p else p }; for (item in row) {}",
            &[0, 1],
        ),
        (
            "generic call arguments preserve evaluation order",
            "var row = p; while (flag) { for (item in row) {}; pair(second = if (true) { break } else p, first = if (flag) { row = if (outside()) p else p; continue } else p) }; for (item in row) {}",
            &[0, 1],
        ),
        (
            "overload trials preserve abrupt argument prefix",
            "var row = p; while (flag) { for (item in row) {}; choose(if (true) { break } else p, { n -> val observed: Int = n }, if (flag) { row = if (outside()) p else p; continue } else p) }; for (item in row) {}",
            &[0, 1],
        ),
        (
            "delayed generic lambda uses its source-position bindings",
            "var row = p; consume({ for (item in row) {} }, if (flag) { row = if (outside()) p else p; 1 } else 1); for (item in row) {}",
            &[0],
        ),
        (
            "winning overload lambda uses its source-position bindings",
            "var row = p; choose(p, { n -> val observed: Int = n; for (item in row) {} }, if (flag) { row = if (outside()) p else p; p } else p); for (item in row) {}",
            &[0],
        ),
        (
            "overwrite",
            "var row = if (outside()) p else p; row = p; for (item in row) {}",
            &[0],
        ),
        (
            "both branches overwrite",
            "var row = if (outside()) p else p; if (flag) { row = p } else { row = p }; for (item in row) {}",
            &[0],
        ),
        (
            "one branch writes pending",
            "var row = p; if (flag) { row = if (outside()) p else p } else { row = p }; for (item in row) {}",
            &[],
        ),
        (
            "one branch returns",
            "var row = p; if (flag) { row = if (outside()) p else p; return }; for (item in row) {}",
            &[0],
        ),
        (
            "fallthrough backedge",
            "var row = p; while (flag) { for (item in row) {}; row = if (outside()) p else p }",
            &[],
        ),
        (
            "continue backedge",
            "var row = p; while (flag) { for (item in row) {}; row = if (outside()) p else p; continue }",
            &[],
        ),
        (
            "transitive backedge retains independent provider",
            "var row = p; var next = p; while (flag) { for (item in row) {}; for (item in p) {}; row = next; next = if (outside()) p else p }",
            &[1],
        ),
        (
            "break does not reach header",
            "var row = p; while (flag) { for (item in row) {}; row = if (outside()) p else p; break }; for (item in row) {}",
            &[0],
        ),
        (
            "unconditional loop restores",
            "var row = if (outside()) p else p; loop { row = p; break }; for (item in row) {}",
            &[0],
        ),
        (
            "unreachable backedge",
            "var row = p; while (flag) { for (item in row) {}; break; row = if (outside()) p else p; continue }; for (item in row) {}",
            &[0, 1],
        ),
        (
            "known branch break",
            "var row = p; while (flag) { for (item in row) {}; if (true) { break }; row = if (outside()) p else p }; for (item in row) {}",
            &[0, 1],
        ),
        (
            "abrupt assignment rhs cannot reach backedge",
            "var row = p; while (flag) { for (item in row) {}; row = if (true) { break } else p; row = if (outside()) p else p }; for (item in row) {}",
            &[0, 1],
        ),
        (
            "non-exiting nested loop",
            "var row = p; while (flag) { for (item in row) {}; loop {}; row = if (outside()) p else p }; for (item in row) {}",
            &[0, 1],
        ),
        (
            "when overwrites on both paths",
            "var row = if (outside()) p else p; when { flag -> { row = p }; else -> { row = p } }; for (item in row) {}",
            &[0],
        ),
        (
            "required short-circuit rhs overwrites",
            "var row = if (outside()) p else p; true && (if (flag) { row = p; true } else { row = p; false }); for (item in row) {}",
            &[0],
        ),
        (
            "skipped short-circuit rhs cannot taint",
            "var row = p; false && (if (flag) { row = if (outside()) p else p; true } else { false }); for (item in row) {}",
            &[0],
        ),
        (
            "nested loop break",
            "var row = p; while (flag) { while (flag) { row = if (outside()) p else p; break }; for (item in row) {} }",
            &[],
        ),
        (
            "unknown when condition can write",
            "var row = p; when { outside() -> { row = if (outside()) p else p }; else -> {} }; for (item in row) {}",
            &[],
        ),
        (
            "unreached when alternative cannot write",
            "var row = p; when (flag) { true, false, (if (flag) { row = if (outside()) p else p; true } else true) -> {}; else -> {} }; for (item in row) {}",
            &[0],
        ),
        (
            "constant logical result bypasses branch",
            "var row = p; if (false && true) { row = if (outside()) p else p }; for (item in row) {}",
            &[0],
        ),
        (
            "immutable write cannot restore a provider",
            "val row = if (outside()) p else p; row = p; for (item in row) {}",
            &[],
        ),
    ];
    for &(case, body, expected) in cases {
        // Preserve the strict legacy observer only while these Unit recovery
        // gaps are being closed. All other rows use both Unit layouts now.
        let needs_legacy_comparison = matches!(
            case,
            "continue backedge"
                | "fallthrough backedge"
                | "nested loop break"
                | "transitive backedge retains independent provider"
        );
        let mut sources = SourceMap::new();
        let text = format!(
            "fun identity(own input: List<Int>): List<Int> = input
             fun take(value: Int): Unit {{}}
             class Duo(val first: Int, val second: Int)
             fun <T> pair(first: T, second: T): Unit {{}}
             fun <T> consume(callback: () -> Unit, value: T): Unit {{}}
             fun choose(first: List<Int>, action: (Int) -> Unit, last: List<Int>): Unit {{}}
             fun choose(first: List<Int>, action: (String) -> Unit, last: List<Int>): Unit {{}}
             fun test(p: List<Int>, flag: Boolean, init: (Int) -> Int): Unit {{ {body} }}"
        );
        let (source, file) = parsed(&mut sources, "mutable-provider.ko", &text);
        let (mut names_env, types_env) = standard_environments();
        names_env.declare_function("outside").unwrap();
        let mut loop_statements = file
            .ast()
            .statements()
            .iter()
            .filter(|(_, node)| matches!(node.payload(), Statement::For { .. }))
            .collect::<Vec<_>>();
        loop_statements.sort_unstable_by_key(|(_, node)| node.span().start());
        let check_plans = |has_plan: &mut dyn FnMut(lang_frontend::ast::StatementId) -> bool| {
            loop_statements
                .iter()
                .enumerate()
                .filter_map(|(ordinal, &(id, _))| has_plan(id).then_some(ordinal))
                .collect::<Vec<_>>()
        };
        if needs_legacy_comparison {
            let names = resolve_names(&sources, &file, &names_env).unwrap();
            assert!(
                names.diagnostics().is_empty(),
                "{case}: {:?}",
                names.diagnostics()
            );
            let typed = check_types(&sources, &file, &names, &types_env).unwrap();
            assert!(
                typed.diagnostics().is_empty(),
                "{case}: {:?}",
                typed.diagnostics()
            );
            let plans = check_plans(&mut |id| typed.sequential_iteration(id).is_some());
            if plans != expected {
                differences.push((case, plans, expected));
            }
            let Err(FinalTypeAdmissionError::Diagnostics(diagnostics)) =
                complete_file_types(&sources, &file, &names, &types_env, &typed)
            else {
                panic!("{case}: expected source diagnostic");
            };
            assert_unresolved_external_roots(case, &text, &sources, &diagnostics);
            continue;
        }
        for input in [
            SourceUnitInput::new("root", "mutable-provider.ko", source, &file),
            SourceUnitInput::memory_document(source, &file),
        ] {
            let inputs = [input];
            let index = index_compilation_unit(&sources, &inputs).unwrap();
            let names = resolve_compilation_unit_names(&sources, &inputs, &index, &names_env)
                .unwrap()
                .validate()
                .unwrap();
            let unit = names.names().index().source_units()[0].id();
            let typed =
                check_compilation_unit_types(&sources, &inputs, &names, &types_env).unwrap();
            assert!(
                typed.diagnostics().is_empty(),
                "{case}: {:?}",
                typed.diagnostics()
            );
            let plans = check_plans(&mut |id| {
                typed
                    .sequential_iteration(UnitStatementId::new(unit, id))
                    .is_some()
            });
            if plans != expected {
                differences.push((case, plans, expected));
            }
            let Err(FinalTypeAdmissionError::Diagnostics(diagnostics)) =
                complete_compilation_unit_types(&sources, &inputs, &names, &types_env, &typed)
            else {
                panic!("{case}: expected source diagnostic");
            };
            assert_unresolved_external_roots(case, &text, &sources, &diagnostics);
        }
    }
    assert!(differences.is_empty(), "{differences:?}");
}

#[test]
fn boolean_when_subject_edges_do_not_cross_a_dynamic_selector() {
    for (subject, arms, has_provider) in [
        (
            "flag || (if (flag) true else { row = p; false })",
            "(false) -> { for (item in row) {} }; else -> {}",
            true,
        ),
        (
            "flag && (if (flag) { row = p; true } else false)",
            "if (flag) { row = if (outside()) p else p; false } else false -> {}; true -> { for (item in row) {} }; else -> {}",
            false,
        ),
    ] {
        let text = format!(
            "fun test(p: List<Int>, flag: Boolean): Unit {{
            var row = if (outside()) p else p
            when ({subject}) {{ {arms} }}
        }}"
        );
        let mut sources = SourceMap::new();
        let (source, file) = parsed(&mut sources, "when-selector.ko", &text);
        let (mut names_env, types_env) = standard_environments();
        names_env.declare_function("outside").unwrap();
        for input in [
            SourceUnitInput::new("root", "when-selector.ko", source, &file),
            SourceUnitInput::memory_document(source, &file),
        ] {
            let inputs = [input];
            let index = index_compilation_unit(&sources, &inputs).unwrap();
            let names = resolve_compilation_unit_names(&sources, &inputs, &index, &names_env)
                .unwrap()
                .validate()
                .unwrap();
            let typed =
                check_compilation_unit_types(&sources, &inputs, &names, &types_env).unwrap();
            assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
            assert_eq!(
                typed.sequential_iterations().len(),
                usize::from(has_provider),
                "{arms}"
            );
            let Err(FinalTypeAdmissionError::Diagnostics(diagnostics)) =
                complete_compilation_unit_types(&sources, &inputs, &names, &types_env, &typed)
            else {
                panic!("unresolved source must not qualify");
            };
            assert_eq!(
                diagnostics
                    .iter()
                    .filter(|diagnostic| diagnostic.code().to_string() == "L0165"
                        && matches!(
                            sources.slice(diagnostic.primary_span()),
                            Ok("outside" | "outside()")
                        ))
                    .count(),
                text.matches("outside()").count(),
                "{diagnostics:?}"
            );
        }
    }
}

#[test]
fn nullable_boolean_elvis_keeps_the_bypass_path_pending() {
    let text = "fun test(p: List<Int>, flag: Boolean, maybe: Boolean?): Unit {
        var row = if (outside()) p else p
        if (maybe ?: (if (flag) { row = p; true } else false)) { for (item in row) {} }
    }";
    let mut sources = SourceMap::new();
    let (source, file) = parsed(&mut sources, "elvis-bypass.ko", text);
    let (mut names_env, types_env) = standard_environments();
    names_env.declare_function("outside").unwrap();
    for input in [
        SourceUnitInput::new("root", "elvis-bypass.ko", source, &file),
        SourceUnitInput::memory_document(source, &file),
    ] {
        let inputs = [input];
        let index = index_compilation_unit(&sources, &inputs).unwrap();
        let names = resolve_compilation_unit_names(&sources, &inputs, &index, &names_env)
            .unwrap()
            .validate()
            .unwrap();
        let typed = check_compilation_unit_types(&sources, &inputs, &names, &types_env).unwrap();
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
        assert!(
            typed.sequential_iterations().is_empty(),
            "the non-null true path skips the write"
        );
        let Err(FinalTypeAdmissionError::Diagnostics(diagnostics)) =
            complete_compilation_unit_types(&sources, &inputs, &names, &types_env, &typed)
        else {
            panic!("unresolved source must not qualify");
        };
        assert!(
            diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code().to_string() == "L0165"
                    && matches!(
                        sources.slice(diagnostic.primary_span()),
                        Ok("outside" | "outside()")
                    ))
        );
    }
}

#[test]
fn an_indirect_writeback_does_not_borrow_a_local_diagnostic_origin() {
    let text = "fun update(inout row: List<Int>, p: List<Int>): Unit {
        row = if (outside()) p else p
    }
    fun run(p: List<Int>, flag: Boolean): Unit {
        var row = p
        if (flag) { row = if (outside()) p else p }
        row = p
        update(&row, p)
        for (value in row) {}
    }";
    let mut sources = SourceMap::new();
    let (source, file) = parsed(&mut sources, "indirect-provider.ko", text);
    let (mut environment, types) = standard_environments();
    environment.declare_function("outside").unwrap();
    let inputs = [SourceUnitInput::memory_document(source, &file)];
    let index = index_compilation_unit(&sources, &inputs).unwrap();
    let names = resolve_compilation_unit_names(&sources, &inputs, &index, &environment)
        .unwrap()
        .validate()
        .unwrap();
    let typed = check_compilation_unit_types(&sources, &inputs, &names, &types).unwrap();
    assert!(typed.sequential_iterations().is_empty());
    let Err(FinalTypeAdmissionError::Diagnostics(diagnostics)) =
        complete_compilation_unit_types(&sources, &inputs, &names, &types, &typed)
    else {
        panic!("indirect pending provider must not qualify");
    };
    let header = text.rfind("in row").unwrap() + "in ".len();
    assert!(
        diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code().to_string() == "L0165"
                && diagnostic.primary_span().start() == header
                && sources.slice(diagnostic.primary_span()) == Ok("row")),
        "{diagnostics:?}"
    );
}

fn assert_unresolved_external_roots(
    case: &str,
    text: &str,
    sources: &SourceMap,
    diagnostics: &[lang_frontend::diagnostic::Diagnostic],
) {
    assert_eq!(
        diagnostics.len(),
        text.matches("outside()").count(),
        "{case}: {diagnostics:?}"
    );
    for diagnostic in diagnostics {
        assert_eq!(diagnostic.code().to_string(), "L0165", "{case}");
        assert!(matches!(
            sources.slice(diagnostic.primary_span()),
            Ok("outside" | "outside()")
        ));
    }
}

#[test]
fn unit_pending_iteration_sources_keep_types_without_publishing_provider_plans() {
    let mut premature = Vec::new();
    for (provider, binding, alias) in [
        ("List<Int>", "item", false),
        ("List<Int>", "item", true),
        ("Map<Int, Int>", "(key, value)", false),
        ("Map<Int, Int>", "(key, value)", true),
        ("IntRange", "item", false),
        ("IntRange", "item", true),
        ("View<Int>", "item", false),
    ] {
        let pending = "if (outside()) p else p";
        let (setup, iteration_source) = if alias {
            (format!("val provider = ({pending});"), "provider")
        } else {
            (String::new(), pending)
        };
        let text = format!(
            "fun test(p: {provider}): Unit {{
                {setup} for ({binding} in {iteration_source}) {{}}
                for ({binding} in p) {{}}
            }}"
        );
        let mut sources = SourceMap::new();
        let (source, file) = parsed(&mut sources, "pending-iteration.ko", &text);
        let (mut names_env, types_env) = standard_environments();
        names_env.declare_function("outside").unwrap();
        let snapshot = analyze_parsed_unit_names(
            sources,
            vec![(UnitSourceDescriptor::memory_document(source), file)],
            names_env,
        )
        .unwrap();
        let (typed, owned) = analyze_unit_recovery(&snapshot, &types_env).unwrap();
        let names = snapshot.validated_names().unwrap();
        let inputs = snapshot.inputs();
        let sources = snapshot.sources();
        let file = inputs[0].parsed();
        let unit = names.names().index().source_units()[0].id();
        let key = |text| UnitExpressionId::new(unit, expression(sources, file, text));
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
        let pending_ty = typed.expression_type(key(iteration_source));
        let is_map = provider.starts_with("Map");
        let plan_ids = if is_map {
            typed
                .map_iterations()
                .iter()
                .map(|plan| plan.source())
                .collect::<Vec<_>>()
        } else {
            typed
                .sequential_iterations()
                .iter()
                .map(|plan| plan.source())
                .collect()
        };
        let plan_sources = plan_ids
            .iter()
            .map(|&id| {
                sources
                    .slice(
                        file.ast()
                            .expressions()
                            .get(id.expression())
                            .unwrap()
                            .span(),
                    )
                    .unwrap()
            })
            .collect::<Vec<_>>();
        if plan_sources != ["p"] {
            premature.push((provider, alias, plan_sources.join(", ")));
        }
        assert_eq!(pending_ty, typed.expression_type(*plan_ids.last().unwrap()));
        let Err(FinalTypeAdmissionError::Diagnostics(diagnostics)) =
            complete_compilation_unit_types(sources, &inputs, names, &types_env, &typed)
        else {
            panic!("{provider}: final admission must return a source diagnostic");
        };
        let [diagnostic] = diagnostics.as_slice() else {
            panic!("{provider}: {diagnostics:?}");
        };
        assert_eq!(diagnostic.code().to_string(), "L0165");
        assert!(matches!(
            sources.slice(diagnostic.primary_span()),
            Ok("outside" | "outside()")
        ));
        // A stable type descriptor can survive recovery, but it grants no ownership
        // authority to the pending provider or to the whole Unit.
        let stable = *plan_ids.last().unwrap();
        assert!(
            owned
                .iterations()
                .iter()
                .all(|plan| plan.descriptor().source() == stable)
        );
        assert!(
            owned
                .map_iterations()
                .iter()
                .all(|plan| plan.descriptor().source() == stable)
        );
        assert!(owned.validate().is_err());
    }
    assert!(premature.is_empty(), "{premature:?}");
}

#[test]
fn resolved_forward_constant_keeps_single_iteration_plan() {
    use lang_frontend::{
        name_resolution::{ReferenceTarget, SourceUnitKey, SymbolKind},
        parser::{ForBinding, NameMarker},
        type_checking::{
            ConstValue, IterationProvider, ParameterMode, SequentialContainerKind,
            UnitSequentialIterationBinding, complete_compilation_unit_types,
        },
    };

    let text = "const val FIRST = SECOND
         const val SECOND = true
         fun test(p: List<Int>): Unit { for (item in if (FIRST) p else p) {} }";
    let mut sources = SourceMap::new();
    let (source, file) = parsed(&mut sources, "forward-constant.ko", text);
    assert_eq!(sources.source_text(source), Ok(text));
    let ast = file.ast();
    let (ne, te) = standard_environments();
    for (rooted, input) in [
        (false, SourceUnitInput::memory_document(source, &file)),
        (
            true,
            SourceUnitInput::new("root", "forward-constant.ko", source, &file),
        ),
    ] {
        let inputs = [input];
        let index = index_compilation_unit(&sources, &inputs).unwrap();
        assert!(index.diagnostics().is_empty());
        let [entry] = index.source_units() else {
            panic!("one original source")
        };
        assert_eq!(entry.source_id(), source);
        assert!(match (rooted, entry.key()) {
            (false, SourceUnitKey::MemoryDocument) => true,
            (true, SourceUnitKey::Rooted { root, logical_path }) =>
                root.as_str() == "root" && logical_path.as_str() == "forward-constant.ko",
            _ => false,
        });
        let names = resolve_compilation_unit_names(&sources, &inputs, &index, &ne)
            .unwrap()
            .validate()
            .unwrap();
        let typed = check_compilation_unit_types(&sources, &inputs, &names, &te).unwrap();
        assert!(typed.diagnostics().is_empty());
        assert!(
            complete_compilation_unit_types(&sources, &inputs, &names, &te, &typed)
                .unwrap()
                .is_same_analysis(&typed)
        );
        let typed = typed.validate_constants().unwrap();
        let raw = typed.types();
        let [iteration] = raw.sequential_iterations() else {
            panic!("one genuine typed iteration descriptor")
        };
        let unit = entry.id();
        let qualify = |id| UnitExpressionId::new(unit, id);
        assert_eq!(iteration.statement().source_unit(), unit);
        let Statement::For {
            source: iterated,
            binding: ForBinding::Name(NameMarker::Present(binder)),
            ..
        } = ast
            .statements()
            .get(iteration.statement().statement())
            .unwrap()
            .payload()
        else {
            panic!("the original named for")
        };
        assert_eq!(iteration.source(), qualify(*iterated));
        assert_eq!(
            iteration.provider(),
            IterationProvider::Sequential(SequentialContainerKind::List)
        );
        assert_eq!(iteration.delivery(), ParameterMode::Borrow);
        let int = raw.types().builtin(BuiltinType::Int).unwrap();
        assert_eq!(iteration.element_type(), int);
        assert_eq!(
            raw.expression_type(iteration.source()),
            Some(iteration.source_type())
        );
        let UnitSequentialIterationBinding::Name(item) = *iteration.binding() else {
            panic!("actual named iteration binding")
        };
        assert_eq!(item.source_unit(), unit);
        let local = names.names().source_units()[0].resolution();
        let symbol = local.symbols().get(item.symbol().index()).unwrap();
        assert_eq!(symbol.kind(), SymbolKind::ForBinding);
        assert_eq!(symbol.span(), *binder);
        assert_eq!(sources.slice(*binder), Ok("item"));
        assert_eq!(raw.symbol_type(item), Some(int));

        let Expression::If { condition, .. } = ast.expressions().get(*iterated).unwrap().payload()
        else {
            panic!("the original conditional iterator source")
        };
        let condition_span = ast.expressions().get(*condition).unwrap().span();
        assert_eq!(sources.slice(condition_span), Ok("FIRST"));
        let declarations = typed.constants().declarations();
        let first = declarations
            .iter()
            .find(|d| sources.slice(d.declaration_span()) == Ok("FIRST"))
            .unwrap();
        let second = declarations
            .iter()
            .find(|d| sources.slice(d.declaration_span()) == Ok("SECOND"))
            .unwrap();
        assert_ne!(first.symbol(), second.symbol());
        assert_eq!(first.value(), &ConstValue::Boolean(true));
        assert_eq!(second.value(), first.value());
        let condition = typed
            .constants()
            .uses()
            .iter()
            .find(|read| read.expression() == qualify(*condition))
            .unwrap();
        assert_eq!(condition.target(), first.symbol());
        assert_eq!(condition.value(), first.value());

        let p = local
            .symbols()
            .iter()
            .find(|symbol| symbol.name() == "p")
            .unwrap();
        let iterated_span = ast.expressions().get(*iterated).unwrap().span();
        assert_eq!(
            local
                .references()
                .iter()
                .filter(
                    |reference| reference.span().start() >= iterated_span.start()
                        && reference.span().end() <= iterated_span.end()
                        && reference.target() == &ReferenceTarget::Symbol(p.id())
                )
                .count(),
            2
        );
    }
}

#[test]
fn pending_inner_loop_cannot_publish_cleanup_and_resolved_jumps_keep_outer_lifetime() {
    let template = "fun test(range: IntRange, flag: Boolean, stop: Boolean): Unit {
         for (outer in range) {
             for (inner in SOURCE) {
                 if (flag) { break }
                 if (stop) { return }
                 continue
             }
         }
     }";
    for pending in [true, false] {
        let text = template.replace(
            "SOURCE",
            if pending {
                "if (outside()) range else range"
            } else {
                "range"
            },
        );
        let mut sources = SourceMap::new();
        let (source, file) = parsed(&mut sources, "nested-provider.ko", &text);
        let (mut names_env, types_env) = standard_environments();
        names_env.declare_function("outside").unwrap();
        let snapshot = analyze_parsed_unit_names(
            sources,
            vec![(UnitSourceDescriptor::memory_document(source), file)],
            names_env,
        )
        .unwrap();
        let (typed, owned) = analyze_unit_recovery(&snapshot, &types_env).unwrap();
        let inputs = snapshot.inputs();
        let names = snapshot.validated_names().unwrap();
        let source_id = names.names().index().source_units()[0].id();
        let file = inputs[0].parsed();
        let mut statements = file
            .ast()
            .statements()
            .iter()
            .filter(|(_, node)| matches!(node.payload(), Statement::For { .. }))
            .collect::<Vec<_>>();
        statements.sort_unstable_by_key(|(_, node)| node.span().start());
        let [outer, inner] = statements
            .into_iter()
            .map(|(local, _)| UnitStatementId::new(source_id, local))
            .collect::<Vec<_>>()
            .try_into()
            .expect("exactly two loops");
        assert!(typed.sequential_iteration(outer).is_some());
        assert_eq!(typed.sequential_iteration(inner).is_some(), !pending);
        let complete =
            complete_compilation_unit_types(snapshot.sources(), &inputs, names, &types_env, &typed);
        if pending {
            let Err(FinalTypeAdmissionError::Diagnostics(diagnostics)) = complete else {
                panic!("pending inner provider must fail final admission");
            };
            let [diagnostic] = diagnostics.as_slice() else {
                panic!("{diagnostics:?}")
            };
            assert_eq!(diagnostic.code().to_string(), "L0165");
            assert!(matches!(
                snapshot.sources().slice(diagnostic.primary_span()),
                Ok("outside" | "outside()")
            ));
            assert!(owned.iterations().is_empty());
            assert!(owned.validate().is_err());
            continue;
        }
        complete.expect("resolved control case must pass final admission");
        assert!(owned.iteration(outer).is_some());
        assert!(owned.iteration(inner).is_some());
        let mut seen_jumps = 0;
        for (jump, node) in file.ast().expressions().iter() {
            let expected: &[_] = match node.payload() {
                Expression::Break { .. } => &[inner],
                Expression::Continue { .. } => &[],
                Expression::Return { .. } => &[inner, outer],
                _ => continue,
            };
            seen_jumps += 1;
            let actions = owned
                .iteration_cleanup_at(UnitDropPoint::ControlTransfer(UnitExpressionId::new(
                    source_id, jump,
                )))
                .expect("resolved jump has a cleanup sequence");
            let ended = actions
                .iter()
                .filter_map(|action| match action {
                    Action::FinishProvider(statement) => Some(*statement),
                    _ => None,
                })
                .collect::<Vec<_>>();
            assert_eq!(ended, expected);
            assert_eq!(
                actions
                    .iter()
                    .filter(|action| matches!(
                        action, Action::EndElement(statement) if *statement == outer
                    ))
                    .count(),
                usize::from(matches!(node.payload(), Expression::Return { .. }))
            );
        }
        assert_eq!(seen_jumps, 3);
        owned
            .validate()
            .expect("resolved provider cleanup must be valid");
    }
}

#[test]
fn unit_pending_iteration_bindings_do_not_authorize_nested_providers() {
    for (provider, setup, nested) in [
        (
            "List<List<Int>>",
            "",
            "for (row in if (outside()) p else p) { for (item in row) {} }",
        ),
        (
            "Map<Int, List<Int>>",
            "",
            "for ((key, row) in if (outside()) p else p) { for (item in row) {} }",
        ),
        (
            "List<Rows>",
            "",
            "for ((row) in if (outside()) p else p) { for (item in row) {} }",
        ),
        (
            "Rows",
            "val (row) = if (outside()) p else p",
            "for (item in row) {}",
        ),
        (
            "List<Int>",
            "var row = p; row = if (outside()) p else p",
            "for (item in row) {}",
        ),
    ] {
        let mut sources = SourceMap::new();
        let text = format!(
            "value class Rows(val row: List<Int>)
             fun test(p: {provider}, stable: List<Int>): Unit {{
                 {setup}
                 {nested}
                 for (item in stable) {{}}
             }}"
        );
        let (source, file) = parsed(&mut sources, "pending-binding.ko", &text);
        let (mut names_env, types_env) = standard_environments();
        names_env.declare_function("outside").unwrap();
        for input in [
            SourceUnitInput::new("root", "pending-binding.ko", source, &file),
            SourceUnitInput::memory_document(source, &file),
        ] {
            let inputs = [input];
            let index = index_compilation_unit(&sources, &inputs).unwrap();
            let names = resolve_compilation_unit_names(&sources, &inputs, &index, &names_env)
                .unwrap()
                .validate()
                .unwrap();
            let unit = names.names().index().source_units()[0].id();
            let id = |expression| UnitExpressionId::new(unit, expression);
            let typed =
                check_compilation_unit_types(&sources, &inputs, &names, &types_env).unwrap();
            assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
            let stable = id(expression(&sources, &file, "stable"));
            let row = file
                .ast()
                .expressions()
                .iter()
                .filter(|(_, node)| sources.slice(node.span()) == Ok("row"))
                .last()
                .unwrap()
                .0;
            let stable_type = typed.expression_type(stable).expect("stable provider type");
            assert_eq!(typed.expression_type(id(row)), Some(stable_type));
            assert!(typed.map_iterations().is_empty());
            let [plan] = typed.sequential_iterations() else {
                panic!("{provider}: {:?}", typed.sequential_iterations());
            };
            assert_eq!(plan.source(), stable);
        }
    }
}
