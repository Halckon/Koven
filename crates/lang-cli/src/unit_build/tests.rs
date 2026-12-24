use lang_codegen::NativeUnitEntry;
use lang_frontend::{
    lexer::lex,
    name_resolution::{SourceUnitInput, index_compilation_unit, resolve_compilation_unit_names},
    parser::{ParsedFile, parse_file},
    source::{SourceId, SourceMap},
    type_checking::{check_compilation_unit_types, standard_environments},
};

use super::{ProjectEntryError, UnitBuildError, select_project_entry};

#[test]
fn entry_resolver_filters_visibility_body_generics_and_process_shape() {
    let mut sources = SourceMap::new();
    let (root_source, root) = parsed(
        &mut sources,
        "root/Root.ko",
        "fun defaultEntry(): Unit {}\n\
         private fun secret(): Unit {}\n\
         fun absent(): Unit\n\
         fun invalid(number: Int): Unit {}\n\
         fun mixed(number: Int): Unit {}\n\
         fun mixed(): Unit {}\n\
         fun ambiguous(): Unit {}\n\
         fun ambiguous(args: Array<String>): Unit {}\n\
         fun <T> generic(): Unit {}\n\
         object notFunction {}\n",
    );
    let (tools_source, tools) = parsed(
        &mut sources,
        "root/tools/Entries.ko",
        "package tools\ninternal fun argv(args: Array<String>): Unit {}\n",
    );
    let root_sources = [root_source, tools_source];
    let inputs = [
        SourceUnitInput::new("root", "Root.ko", root_source, &root),
        SourceUnitInput::new("root", "tools/Entries.ko", tools_source, &tools),
    ];
    let (name_environment, type_environment) = standard_environments();
    let index = index_compilation_unit(&sources, &inputs).expect("unit index");
    let names = resolve_compilation_unit_names(&sources, &inputs, &index, &name_environment)
        .expect("unit names")
        .validate()
        .expect("validated names");
    let typed = check_compilation_unit_types(&sources, &inputs, &names, &type_environment)
        .expect("unit types")
        .validate()
        .expect("validated types");

    let select = |name: &str| {
        select_project_entry(
            &segments(name),
            &root_sources,
            &inputs,
            &names,
            typed.types(),
        )
    };
    assert!(matches!(
        select("defaultEntry"),
        Ok(NativeUnitEntry::NoArguments(_))
    ));
    assert!(matches!(
        select("tools.argv"),
        Ok(NativeUnitEntry::BorrowedArguments(_))
    ));
    assert!(matches!(
        select("mixed"),
        Ok(NativeUnitEntry::NoArguments(_))
    ));
    assert!(matches!(
        select("secret"),
        Err(UnitBuildError::ProjectEntry(
            ProjectEntryError::Inaccessible(_)
        ))
    ));
    for selector in ["absent", "invalid", "generic", "notFunction"] {
        assert!(matches!(
            select(selector),
            Err(UnitBuildError::ProjectEntry(
                ProjectEntryError::InvalidShape(_)
            ))
        ));
    }
    assert!(matches!(
        select("missing"),
        Err(UnitBuildError::ProjectEntry(ProjectEntryError::Missing(_)))
    ));
    assert!(matches!(
        select("unknown.missing"),
        Err(UnitBuildError::ProjectEntry(ProjectEntryError::Missing(_)))
    ));
    assert!(matches!(
        select("ambiguous"),
        Err(UnitBuildError::ProjectEntry(ProjectEntryError::Ambiguous {
            count: 2,
            ..
        }))
    ));
}

