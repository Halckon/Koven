//! Exact CF-X02 actual production loader, independent typed source and host authority.
use super::*;
use crate::{
    project::ProjectMode,
    project_build::{GuardedUserQuad, prepare_test_project_unit},
};

fn fixture_literal(name: &str) -> String {
    let fixture = include_str!("../../../../tests/project_cli/complementary_resource_project.rs");
    let marker = format!("const {name}: &str = \"");
    fixture
        .split_once(marker.as_str())
        .unwrap()
        .1
        .split_once("\";")
        .unwrap()
        .0
        .replace("\\\"", "\"")
        .replace("\\n", "\n")
}

#[test]
fn third_guarded_sibling_host_accepts_only_exact_four_production_sources() {
    let addition = fixture_literal("THIRD_ROOT");
    let outer = format!("{OUTER}{}", fixture_literal("THIRD_FALSE"));
    let anchor = "    val second = Guard(\"second\")\n";
    let base = guarded_caller();
    assert_eq!(base.matches(anchor).count(), 1);
    assert_eq!(base.matches(OUTER).count(), 1);
    let caller = base
        .replacen(anchor, &format!("{anchor}{addition}"), 1)
        .replacen(OUTER, &outer, 1);
    let third = fixture_literal("THIRD_SINK");
    let directory = TemporaryDirectory::create().unwrap();
    let root = directory.path();
    fs::create_dir(root.join("src")).unwrap();
    let files = [
        ("Main.ko", caller.as_str()),
        ("SinkFirst.ko", FIRST),
        ("SinkSecond.ko", SECOND),
        ("SinkThird.ko", third.as_str()),
    ];
    for (file, text) in files {
        fs::write(root.join("src").join(file), text).unwrap();
    }
    let manifest = root.join("project.toml");
    fs::write(
        &manifest,
        "schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\nname = \"cf-guarded-third\"\nsource-roots = [\"src\"]\n",
    ).unwrap();
    let prepared = prepare_project_unit(&manifest, &[], false).unwrap();
    let snapshot = &prepared.snapshot;
    let sources = snapshot.sources();
    let inputs = snapshot.inputs();
    let names = snapshot.validated_names().unwrap();
    let index = names.names().index();
    let project = prepared.resource_sources.as_ref().expect("dedicated quad");
    let host = project
        .guarded_user_quad
        .expect("actual production source quad");
    assert_eq!(prepared.root_sources.len(), 4);
    assert!(
        project.users.is_empty()
            && project.standard.is_empty()
            && project.user_pair.is_none()
            && project.complementary_user_triple.is_none()
            && project.production_loop_roots.is_none()
            && project.builtin_result.is_none()
    );
    let source_of = |(file, text): (&str, &str)| {
        let path = format!("src/{file}");
        let [id] = prepared
            .root_sources
            .iter()
            .copied()
            .filter(|&id| {
                sources.source_name(id) == Ok(path.as_str()) && sources.source_text(id) == Ok(text)
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("exact actual registered source {path}")
        };
        let [input] = inputs
            .iter()
            .filter(|row| row.source_id() == id)
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual input")
        };
        assert_eq!(input.root_identity(), Some("src"));
        assert_eq!(input.logical_path(), Some(file));
        id
    };
    let [body, first, second, third_source] = files.map(source_of);
    let unit = index
        .source_units()
        .iter()
        .find(|row| row.source_id() == body)
        .unwrap()
        .id();
    let caller_file = inputs
        .iter()
        .find(|row| row.source_id() == body)
        .unwrap()
        .parsed();
    let ast = caller_file.ast();
    let declaration = index
        .declarations()
        .iter()
        .find(|row| {
            row.source_unit() == unit && row.name() == "work" && row.kind() == SymbolKind::Function
        })
        .unwrap();
    let worker = ast.items().get(declaration.root()).unwrap().span();
    let exact = |text: &str| {
        let [id] = ast
            .expressions()
            .iter()
            .filter_map(|(id, row)| {
                let span = row.span();
                (span.source_id() == body
                    && span.start() >= worker.start()
                    && span.end() <= worker.end()
                    && sources.slice(span) == Ok(text))
                .then_some(id)
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual expression {text}")
        };
        UnitExpressionId::new(unit, id)
    };
    // Resolve the declarations through this actual checked Project rather
    // than inferring sink identity from file labels or same-type signatures.
    let raw = check_compilation_unit_types(sources, &inputs, names, &prepared.types).unwrap();
    let final_types =
        complete_compilation_unit_types(sources, &inputs, names, &prepared.types, &raw)
            .unwrap()
            .to_owned_receipt();
    let (outcome, _) = analyze_final_basic_unit_ownership(
        sources,
        &inputs,
        names,
        &prepared.types,
        raw,
        &final_types,
    )
    .unwrap();
    let (typed, owned) = outcome.into_result().unwrap();
    assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
    for control in [exact(INNER), exact(&outer)] {
        assert_eq!(
            owned
                .deferred()
                .iter()
                .filter(|row| {
                    row.expression() == control
                        && row.reason() == OwnershipDeferredReason::ResourceLifetime
                })
                .count(),
            1
        );
    }
    let view =
        prepared_resource_refine_view(sources, &inputs, names, &prepared.types, &typed, &owned)
            .unwrap()
            .expect("actual validated third-column receipt");
    assert!(ResourceIntake::Project(project).allows(&view));
    assert!(!ResourceIntake::Project(project).allows_partial_display_retry());
    assert!(!ResourceIntake::Disabled.allows(&view));
    assert!(!ResourceIntake::Single(body).allows(&view));
    let sinks = ["sinkFirst(first)", "sinkSecond(second)", "sinkThird(third)"].map(|text| {
        let call = typed.types().call(exact(text)).unwrap();
        let UnitCallTarget::Declaration(target) = call.target() else {
            panic!("actual unique typed direct sink");
        };
        let decl = index.declarations().get(target.index()).unwrap();
        assert_eq!(decl.id(), target);
        let source = index
            .source_units()
            .get(decl.source_unit().index())
            .unwrap();
        assert_eq!(source.id(), decl.source_unit());
        source.source_id()
    });
    assert_eq!(sinks, [first, second, third_source]);
    assert!(host.contains_resolved_sources(body, sinks));
    let standard = inputs
        .iter()
        .find(|row| !prepared.root_sources.contains(&row.source_id()))
        .expect("actual embedded standard source")
        .source_id();
    assert!(!host.contains_resolved_sources(body, [first, first, third_source]));
    assert!(!host.contains_resolved_sources(body, [first, body, third_source]));
    assert!(!host.contains_resolved_sources(body, [first, second, standard]));
    assert!(!host.contains_resolved_sources(standard, sinks));
    assert!(
        GuardedUserQuad::from_user_registry(
            ProjectMode::Production,
            true,
            4,
            &prepared.root_sources,
        )
        .is_none(),
        "dependency role withheld even with four roots"
    );
    assert!(
        GuardedUserQuad::from_user_registry(
            ProjectMode::Production,
            false,
            4,
            &[body, first, first, third_source],
        )
        .is_none(),
        "duplicate physical root withheld"
    );
    #[cfg(feature = "project-route-observation-test-support")]
    {
        crate::project_route_observation::assert_guarded_quad_registry_controls(
            snapshot,
            names,
            &prepared.root_sources,
            body,
            standard,
            [&caller, FIRST, SECOND, &third],
        );
        verify_actual_project_route(&manifest, &caller, &third, worker);
    }
    let test = prepare_test_project_unit(&manifest).unwrap();
    assert_eq!(test.root_sources.len(), 4);
    assert!(
        test.resource_sources
            .as_ref()
            .is_none_or(|p| p.guarded_user_quad.is_none()),
        "test mode is not production authority"
    );

    fs::write(root.join("src/Extra.ko"), "fun extra(): Unit {}\n").unwrap();
    let extra = prepare_project_unit(&manifest, &[], false).unwrap();
    assert_eq!(extra.root_sources.len(), 5);
    assert!(
        extra
            .resource_sources
            .as_ref()
            .is_none_or(|p| p.guarded_user_quad.is_none()),
        "fifth unrelated source withheld"
    );
}

#[cfg(feature = "project-route-observation-test-support")]
fn verify_actual_project_route(
    manifest: &std::path::Path,
    caller: &str,
    third: &str,
    worker: lang_frontend::source::Span,
) {
    use crate::{
        MessageFormat,
        project_route_observation::{ProjectAdmission, observe_guarded_quad_build},
    };
    use lang_codegen::project_route_observation::{IncomingRole, ProjectRoute, ProjectSourceRole};
    let executable = manifest.parent().unwrap().join("actual-cf-third");
    let args = [
        "--project".into(),
        manifest.as_os_str().to_owned(),
        "--entry".into(),
        "main".into(),
        "-o".into(),
        executable.as_os_str().to_owned(),
    ];
    let (output, receipt) =
        observe_guarded_quad_build(&args, MessageFormat::Human, [caller, FIRST, SECOND, third]);
    assert_eq!(output.status, 0, "{:?}", output.stderr);
    let receipt = receipt.expect("same actual emitted and linked Project object");
    assert_eq!(receipt.admission, ProjectAdmission::PreparedResource);
    assert_eq!(receipt.entry_source_text, caller);
    let [body] = receipt
        .codegen
        .functions
        .iter()
        .filter(|row| {
            !row.synthetic_origin
                && row.origin.source_id() == receipt.entry_source
                && (row.origin.start(), row.origin.end()) == (worker.start(), worker.end())
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("exact authored work route");
    };
    assert_eq!(body.route, ProjectRoute::Refine);
    let identity = body.source.as_ref().unwrap();
    assert_eq!(identity.role, ProjectSourceRole::Ordinary);
    assert_eq!(identity.source_unit, receipt.entry_source_unit);
    assert_eq!(identity.owner_span, body.origin);
    let unique_span = |text: &str| {
        let [(start, _)] = caller.match_indices(text).collect::<Vec<_>>()[..] else {
            panic!("unique authored call {text}");
        };
        (start, start + text.len())
    };
    let expected = [
        "work(false, false)",
        "work(false, true)",
        "work(true, false)",
        "work(true, true)",
    ]
    .map(unique_span)
    .into_iter()
    .collect::<std::collections::BTreeSet<_>>();
    let mut calls = std::collections::BTreeSet::new();
    let mut instructions = std::collections::BTreeSet::new();
    assert_eq!(body.incoming.len(), 4);
    assert_ne!(body.id, receipt.codegen.entry);
    for call in &body.incoming {
        assert_eq!(call.caller, receipt.codegen.entry);
        assert_eq!(call.role, IncomingRole::DirectCall);
        assert_eq!(call.origin.source_id(), receipt.entry_source);
        assert!(
            instructions.insert(call.instruction),
            "duplicate physical entry call"
        );
        assert!(
            calls.insert((call.origin.start(), call.origin.end())),
            "duplicate authored entry call"
        );
    }
    assert_eq!(calls, expected);
    // Resolve each emitted sink by actual root registry and source span,
    // then bind its unique incoming DirectCall to the authored owning arm.
    let mut emitted_sinks = std::collections::BTreeSet::new();
    let mut sink_instructions = std::collections::BTreeSet::new();
    for (path, text, authored) in [
        ("SinkFirst.ko", FIRST, "sinkFirst(first)"),
        ("SinkSecond.ko", SECOND, "sinkSecond(second)"),
        ("SinkThird.ko", third, "sinkThird(third)"),
    ] {
        let [root] = receipt
            .codegen
            .sources
            .iter()
            .filter(|row| {
                row.root_identity.as_deref() == Some("src")
                    && row.logical_path.as_deref() == Some(path)
                    && row.text == text
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("actual exact emitted root {path}");
        };
        let [sink] = receipt
            .codegen
            .functions
            .iter()
            .filter(|row| {
                !row.synthetic_origin
                    && row.origin.source_id() == root.source_id
                    && row.origin.start() == 0
                    && row.origin.end() == text.trim_end().len()
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("actual sink function {path}");
        };
        let key = sink.source.as_ref().expect("actual sink source identity");
        assert_eq!(key.role, ProjectSourceRole::Ordinary);
        assert_eq!(key.source_unit, root.source_unit);
        assert_eq!(key.owner_span, sink.origin);
        assert!(matches!(key.callable, UnitCallableTarget::Declaration(_)));
        assert!(emitted_sinks.insert(sink.id));
        assert_ne!(sink.id, body.id);
        assert_ne!(sink.id, receipt.codegen.entry);
        let [call] = sink.incoming.as_slice() else {
            panic!("unique actual sink call");
        };
        assert_eq!(call.caller, body.id);
        assert_eq!(call.role, IncomingRole::DirectCall);
        assert_eq!(call.origin.source_id(), receipt.entry_source);
        assert_eq!(
            (call.origin.start(), call.origin.end()),
            unique_span(authored)
        );
        assert!(sink_instructions.insert(call.instruction));
    }
    receipt.verify_object_bytes(&receipt.object_bytes).unwrap();
    receipt.verify_executable(&executable).unwrap();
    let launched = std::process::Command::new(&executable).output().unwrap();
    receipt.verify_executable(&executable).unwrap();
    assert_eq!(launched.status.code(), Some(0), "{launched:?}");
    assert!(launched.stderr.is_empty());
    assert_eq!(launched.stdout,b"take third\nthird\njoin\nsecond\nsentinel\nfirst\ntake third\nthird\njoin\nsecond\nsentinel\nfirst\ntake second\nsecond\njoin\nthird\nsentinel\nfirst\ntake first\nfirst\njoin\nthird\nsecond\nsentinel\n");
}
