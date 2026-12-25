//! Exact four-owner complementary cleanup in the authored CF-01 split-source case.
use std::{fs, process::Command};

use crate::{
    linker::link_native_object,
    project_build::prepare_project_unit,
    project_command::TemporaryDirectory,
    unit_build::{
        UnitBuildError, UnitEntrySelection, check_project_unit_frontend, emit_unit_object,
    },
};
use lang_frontend::{
    analysis::analyze_final_basic_unit_ownership,
    name_resolution::{SymbolKind, UnitReferenceTarget, UnitSymbolId},
    ownership_checking::{
        OwnershipDeferredReason, UnitDropPoint, UnitDropTarget, prepared_resource_refine_view,
    },
    parser::Expression,
    type_checking::{
        ParameterMode, UnitCallTarget, UnitExpressionId, check_compilation_unit_types,
        complete_compilation_unit_types,
    },
};

const FIRST: &str = "fun sinkFirst(own item: Guard): Unit { println(\"take first\") }\n";
const SECOND: &str = "fun sinkSecond(own item: Guard): Unit { println(\"take second\") }\n";

fn original_caller(mirror: bool) -> String {
    let fixture = include_str!("../../../tests/project_cli/complementary_resource_project.rs");
    let original = fixture
        .split_once("const MAIN_SOURCE: &str = r#\"")
        .unwrap()
        .1
        .split_once("\"#;")
        .unwrap()
        .0;
    let caller = original
        .replace(
            "fun sink(own item: Guard): Unit { println(\"consume\") }\n",
            "",
        )
        .replace("sink(first)", "sinkFirst(first)")
        .replace("sink(second)", "sinkSecond(second)");
    let declaration = "    val sentinel = Guard(\"sentinel\")\n";
    assert_eq!(caller.matches(declaration).count(), 1);
    let caller = caller.replace(
        declaration,
        &format!("    val other = Guard(\"other\")\n{declaration}"),
    );
    if mirror {
        let arms = "sinkFirst(first) } else { sinkSecond(second)";
        assert_eq!(caller.matches(arms).count(), 1);
        caller.replace(arms, "sinkSecond(second) } else { sinkFirst(first)")
    } else {
        caller
    }
}

fn write_project(directory: &TemporaryDirectory, caller: &str) -> std::path::PathBuf {
    let root = directory.path();
    fs::create_dir(root.join("src")).unwrap();
    fs::write(root.join("src/Main.ko"), caller).unwrap();
    fs::write(root.join("src/SinkFirst.ko"), FIRST).unwrap();
    fs::write(root.join("src/SinkSecond.ko"), SECOND).unwrap();
    let manifest = root.join("project.toml");
    fs::write(&manifest, "schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\nname = \"cf-four-live-owners\"\nsource-roots = [\"src\"]\n").unwrap();
    manifest
}