#[test]
fn unit_single_entry_uses_original_user_source_after_standard_sorting() {
    use super::{SingleEntryError, SingleEntrySelection, select_single_entry};
    use lang_frontend::analysis::{UnitSourceDescriptor, analyze_unit_names};

    for standard_first in [false, true] {
        let mut sources = SourceMap::new();
        let mut descriptors = Vec::new();
        let (mut name_environment, mut type_environment) = standard_environments();
        if standard_first {
            crate::standard_sources::append_standard_sources(
                &mut sources,
                &mut descriptors,
                &mut name_environment,
                &mut type_environment,
            )
            .unwrap();
        }
        let user = sources
            .add_source(
                "User.ko",
                "import koven.algorithms.take as main\nfun selected(): Unit {}\n",
            )
            .unwrap();
        descriptors.push(UnitSourceDescriptor::new("single", "User.ko", user));
        if !standard_first {
            crate::standard_sources::append_standard_sources(
                &mut sources,
                &mut descriptors,
                &mut name_environment,
                &mut type_environment,
            )
            .unwrap();
        }
        let first_registered = descriptors[0].source_id();
        let standard = descriptors
            .iter()
            .find(|descriptor| descriptor.source_id() != user)
            .unwrap()
            .source_id();
        assert_ne!(user, standard);
        assert_eq!(
            first_registered,
            if standard_first { standard } else { user }
        );
        let snapshot = analyze_unit_names(sources, descriptors, name_environment).unwrap();
        assert!(
            snapshot.names().diagnostics().is_empty(),
            "{:?}",
            snapshot.names().diagnostics()
        );
        let units = snapshot.names().index().source_units();
        assert_eq!(
            units
                .iter()
                .map(|unit| snapshot.sources().source_name(unit.source_id()).unwrap())
                .collect::<Vec<_>>(),
            [
                "koven-std/koven/algorithms/iteration.ko",
                "koven-std/koven/algorithms/ranges.ko",
                "koven-std/koven/algorithms/transforms.ko",
                "koven-std/koven/builtin/members.ko",
                "koven-std/koven/concurrent/concurrent.ko",
                "koven-std/koven/core/display.ko",
                "koven-std/koven/core/pair.ko",
                "koven-std/koven/core/result.ko",
                "koven-std/koven/io/file.ko",
                "koven-std/koven/io/path.ko",
                "koven-std/koven/io/stderr.ko",
                "koven-std/koven/io/stdout.ko",
                "koven-std/koven/math/math.ko",
                "koven-std/koven/net/net.ko",
                "koven-std/koven/system/system.ko",
                "koven-std/koven/text/text.ko",
                "koven-std/koven/time/time.ko",
                "User.ko",
            ]
        );
        // 排序后 iteration.ko 位于 ranges.ko 之前；首个追加的标准源（ranges）排第二。
        assert_eq!(units[1].source_id(), standard);
        let user_unit = units.iter().find(|unit| unit.source_id() == user).unwrap();
        assert_ne!(user_unit.id().index(), 0);
        assert_eq!(snapshot.sources().source_name(user).unwrap(), "User.ko");
        let names = snapshot.validated_names().unwrap();
        let inputs = snapshot.inputs();
        let typed =
            check_compilation_unit_types(snapshot.sources(), &inputs, names, &type_environment)
                .unwrap()
                .validate()
                .unwrap();
        let entry = select_single_entry(
            user,
            SingleEntrySelection::Explicit("selected"),
            names,
            typed.types(),
        )
        .unwrap();
        let NativeUnitEntry::NoArguments(selected) = entry else {
            panic!("explicit shape");
        };
        let declaration = names
            .names()
            .index()
            .declarations()
            .iter()
            .find(|declaration| declaration.id() == selected)
            .unwrap();
        assert_eq!(declaration.source_unit(), user_unit.id());
        assert_eq!(declaration.name(), "selected");
        assert_eq!(declaration.name_span().source_id(), user);
        for (selection, expected) in [
            (SingleEntrySelection::Explicit("main"), "main"),
            (SingleEntrySelection::Explicit("take"), "take"),
            (SingleEntrySelection::ConventionalMain, "main"),
        ] {
            let error = select_single_entry(user, selection, names, typed.types()).unwrap_err();
            assert!(
                matches!(&error, UnitBuildError::SingleEntry(SingleEntryError::Missing(name)) if name == expected)
            );
            assert_eq!(
                error.to_string(),
                format!("entry `{expected}` was not found")
            );
        }
    }
}

