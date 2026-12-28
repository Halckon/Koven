//! Existing legal variants are not permission to widen this exact anchor.
//! Their independent normal paths may succeed or refuse; inspect the
//! actual new gate only, not an assumed Compatibility route.
use super::*;
#[test]
fn v1_1499_lines_provider_adjacent_shapes_do_not_acquire_anchor() {
    let raw = CASES[0].raw;
    let suffix = raw.replace("    return \"\"", "    println(\"extra\")\n    return \"\"");
    let nested = raw
        .replace(
            "    for (row in note.lines()) {",
            "    if (true) {\n    for (row in note.lines()) {",
        )
        .replace("    return \"\"", "    }\n    return \"\"");
    let other = raw
        .replace(
            "fun pick(note: String)",
            "fun getLines(note: String): Array<String> = note.lines()\nfun pick(note: String)",
        )
        .replace("for (row in note.lines())", "for (row in getLines(note))");
    let extra_owner = raw
        .replace(
            "        if (!raw.startsWith",
            "        val spare = raw.clone()\n        if (!raw.startsWith",
        )
        .replace("return raw", "return spare");
    for (label, raw, provider_text) in [
        ("suffix", suffix, "note.lines()"),
        ("nested", nested, "note.lines()"),
        ("other-provider", other, "getLines(note)"),
        ("other-owner", extra_owner, "note.lines()"),
    ] {
        let package = format!("package app\n{raw}");
        for (root, path, text) in [
            ("single", "main.ko", raw.as_str()),
            ("src", "app/Main.ko", package.as_str()),
        ] {
            let mut sources = SourceMap::new();
            let source = sources.add_source(path, text).unwrap();
            let mut descriptors = vec![UnitSourceDescriptor::new(root, path, source)];
            let (mut names, mut env) = standard_environments();
            register_standard(&mut sources, &mut descriptors, &mut names, &mut env);
            let snapshot = analyze_unit_names(sources, descriptors, names).unwrap();
            let names = snapshot.validated_names().expect("actual legal names");
            let sources = snapshot.sources();
            let inputs = snapshot.inputs();
            let [input] = inputs
                .iter()
                .filter(|r| r.source_id() == source)
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual adjacent source")
            };
            let ast = input.parsed().ast();
            let raw = check_compilation_unit_types(sources, &inputs, names, &env).unwrap();
            assert!(
                raw.diagnostics().is_empty(),
                "{label} {root}: {:?}",
                raw.diagnostics()
            );
            complete_compilation_unit_types(sources, &inputs, names, &env, &raw).unwrap();
            let (typed, owned) = analyze_basic_unit_ownership(sources, &inputs, names, &env, raw)
                .unwrap()
                .into_result()
                .expect("actual ordinary ownership");
            if !owned.diagnostics().is_empty() || !owned.deferred().is_empty() {
                println!(
                    "{label} {root} earlier actual FE refusal diagnostics={:?} deferred={:?}, no anchor reached",
                    owned.diagnostics(),
                    owned.deferred()
                );
                continue;
            }
            let owned = owned.validate().expect("actual ordinary ownership");
            let view =
                owned_compilation_unit_view(sources, &inputs, names, &env, &typed, &owned).unwrap();
            let names = names.names();
            let actors = ["pick", "main"].map(|name| {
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
                    panic!("one actual adjacent actor")
                };
                (row, ast.items().get(row.root()).unwrap().span())
            });
            let (_, scope) = actors[0];
            let (main, _) = actors[1];
            let [provider] = ast
                .expressions()
                .iter()
                .filter_map(|(_, node)| {
                    let at = node.span();
                    (at.source_id() == source
                        && at.start() >= scope.start()
                        && at.end() <= scope.end()
                        && sources.slice(at) == Ok(provider_text))
                    .then_some(at)
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one exact adjacent provider")
            };
            let ((lowered, gate), visited) = route_gate_trace::observe_partial(&[scope], || {
                let result = owned_unit_process_program(&view, main.id().into());
                let gate = route_gate_trace::observed_factory_stage(
                    scope,
                    provider,
                    "lines-explicit-return-anchor",
                );
                (result, gate)
            });
            println!(
                "adjacent {label} {root} actual gate={gate:?} visited={visited} lowered={:?}",
                lowered.as_ref().map(|(_, plan)| plan.function())
            );
            assert!(
                !gate.contains(&true),
                "adjacent shape acquired narrow source-specific anchor"
            );
            if let Ok((program, plan)) = lowered {
                verify_program(&program).expect("other accepted family must verify");
                render_verified_program_with_entry_plan(&program, plan)
                    .expect("other accepted family must render");
            }
        }
    }
}