#[test]
fn fourth_live_owner_split_sinks_preserves_exact_prepared_cleanup() {
    for mirror in [false, true] {
        let caller = original_caller(mirror);
        let directory = TemporaryDirectory::create().unwrap();
        let manifest = write_project(&directory, &caller);
        let object = directory.path().join("case.o");
        let prepared = prepare_project_unit(&manifest, &[&object], false).unwrap();
        let snapshot = &prepared.snapshot;
        let sources = snapshot.sources();
        let inputs = snapshot.inputs();
        let names = snapshot.validated_names().unwrap();
        let index = names.names().index();
        let source_of = |text: &str| {
            let [id] = prepared
                .root_sources
                .iter()
                .copied()
                .filter(|id| sources.source_text(*id) == Ok(text))
                .collect::<Vec<_>>()[..]
            else {
                panic!("one real authored source");
            };
            id
        };
        let [body, first_file, second_file] =
            [source_of(&caller), source_of(FIRST), source_of(SECOND)];
        assert!(body != first_file && body != second_file && first_file != second_file);
        assert_eq!(prepared.root_sources.len(), 3);
        // Source graph identity is not the separate standard-source admission
        // capability. For a three-root production project, the host issues
        // the dedicated complementary triple but leaves users/standard empty.
        let project = prepared.resource_sources.as_ref().unwrap();
        assert!(project.users.is_empty() && project.standard.is_empty());
        assert!(project.user_pair.is_none() && project.builtin_result.is_none());
        let triple = project
            .complementary_user_triple
            .expect("real host-issued complementary triple");
        assert!(
            [body, first_file, second_file]
                .into_iter()
                .all(|id| triple.contains(&id))
        );
        assert!(project.production_loop_roots.is_none());

        let raw = check_compilation_unit_types(sources, &inputs, names, &prepared.types).unwrap();
        let receipt =
            complete_compilation_unit_types(sources, &inputs, names, &prepared.types, &raw)
                .unwrap()
                .to_owned_receipt();
        let (outcome, _) = analyze_final_basic_unit_ownership(
            sources,
            &inputs,
            names,
            &prepared.types,
            raw,
            &receipt,
        )
        .unwrap();
        let (typed, owned) = outcome.into_result().unwrap();
        assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());

        let caller_file = inputs
            .iter()
            .find(|input| input.source_id() == body)
            .unwrap()
            .parsed();
        let local = names
            .names()
            .source_units()
            .iter()
            .find(|row| {
                index
                    .source_units()
                    .get(row.source_unit().index())
                    .unwrap()
                    .source_id()
                    == body
            })
            .unwrap();
        let unit = local.source_unit();
        let symbol = |name| {
            let [symbol] = local
                .resolution()
                .symbols()
                .iter()
                .filter(|row| {
                    row.kind() == SymbolKind::Variable && !row.is_synthetic() && row.name() == name
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("exact real caller symbol {name}");
            };
            UnitSymbolId::new(unit, symbol.id())
        };
        let [first, other, sentinel, second] = ["first", "other", "sentinel", "second"].map(symbol);
        let expression = |spelling: &str| {
            let [(id, node)] = caller_file
                .ast()
                .expressions()
                .iter()
                .filter(|(_, node)| sources.slice(node.span()) == Ok(spelling))
                .collect::<Vec<_>>()[..]
            else {
                panic!("one authored expression {spelling}");
            };
            (UnitExpressionId::new(unit, id), node)
        };
        let control_spelling = if mirror {
            "if (takeFirst) { sinkSecond(second) } else { sinkFirst(first) }"
        } else {
            "if (takeFirst) { sinkFirst(first) } else { sinkSecond(second) }"
        };
        let (control, node) = expression(control_spelling);
        assert!(matches!(node.payload(), Expression::If { .. }));
        let (returned, node) = expression("return");
        assert!(matches!(
            node.payload(),
            Expression::Return { value: None, .. }
        ));
        for (spelling, owner, source) in [
            ("sinkFirst(first)", first, first_file),
            ("sinkSecond(second)", second, second_file),
        ] {
            let (call, node) = expression(spelling);
            let Expression::Call { arguments, .. } = node.payload() else {
                panic!("authored direct call");
            };
            let [arg] = arguments.as_slice() else {
                panic!("one actual argument")
            };
            let span = caller_file
                .ast()
                .expressions()
                .get(arg.value)
                .unwrap()
                .span();
            assert!(
                matches!(names.names().references_at(unit, span), [reference] if reference.target() == &UnitReferenceTarget::Symbol(owner))
            );
            let typed_call = typed.types().call(call).unwrap();
            let UnitCallTarget::Declaration(id) = typed_call.target() else {
                panic!("direct declared sink")
            };
            let declared = index
                .declarations()
                .get(id.index())
                .filter(|row| row.id() == id)
                .unwrap();
            assert_eq!(
                index
                    .source_units()
                    .get(declared.source_unit().index())
                    .unwrap()
                    .source_id(),
                source
            );
            let [formal] = typed_call.arguments() else {
                panic!("one actual formal")
            };
            assert_eq!(formal.mode(), ParameterMode::Value);
        }

        let drops = owned
            .drops()
            .iter()
            .filter(|row| row.point() == UnitDropPoint::ControlTransfer(returned))
            .map(|row| {
                let UnitDropTarget::Named(id) = row.target() else {
                    panic!("named exit owner")
                };
                assert!([first, other, sentinel, second].contains(&id));
                assert_eq!(row.value_origin().source_id(), body);
                id
            })
            .collect::<Vec<_>>();
        let view =
            prepared_resource_refine_view(sources, &inputs, names, &prepared.types, &typed, &owned)
                .unwrap();
        println!(
            "CF-four mirror={mirror} owners={:?} real-return-drops={drops:?} deferred={:?} receipt={}",
            [first, other, sentinel, second],
            owned.deferred(),
            view.is_some()
        );
        assert_eq!(drops, [sentinel, other]);
        assert!(matches!(owned.deferred(), [row]
            if row.expression() == control && row.reason() == OwnershipDeferredReason::ResourceLifetime));
        let view = view.expect("exact prepared four-owner receipt");
        assert_eq!(view.callers().len(), 1);
        let (owner, proof) = view.callers().iter().next().unwrap();
        assert_eq!(owner.source_unit(), unit);
        assert_eq!(proof.control(), control);
        assert_eq!(proof.returned(), returned);
        assert_eq!(proof.root(), first);
        assert_eq!(proof.absent_arm(), usize::from(mirror));
        let column = proof
            .additional_column()
            .expect("second conditional generation");
        assert!(column.consumes_on_opposite_arm());
        assert!(column.separate_split().is_none());
        assert_eq!(column.root(), second);
        assert_eq!(column.rank(), 0);
        assert_eq!(proof.call(), expression("sinkFirst(first)").0);
        assert_eq!(column.call(), expression("sinkSecond(second)").0);
        assert!(proof.ordinary().is_none());
        let peers = proof
            .complementary_peer_drops()
            .expect("exact two ordinary peers");
        let actual_rows = owned
            .drops()
            .iter()
            .filter(|row| row.point() == UnitDropPoint::ControlTransfer(returned))
            .copied()
            .collect::<Vec<_>>();
        assert_eq!(actual_rows, peers);
        assert!(crate::unit_build::ResourceIntake::Project(project).allows(&view));
        assert!(!crate::unit_build::ResourceIntake::Single(body).allows(&view));
        check_project_unit_frontend(snapshot, &prepared.types, Some(project)).unwrap();
        emit_unit_object(
            snapshot,
            &prepared.types,
            UnitEntrySelection::Project {
                selector: &["main".to_owned()],
                root_sources: &prepared.root_sources,
                resource_sources: Some(project),
            },
            &object,
        )
        .unwrap();
        let executable = directory.path().join("case");
        link_native_object(&object, &executable, None).unwrap();
        let output = Command::new(executable).output().unwrap();
        assert!(
            output.status.success() && output.stderr.is_empty(),
            "{output:?}"
        );
        let older = "take first\nfirst\njoin\nsecond\nsentinel\nother\n";
        let younger = "take second\nsecond\njoin\nsentinel\nother\nfirst\n";
        let expected = if mirror {
            format!("{older}{younger}")
        } else {
            format!("{younger}{older}")
        };
        assert_eq!(output.stdout, expected.as_bytes());

        for reuse in ["sinkFirst(first)", "sinkSecond(second)"] {
            let negative = TemporaryDirectory::create().unwrap();
            let manifest = write_project(&negative, &caller.replace("println(\"join\")", reuse));
            let object = negative.path().join("must-not-build.o");
            let prepared = prepare_project_unit(&manifest, &[&object], false).unwrap();
            let checked = check_project_unit_frontend(
                &prepared.snapshot,
                &prepared.types,
                prepared.resource_sources.as_ref(),
            );
            let Err(UnitBuildError::FrontendDiagnostics { human, .. }) = checked else {
                panic!("repeated move must produce L0131");
            };
            assert!(human.contains("L0131"), "{human}");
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
            let Err(UnitBuildError::FrontendDiagnostics { human, .. }) = emitted else {
                panic!("emission must retain L0131");
            };
            assert!(human.contains("L0131"), "{human}");
            assert!(!object.exists());
        }
    }
}