fn parsed(sources: &mut SourceMap, name: &str, text: &str) -> (SourceId, ParsedFile) {
    let source = sources.add_source(name, text).expect("unique source");
    let lexed = lex(sources, source).expect("lexing succeeds");
    let parsed = parse_file(sources, &lexed).expect("parsing succeeds");
    assert!(
        parsed.diagnostics().is_empty(),
        "{:?}",
        parsed.diagnostics()
    );
    (source, parsed)
}

fn segments(selector: &str) -> Vec<String> {
    selector.split('.').map(str::to_owned).collect()
}

#[test]
fn discovered_declaration_cannot_be_reused_against_an_identical_second_load() {
    use crate::project_build::PreparedProjectUnit;
    use lang_frontend::analysis::{UnitSourceDescriptor, analyze_unit_names};
    use std::collections::HashSet;

    let prepare = || {
        let mut sources = SourceMap::new();
        let source = sources
            .add_source("tests/Exact.ko", "fun testExact(): Unit {}\n")
            .unwrap();
        let descriptor = UnitSourceDescriptor::new("tests", "Exact.ko", source);
        let (names, types) = standard_environments();
        PreparedProjectUnit {
            root_sources: vec![source],
            snapshot: analyze_unit_names(sources, vec![descriptor], names).unwrap(),
            types,
            test_sources: HashSet::from([source]),
            resource_sources: None,
        }
    };
    let first = prepare();
    let (_, tests) = super::discover_tests(&first).unwrap();
    assert_eq!(tests.len(), 1);
    let second = prepare();
    let checked = super::check_unit_frontend(&second.snapshot, &second.types).unwrap();
    assert!(matches!(
        tests[0].resolve(checked.names, checked.types()),
        Err(UnitBuildError::TestEntry(_))
    ));
}

