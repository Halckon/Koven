//! Local imports are resolved from the project of each source in the shared unit.
use lang_frontend::{
    analysis::{UnitNameSnapshot, UnitSourceDescriptor, analyze_unit_names},
    source::SourceMap,
    type_checking::{TypeEnvironment, check_compilation_unit_types, standard_environments},
};

fn analyze(files: &[(&str, &[&str], &str, &str)]) -> (UnitNameSnapshot, TypeEnvironment) {
    let mut sources = SourceMap::new();
    let mut descriptors = Vec::new();
    for &(project, dependencies, path, text) in files {
        let source = sources
            .add_source(format!("{project}/{path}"), text)
            .unwrap();
        let dependencies = dependencies.iter().map(|name| name.to_string()).collect();
        descriptors.push(
            UnitSourceDescriptor::new("src", path, source).with_project(project, &dependencies),
        );
    }
    let (names, types) = standard_environments();
    (
        analyze_unit_names(sources, descriptors, names).unwrap(),
        types,
    )
}

#[test]
fn direct_edges_apply_to_each_source_and_all_explicit_paths() {
    for (usage, expected) in [
        ("import mid.api as call\nfun run(): Int = call()", None),
        ("import mid.*\nfun run(): Int = api()", None),
        ("fun run(): Int = mid.secret()", Some("L0149")),
        ("fun run(x: leaf.Item): Unit {}", Some("L0174")),
        (
            "import mid.SecretBox as B\nfun run(): Int = B.secret()",
            Some("L0149"),
        ),
        ("fun run(): Int = mid.SecretBox.CODE", Some("L0149")),
        ("import mid.secret\nfun run(): Unit {}", Some("L0149")),
        ("import leaf.missing\nfun run(): Unit {}", Some("L0148")),
        ("fun run(): Int = leaf.missing()", Some("L0080")),
        ("import leaf.value\nfun run(): Unit {}", Some("L0174")),
        ("import leaf.*\nfun run(): Unit {}", Some("L0174")),
        ("fun run(): Int = leaf.value()", Some("L0174")),
    ] {
        let text = format!("package app\n{usage}");
        let (snapshot, _) = analyze(&[
            ("app", &["mid"], "app/use.ko", &text),
            (
                "leaf",
                &[],
                "leaf/value.ko",
                "package leaf\nfun value(): Int = 1\nclass Item",
            ),
            (
                "mid",
                &["leaf"],
                "mid/api.ko",
                "package mid\nimport leaf.value\ninternal fun secret(): Int = value()\nfun api(): Int = secret()\nclass SecretBox { companion { internal fun secret(): Int = 1\ninternal const val CODE: Int = 2 } }",
            ),
        ]);
        let codes = snapshot
            .names()
            .diagnostics()
            .iter()
            .map(|d| d.code().to_string())
            .collect::<Vec<_>>();
        assert_eq!(codes, expected.into_iter().collect::<Vec<_>>(), "{usage}");
    }
}

#[test]
fn files_with_identical_keys_in_two_projects_report_default_package_owners() {
    let (snapshot, _) = analyze(&[
        ("lib", &[], "same.ko", "fun lib() {}"),
        ("app", &["lib"], "same.ko", "fun app() {}"),
    ]);
    let diagnostics = snapshot.names().diagnostics();
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(diagnostics[0].code().to_string(), "L0173");
    let span = diagnostics[0].primary_span();
    assert_eq!((span.start(), span.end()), (0, 0));
    assert!(!diagnostics[0].details().is_empty());
}

#[test]
fn inferred_values_can_cross_edges_but_explicit_member_access_respects_the_owner() {
    for (usage, edges, expected) in [
        ("val x = make()", vec!["mid"], None),
        ("val x = make().read()", vec!["mid"], Some("L0174")),
        ("val x = make()?.number", vec!["mid"], Some("L0174")),
        ("val x = make()?.number", vec!["mid", "leaf"], None),
        ("val x = make()?.secret", vec!["mid", "leaf"], Some("L0149")),
        ("val x = make().number", vec!["mid"], Some("L0174")),
        ("val x = make().read()", vec!["mid", "leaf"], None),
        (
            "val x = make().hidden()",
            vec!["mid", "leaf"],
            Some("L0149"),
        ),
        ("val x = make().secret", vec!["mid", "leaf"], Some("L0149")),
    ] {
        let app = format!("package app\nimport mid.make\nfun run() {{ {usage} }}");
        let (snapshot, types) = analyze(&[
            ("app", &edges, "app/use.ko", &app),
            (
                "mid",
                &["leaf"],
                "mid/make.ko",
                "package mid\nimport leaf.Item\nfun make(): Item = Item(1, 2)",
            ),
            (
                "leaf",
                &[],
                "leaf/item.ko",
                "package leaf\nclass Item(val number: Int, internal val secret: Int) { fun read(): Int = number\ninternal fun hidden(): Int = secret }",
            ),
        ]);
        assert!(
            snapshot.names().diagnostics().is_empty(),
            "{:?}",
            snapshot.names().diagnostics()
        );
        let typed = check_compilation_unit_types(
            snapshot.sources(),
            &snapshot.inputs(),
            snapshot.validated_names().unwrap(),
            &types,
        )
        .unwrap();
        let codes = typed
            .diagnostics()
            .iter()
            .map(|d| d.code().to_string())
            .collect::<Vec<_>>();
        assert_eq!(codes, expected.into_iter().collect::<Vec<_>>(), "{usage}");
    }
}

#[test]
fn inherited_default_member_is_accessed_from_its_declaring_project() {
    for (edges, expected) in [(vec!["mid"], vec!["L0174"]), (vec!["mid", "leaf"], vec![])] {
        let (snapshot, types) = analyze(&[
            (
                "app",
                &edges,
                "app/use.ko",
                "package app\nimport mid.make\nfun read(): Int = make().read()",
            ),
            (
                "mid",
                &["leaf"],
                "mid/api.ko",
                "package mid\nimport leaf.Readable\nclass Item : Readable\nfun make(): Item = Item()",
            ),
            (
                "leaf",
                &[],
                "leaf/api.ko",
                "package leaf\ninterface Readable { fun read(): Int = 1 }",
            ),
        ]);
        let typed = check_compilation_unit_types(
            snapshot.sources(),
            &snapshot.inputs(),
            snapshot.validated_names().unwrap(),
            &types,
        )
        .unwrap();
        let codes = typed
            .diagnostics()
            .iter()
            .map(|d| d.code().to_string())
            .collect::<Vec<_>>();
        assert_eq!(codes, expected);
    }
}