#[test]
#[ignore = "CF-01 exact five-owner Project native acceptance"]
fn fifth_live_owner_split_sinks_reports_actual_project_admission() {
    let mut verified = 0;
    for mirror in [false, true] {
        let caller = original_caller(mirror);
        let boundary = "    val sentinel = Guard(\"sentinel\")\n";
        assert_eq!(caller.matches(boundary).count(), 1);
        let caller = caller.replace(
            boundary,
            &format!("    val extra = Guard(\"extra\")\n{boundary}"),
        );
        let directory = TemporaryDirectory::create().unwrap();
        let manifest = write_project(&directory, &caller);
        let object = directory.path().join("case.o");
        let prepared = prepare_project_unit(&manifest, &[&object], false).unwrap();
        let snapshot = &prepared.snapshot;
        let sources = snapshot.sources();
        let inputs = snapshot.inputs();
        let names = snapshot.validated_names().unwrap();
        let index = names.names().index();
        let source_of = |text: &str| {
            let [id] = prepared
                .root_sources
                .iter()
                .copied()
                .filter(|id| sources.source_text(*id) == Ok(text))
                .collect::<Vec<_>>()[..]
            else {
                panic!("one real authored source");
            };
            id
        };
        let [body, first_file, second_file] =
            [source_of(&caller), source_of(FIRST), source_of(SECOND)];
        assert!(body != first_file && body != second_file && first_file != second_file);
        assert_eq!(prepared.root_sources.len(), 3);
        // Source graph identity is not the separate standard-source admission
        // capability. For a three-root production project, the host issues
        // the dedicated complementary triple but leaves users/standard empty.
        let project = prepared.resource_sources.as_ref().unwrap();
        assert!(project.users.is_empty() && project.standard.is_empty());
        assert!(project.user_pair.is_none() && project.builtin_result.is_none());
        let triple = project
            .complementary_user_triple
            .expect("real host-issued complementary triple");
        assert!(
            [body, first_file, second_file]
                .into_iter()
                .all(|id| triple.contains(&id))
        );
        assert!(project.production_loop_roots.is_none());

        let raw = check_compilation_unit_types(sources, &inputs, names, &prepared.types).unwrap();
        let receipt =
            complete_compilation_unit_types(sources, &inputs, names, &prepared.types, &raw)
                .unwrap()
                .to_owned_receipt();
        let (outcome, _) = analyze_final_basic_unit_ownership(
            sources,
            &inputs,
            names,
            &prepared.types,
            raw,
            &receipt,
        )
        .unwrap();
        let (typed, owned) = outcome.into_result().unwrap();
        assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());

        let caller_file = inputs
            .iter()
            .find(|input| input.source_id() == body)
            .unwrap()
            .parsed();
        let local = names
            .names()
            .source_units()
            .iter()
            .find(|row| {
                index
                    .source_units()
                    .get(row.source_unit().index())
                    .unwrap()
                    .source_id()
                    == body
            })
            .unwrap();
        let unit = local.source_unit();
        let symbol = |name| {
            let [symbol] = local
                .resolution()
                .symbols()
                .iter()
                .filter(|row| {
                    row.kind() == SymbolKind::Variable && !row.is_synthetic() && row.name() == name
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("exact real caller symbol {name}");
            };
            UnitSymbolId::new(unit, symbol.id())
        };
        let [first, other, extra, sentinel, second] =
            ["first", "other", "extra", "sentinel", "second"].map(symbol);
        let expression = |spelling: &str| {
            let [(id, node)] = caller_file
                .ast()
                .expressions()
                .iter()
                .filter(|(_, node)| sources.slice(node.span()) == Ok(spelling))
                .collect::<Vec<_>>()[..]
            else {
                panic!("one authored expression {spelling}");
            };
            (UnitExpressionId::new(unit, id), node)
        };
        let control_spelling = if mirror {
            "if (takeFirst) { sinkSecond(second) } else { sinkFirst(first) }"
        } else {
            "if (takeFirst) { sinkFirst(first) } else { sinkSecond(second) }"
        };
        let (control, node) = expression(control_spelling);
        assert!(matches!(node.payload(), Expression::If { .. }));
        let (returned, node) = expression("return");
        assert!(matches!(
            node.payload(),
            Expression::Return { value: None, .. }
        ));
        for (spelling, owner, source) in [
            ("sinkFirst(first)", first, first_file),
            ("sinkSecond(second)", second, second_file),
        ] {
            let (call, node) = expression(spelling);
            let Expression::Call { arguments, .. } = node.payload() else {
                panic!("authored direct call");
            };
            let [arg] = arguments.as_slice() else {
                panic!("one actual argument")
            };
            let span = caller_file
                .ast()
                .expressions()
                .get(arg.value)
                .unwrap()
                .span();
            assert!(
                matches!(names.names().references_at(unit, span), [reference] if reference.target() == &UnitReferenceTarget::Symbol(owner))
            );
            let typed_call = typed.types().call(call).unwrap();
            let UnitCallTarget::Declaration(id) = typed_call.target() else {
                panic!("direct declared sink")
            };
            let declared = index
                .declarations()
                .get(id.index())
                .filter(|row| row.id() == id)
                .unwrap();
            assert_eq!(
                index
                    .source_units()
                    .get(declared.source_unit().index())
                    .unwrap()
                    .source_id(),
                source
            );
            let [formal] = typed_call.arguments() else {
                panic!("one actual formal")
            };
            assert_eq!(formal.mode(), ParameterMode::Value);
        }

        let drops = owned
            .drops()
            .iter()
            .filter(|row| row.point() == UnitDropPoint::ControlTransfer(returned))
            .map(|row| {
                let UnitDropTarget::Named(id) = row.target() else {
                    panic!("named exit owner")
                };
                assert!([first, other, extra, sentinel, second].contains(&id));
                assert_eq!(row.value_origin().source_id(), body);
                id
            })
            .collect::<Vec<_>>();
        let view =
            prepared_resource_refine_view(sources, &inputs, names, &prepared.types, &typed, &owned)
                .unwrap();
        println!(
            "CF-five mirror={mirror} owners={:?} published-return-drops={drops:?} deferred={:?} receipt={}",
            [first, other, extra, sentinel, second],
            owned.deferred(),
            view.is_some()
        );
        assert!(matches!(owned.deferred(), [row]
            if row.expression() == control && row.reason() == OwnershipDeferredReason::ResourceLifetime));
        // Both orientations must complete the exact prepared host contract.
        let checked = check_project_unit_frontend(snapshot, &prepared.types, Some(project));
        let emitted = emit_unit_object(
            snapshot,
            &prepared.types,
            UnitEntrySelection::Project {
                selector: &["main".to_owned()],
                root_sources: &prepared.root_sources,
                resource_sources: Some(project),
            },
            &object,
        );
        if let Some(view) = view {
            assert_eq!(drops, [sentinel, extra, other]);
            assert_eq!(view.callers().len(), 1);
            let (owner, proof) = view.callers().iter().next().unwrap();
            assert_eq!(owner.source_unit(), unit);
            assert_eq!(proof.control(), control);
            assert_eq!(proof.returned(), returned);
            assert_eq!(proof.root(), first);
            assert_eq!(proof.absent_arm(), usize::from(mirror));
            let column = proof
                .additional_column()
                .expect("second conditional generation");
            assert!(column.consumes_on_opposite_arm());
            assert!(column.separate_split().is_none());
            assert_eq!(column.root(), second);
            assert_eq!(column.rank(), 0);
            assert_eq!(proof.call(), expression("sinkFirst(first)").0);
            assert_eq!(column.call(), expression("sinkSecond(second)").0);
            assert!(proof.ordinary().is_none());
            let peers = proof
                .complementary_peer_drops()
                .expect("exact three ordinary peers");
            assert_eq!(peers.len(), 3);
            let actual_rows = owned
                .drops()
                .iter()
                .filter(|row| row.point() == UnitDropPoint::ControlTransfer(returned))
                .copied()
                .collect::<Vec<_>>();
            assert_eq!(actual_rows.as_slice(), peers);
            assert!(crate::unit_build::ResourceIntake::Project(project).allows(&view));
            assert!(!crate::unit_build::ResourceIntake::Single(body).allows(&view));
            checked.expect("actual Project receipt must pass check");
            emitted.expect("actual Project receipt must emit native object");
            let executable = directory.path().join("case");
            link_native_object(&object, &executable, None).unwrap();
            let output = Command::new(executable).output().unwrap();
            assert!(
                output.status.success() && output.stderr.is_empty(),
                "{output:?}"
            );
            let older = "take first\nfirst\njoin\nsecond\nsentinel\nextra\nother\n";
            let younger = "take second\nsecond\njoin\nsentinel\nextra\nother\nfirst\n";
            let expected = if mirror {
                format!("{older}{younger}")
            } else {
                format!("{younger}{older}")
            };
            assert_eq!(output.stdout, expected.as_bytes());
            println!("CF-five mirror={mirror} actual=project-native-verified");
            verified += 1;
        } else {
            // Unsupported planner shapes fail closed before publishing drops.
            // The public drop ledger is not an observation of raw planner rows.
            assert!(drops.is_empty(), "unadmitted published rows: {drops:?}");
            assert!(
                matches!(checked, Err(UnitBuildError::IncompleteOwnership)),
                "expected IncompleteOwnership; actual error: {:?}",
                checked.as_ref().err()
            );
            assert!(
                matches!(emitted, Err(UnitBuildError::IncompleteOwnership)),
                "{emitted:?}"
            );
            assert!(!object.exists());
            println!("CF-five mirror={mirror} actual=deferred-project-rejected");
        }

        for reuse in ["sinkFirst(first)", "sinkSecond(second)"] {
            let negative = TemporaryDirectory::create().unwrap();
            let manifest = write_project(&negative, &caller.replace("println(\"join\")", reuse));
            let object = negative.path().join("must-not-build.o");
            let prepared = prepare_project_unit(&manifest, &[&object], false).unwrap();
            let checked = check_project_unit_frontend(
                &prepared.snapshot,
                &prepared.types,
                prepared.resource_sources.as_ref(),
            );
            let Err(UnitBuildError::FrontendDiagnostics { human, .. }) = checked else {
                panic!("repeated move must produce L0131");
            };
            assert!(human.contains("L0131"), "{human}");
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
            let Err(UnitBuildError::FrontendDiagnostics { human, .. }) = emitted else {
                panic!("emission must retain L0131");
            };
            assert!(human.contains("L0131"), "{human}");
            assert!(!object.exists());
        }
    }
    assert_eq!(
        verified, 2,
        "both actual mirrored Project receipts must pass native cleanup"
    );
}