#[test]
fn project_fold_uses_only_original_cleanup_rows_alongside_retained_loop() {
    use std::{fs, process::Command};

    use lang_codegen::NativeObjectErrorKind;

    use super::{UnitEntrySelection, emit_unit_object};
    use crate::{
        linker::link_native_object, project_build::prepare_project_unit,
        project_command::TemporaryDirectory,
    };

    const IMPORT: &str = "import koven.algorithms.fold\n";
    const FOLD_CALL: &str = "listOf(1, 2, 3).fold(0) { acc, x -> trace = trace * 10 + x; acc - x }";
    const EXPECTED: &[u8] = b"callback\ndrop 0\nfallthrough\ndrop 0\ntransfer\ndrop 1\nfallthrough\ncallback\ndrop 2\njump\ndrop 2\ntransfer\ndrop 3\nfallthrough\ndone\noutside\n-6 123\n";
    let lp = include_str!(
        "../../../lang-frontend/src/ownership_checking/compilation_unit/dataflow/drop_planner/owner_transport/tests/lp01_retained_callback/same_generation.ko"
    )
    .replace("fun main(): Unit", "fun runLp(): Unit");
    let fold_and_main = format!(
        r#"fun runFold(): Unit {{
    var trace = 0
    val r = {FOLD_CALL}
    println("${{r}} ${{trace}}")
}}
fun main(): Unit {{
    runLp()
    runFold()
}}
"#
    );

    let second_fold = r#"fun runSecondFold(): Unit {
    var trace = 7
    val r = listOf(4, 5).fold(10) { acc, x -> trace = trace * 10 + x; acc - x }
    println("${r} ${trace}")
}
"#;
    let two_call_sites = format!(
        "{second_fold}{}",
        fold_and_main.replace("    runFold()\n", "    runFold()\n    runSecondFold()\n")
    );

    for (split, second_call) in [(false, false), (true, false), (true, true)] {
        let callback_source = if second_call {
            &two_call_sites
        } else {
            &fold_and_main
        };
        let directory = TemporaryDirectory::create().expect("project temporary directory");
        let root = directory.path();
        fs::create_dir(root.join("src")).expect("source root");
        let loop_source = root.join("src/a_loop.ko");
        if split {
            fs::write(loop_source, &lp).expect("loop source");
            fs::write(
                root.join("src/z_callback.ko"),
                format!("{IMPORT}{callback_source}"),
            )
            .expect("callback source");
        } else {
            fs::write(loop_source, format!("{IMPORT}{lp}\n{fold_and_main}"))
                .expect("combined source");
        }
        let manifest = root.join("project.toml");
        fs::write(
            &manifest,
            "schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\nname = \"fold-loop\"\nsource-roots = [\"src\"]\n",
        )
        .expect("project manifest");
        let object = root.join("fold_loop.o");
        let prepared = prepare_project_unit(&manifest, &[&object], false).expect("project Unit");
        let emitted = emit_unit_object(
            &prepared.snapshot,
            &prepared.types,
            UnitEntrySelection::Project {
                selector: &["main".to_owned()],
                root_sources: &prepared.root_sources,
                resource_sources: prepared.resource_sources.as_ref(),
            },
            &object,
        );
        if split {
            emitted.expect("cross-file callback must retain original cleanup authority");
            let executable = root.join("fold_loop");
            link_native_object(&object, &executable, None).expect("link Project object");
            let output = Command::new(executable).output().expect("run Project");
            assert!(output.status.success(), "{output:?}");
            let mut expected = EXPECTED.to_vec();
            if second_call {
                expected.extend_from_slice(b"1 745\n");
            }
            assert_eq!(output.stdout, expected);
            assert!(output.stderr.is_empty(), "{output:?}");
        } else {
            let Err(UnitBuildError::Codegen(error)) = emitted else {
                panic!("expected same-source callback refusal, got {emitted:?}");
            };
            assert_eq!(error.kind(), NativeObjectErrorKind::UnsupportedSource);
            let span = error.span().expect("exact private callback call span");
            assert_eq!(prepared.snapshot.sources().slice(span).unwrap(), FOLD_CALL);
            assert!(!object.exists());
        }
    }
}

#[test]
fn mixed_complementary_sinks_use_actual_project_receipt_and_source_pair() {
    use crate::{project_build::prepare_project_unit, project_command::TemporaryDirectory};
    use lang_frontend::{
        analysis::analyze_final_basic_unit_ownership,
        ownership_checking::{OwnershipDeferredReason, prepared_resource_refine_view},
        type_checking::{UnitCallTarget, UnitCallableTarget, complete_compilation_unit_types},
    };
    use std::fs;

    // Use the public probe's authored source, including its real caller and
    // two-arm transfer/exit. The only difference is which sink is local.
    const CLI_CASE: &str =
        include_str!("../../tests/project_cli/complementary_resource_project.rs");
    let caller = CLI_CASE
        .split_once("const MAIN_SOURCE: &str = r#\"")
        .expect("original public fixture")
        .1
        .split_once("\"#;")
        .expect("complete original source")
        .0
        .replace(
            "fun sink(own item: Guard): Unit { println(\"consume\") }\n",
            "",
        )
        .replace("sink(first)", "sinkFirst(first)")
        .replace("sink(second)", "sinkSecond(second)");
    const FIRST: &str = "fun sinkFirst(own item: Guard): Unit { println(\"take first\") }\n";
    const SECOND: &str = "fun sinkSecond(own item: Guard): Unit { println(\"take second\") }\n";
    for (local, sibling, local_first) in [(FIRST, SECOND, true), (SECOND, FIRST, false)] {
        let directory = TemporaryDirectory::create().expect("project temporary directory");
        let root = directory.path();
        fs::create_dir(root.join("src")).expect("source root");
        let main_text = format!("{caller}\n{local}");
        fs::write(root.join("src/Main.ko"), &main_text).expect("caller source");
        fs::write(root.join("src/Sink.ko"), sibling).expect("sibling source");
        let manifest = root.join("project.toml");
        fs::write(
            &manifest,
            "schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\nname = \"cf-mixed-source\"\nsource-roots = [\"src\"]\n",
        )
        .expect("project manifest");
        let prepared = prepare_project_unit(&manifest, &[], false).expect("actual project input");
        let snapshot = &prepared.snapshot;
        let sources = snapshot.sources();
        let inputs = snapshot.inputs();
        let names = snapshot.validated_names().expect("actual names");
        let index = names.names().index();
        let body = prepared
            .root_sources
            .iter()
            .copied()
            .find(|id| sources.source_text(*id) == Ok(main_text.as_str()))
            .expect("main source identity");
        let other = prepared
            .root_sources
            .iter()
            .copied()
            .find(|id| sources.source_text(*id) == Ok(sibling))
            .expect("sibling source identity");
        assert_ne!(body, other);
        let project = prepared
            .resource_sources
            .as_ref()
            .expect("actual source registration");
        assert_eq!(project.users.len(), 2);
        assert!(project.users.contains(&body) && project.users.contains(&other));
        assert!(
            project
                .user_pair
                .is_some_and(|pair| pair.contains(&body) && pair.contains(&other))
        );
        assert!(project.complementary_user_triple.is_none());
        assert!(
            project
                .production_loop_roots
                .as_ref()
                .is_some_and(|roots| roots.len() == 2
                    && roots.contains(&body)
                    && roots.contains(&other))
        );

        let raw = check_compilation_unit_types(sources, &inputs, names, &prepared.types)
            .expect("actual project types");
        let final_types =
            complete_compilation_unit_types(sources, &inputs, names, &prepared.types, &raw)
                .expect("strict actual final types")
                .to_owned_receipt();
        let (outcome, _) = analyze_final_basic_unit_ownership(
            sources,
            &inputs,
            names,
            &prepared.types,
            raw,
            &final_types,
        )
        .expect("actual ordinary ownership");
        let (typed, owned) = outcome.into_result().expect("ordinary analyzed products");
        assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
        let view =
            prepared_resource_refine_view(sources, &inputs, names, &prepared.types, &typed, &owned)
                .expect("same actual analysis")
                .expect("raw complementary resource receipt before host gate");
        let mut callers = view.callers().iter();
        let (caller, proof) = callers.next().expect("one actual receipt");
        assert!(callers.next().is_none());
        let column = proof.additional_column().expect("second owner column");
        assert!(column.consumes_on_opposite_arm());
        assert_ne!(proof.root(), column.root());
        assert_eq!(column.origin().source_id(), body);
        let source_unit = |unit: lang_frontend::name_resolution::SourceUnitId| {
            index
                .source_units()
                .get(unit.index())
                .filter(|row| row.id() == unit)
                .expect("source identity")
                .source_id()
        };
        assert_eq!(source_unit(caller.source_unit()), body);
        let call_source = |target, call| {
            let UnitCallableTarget::Declaration(declaration) = target else {
                panic!("actual direct consumer declaration");
            };
            assert_eq!(
                typed.types().call(call).unwrap().target(),
                UnitCallTarget::Declaration(declaration)
            );
            let declared = index
                .declarations()
                .iter()
                .find(|row| row.id() == declaration)
                .expect("actual selected declaration");
            source_unit(declared.source_unit())
        };
        assert_eq!(
            call_source(proof.callee(), proof.call()),
            if local_first { body } else { other }
        );
        assert_eq!(
            call_source(column.callee(), column.call()),
            if local_first { other } else { body }
        );
        assert!(
            matches!(owned.deferred(), [marker] if marker.expression() == proof.control()
            && marker.reason() == OwnershipDeferredReason::ResourceLifetime)
        );
        assert!(super::ResourceIntake::Project(project).allows(&view));
    }
}
