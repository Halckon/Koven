//! Exact CF-X03 ordinary Project receipt. The existing private physical
//! checked_pair oracle remains independent; this test never forces lowering.
use super::*;
use crate::project_route_observation::observe_cf_x03_build;
use sha2::{Digest, Sha256};
use std::path::Path;

const MAIN: &str = include_str!("cf_x03/Main.ko.in");
const SINK: &str = include_str!("cf_x03/Sink.ko.in");
const TOML: &str = include_str!("cf_x03/project.toml.in");
const SINGLE: &str = include_str!("cf_x03/single.ko.in");
const EXPECTED: &[u8] = include_bytes!("cf_x03/expected.stdout.in");

fn sha(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn fixture() -> Case<'static> {
    Case {
        name: "cf-x03-factory-pair",
        original: MAIN.as_bytes(),
        expected: EXPECTED,
    }
}
fn write_project(directory: &FixtureDirectory, main: &str, sink: &str) -> PathBuf {
    let manifest = directory.join("project.toml");
    fs::create_dir(directory.join("src")).unwrap();
    fs::write(&manifest, TOML).unwrap();
    for (name, text) in [("Main.ko", main), ("Sink.ko", sink)] {
        let path = directory.join(&format!("src/{name}"));
        fs::write(&path, text).unwrap();
        assert_eq!(fs::read(path).unwrap(), text.as_bytes());
    }
    assert_eq!(fs::read(&manifest).unwrap(), TOML.as_bytes());
    manifest
}

fn build_args(manifest: &Path, executable: &Path) -> Vec<OsString> {
    vec![
        "--project".into(),
        manifest.as_os_str().into(),
        "--entry".into(),
        "main".into(),
        "-o".into(),
        executable.as_os_str().into(),
    ]
}

fn check_project(manifest: &Path) -> crate::format::CommandOutput {
    crate::check_command::execute(
        &["--project".into(), manifest.as_os_str().into()],
        MessageFormat::Human,
    )
}

// No admission is presumed from the prior b516 private pipeline PASS.
// This actual ordinary check/build/native selector is deliberately ignored
// until the separate public production contract is physically verified.
#[test]
#[ignore = "CF-X03 exact ordinary Project acceptance pending actual public implementation"]
fn cf_x03_factory_pair_actual_ordinary_project_same_object() {
    for (bytes, len, expected) in [
        (
            MAIN.as_bytes(),
            356,
            "a3a1218e037029c4f74535076c100b28f104b335633ec12924e0ef7a1674b171",
        ),
        (
            SINK.as_bytes(),
            168,
            "47fc1b30c398db5972954b048f9215a05550ca5e2981a11dffd517d9e7bd163a",
        ),
        (
            TOML.as_bytes(),
            115,
            "4d8834f2c1efa56cba69ffc30d4bb98505f967b9e92ddc18f0c202aca121848c",
        ),
        (
            SINGLE.as_bytes(),
            524,
            "b00bbeae2962cae9bbb1f68616cff5a297c70e26769a0e4d5aeb869ef9ead8e8",
        ),
        (
            EXPECTED,
            77,
            "cda9eab37e4564debd41dec6d0742e5f3f16b1a0aed513656c363782343e7e2a",
        ),
    ] {
        assert_eq!(bytes.len(), len);
        assert_eq!(sha(bytes), expected);
    }
    let directory = FixtureDirectory::create(fixture());
    let manifest = write_project(&directory, MAIN, SINK);
    let executable = directory.join("program");
    let checked = check_project(&manifest);
    assert_eq!(
        checked.status, 0,
        "actual ordinary check: {:?}",
        checked.stderr
    );
    assert!(checked.stderr.is_empty());
    let (built, receipt) =
        observe_cf_x03_build(&build_args(&manifest, &executable), MessageFormat::Human);
    assert_eq!(built.status, 0, "actual ordinary build: {:?}", built.stderr);
    assert!(built.stdout.is_empty() && built.stderr.is_empty());
    let receipt = receipt.expect("actual same-object Project build receipt");
    assert_eq!(receipt.manifest, manifest);
    assert_eq!(receipt.executable, executable);
    assert_eq!(receipt.selector, ["main"]);
    assert_eq!(receipt.admission, ProjectAdmission::PreparedResource);
    assert_eq!(receipt.entry_source_text, MAIN);
    assert!(!receipt.object_bytes.is_empty() && !receipt.published_bytes.is_empty());
    assert_ne!(receipt.object_identity, receipt.published_identity);
    receipt.verify_object_bytes(&receipt.object_bytes).unwrap();
    let mut wrong = receipt.object_bytes.clone();
    wrong[0] ^= 1;
    assert!(receipt.verify_object_bytes(&wrong).is_err());
    let copy = directory.join("not-actual-executable");
    fs::write(&copy, &receipt.published_bytes).unwrap();
    assert!(receipt.verify_executable(&copy).is_err());
    receipt.verify_executable(&executable).unwrap();
    let actual = reduce(&receipt.codegen, actual_rows(&receipt.codegen)).unwrap();

    let source = |path: &str, text: &str| {
        let [row] = receipt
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
            panic!("one actual source {path}");
        };
        row
    };
    let main_source = source("Main.ko", MAIN);
    let sibling = source("Sink.ko", SINK);
    assert_eq!(main_source.source_id, receipt.entry_source);
    assert_eq!(main_source.source_unit, receipt.entry_source_unit);
    assert_ne!(main_source.source_id, sibling.source_id);
    assert_ne!(main_source.source_unit, sibling.source_unit);
    let actor = |source: &lang_codegen::project_route_observation::SourceReceipt, marker: &str| {
        assert_eq!(source.text.matches(marker).count(), 1);
        let start = source.text.find(marker).unwrap();
        let [row] = receipt
            .codegen
            .functions
            .iter()
            .filter(|row| {
                !row.synthetic_origin
                    && row.origin.source_id() == source.source_id
                    && row.origin.start() == start
                    && row.origin.end() <= source.text.len()
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual source-qualified actor {marker}");
        };
        let evidence = row.source.as_ref().expect("actual checked source identity");
        assert_eq!(evidence.source_unit, source.source_unit);
        assert_eq!(evidence.source_item.source_unit(), source.source_unit);
        assert_eq!(evidence.role, ProjectSourceRole::Ordinary);
        assert_eq!(evidence.owner_span, row.origin);
        assert_eq!(evidence.lowering_span, row.origin);
        assert!(matches!(
            evidence.callable,
            UnitCallableTarget::Declaration(_)
        ));
        assert_eq!(actual.by_id[&physical(row)], Route::Refine, "{marker}");
        row
    };
    let main = actor(main_source, "fun main(");
    assert_eq!(main.id, receipt.codegen.entry);
    assert_eq!(
        main.source.as_ref().unwrap().callable,
        UnitCallableTarget::Declaration(receipt.entry_declaration)
    );
    let work = actor(main_source, "fun work(");
    let factory = actor(sibling, "fun makeFirst(");
    let first = actor(sibling, "fun sinkFirst(");
    let second = actor(sibling, "fun sinkSecond(");
    // The b516 strict private physical run had six Refine actors,
    // including the authored Guard deinit. Do not infer deinit migration
    // from the native destructor output alone.
    let deinit_body = "deinit() { println(this.label) }";
    assert_eq!(MAIN.matches(deinit_body).count(), 1);
    let begin = MAIN.find(deinit_body).unwrap();
    let [deinit] = receipt
        .codegen
        .functions
        .iter()
        .filter(|row| {
            !row.synthetic_origin
                && row.origin.source_id() == main_source.source_id
                && row.origin.start() == begin
                && row.origin.end() == begin + deinit_body.len()
                && row.source.as_ref().is_some_and(|identity| {
                    identity.source_unit == main_source.source_unit
                        && identity.role == ProjectSourceRole::Deinit
                })
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one exact actual authored Guard deinit");
    };
    let deinit_source = deinit.source.as_ref().unwrap();
    assert_eq!(
        deinit_source.source_item.source_unit(),
        main_source.source_unit
    );
    assert_eq!(
        deinit_source.owner_root.source_unit(),
        main_source.source_unit
    );
    assert_eq!(deinit_source.owner_span, deinit.origin);
    assert_eq!(deinit_source.lowering_span, deinit.origin);
    assert!(matches!(
        deinit_source.callable,
        UnitCallableTarget::Declaration(_)
    ));
    assert!(deinit_source.type_arguments.is_empty() && deinit_source.static_self.is_none());
    assert!(deinit_source.callable_arguments.is_empty() && deinit_source.lambda.is_none());
    assert_eq!(actual.by_id[&physical(deinit)], Route::Refine);
    // The same-object observer records actual FunctionId operands only.
    // A Drop invokes deinit through the registered owner layout, not a
    // DirectCall callee. Do not fabricate incoming destructor call edges.
    // The independent CG checked_pair oracle must verify physical Drops
    // and the actual deinitializer association on the ordinary candidate.
    assert!(
        deinit.incoming.is_empty(),
        "unexpected explicit incoming function operand"
    );
    let actors = [main, work, factory, first, second, deinit];
    assert_eq!(
        actors
            .into_iter()
            .map(physical)
            .collect::<BTreeSet<_>>()
            .len(),
        6
    );
    assert_eq!(
        actors
            .into_iter()
            .map(|row| row.source.as_ref().unwrap().callable)
            .collect::<BTreeSet<_>>()
            .len(),
        6
    );
    assert_eq!(
        receipt
            .codegen
            .functions
            .iter()
            .filter(|row| {
                !row.synthetic_origin
                    && [main_source.source_id, sibling.source_id].contains(&row.origin.source_id())
            })
            .map(physical)
            .collect::<BTreeSet<_>>(),
        actors.into_iter().map(physical).collect::<BTreeSet<_>>(),
        "the exact authored two-source actor registry must not hide an extra route"
    );
    for (row, call) in [
        (factory, "makeFirst()"),
        (first, "sinkFirst(first)"),
        (second, "sinkSecond(second)"),
    ] {
        let [edge] = row.incoming.as_slice() else {
            panic!("one real call {call}");
        };
        assert_eq!(edge.caller, work.id);
        assert_eq!(edge.role, IncomingRole::DirectCall);
        assert_eq!(edge.origin.source_id(), main_source.source_id);
        assert_eq!(MAIN.matches(call).count(), 1);
        let start = MAIN.find(call).unwrap();
        assert_eq!(
            (edge.origin.start(), edge.origin.end()),
            (start, start + call.len())
        );
    }
    assert_eq!(work.incoming.len(), 2);
    for call in ["work(false)", "work(true)"] {
        let start = MAIN.find(call).unwrap();
        assert_eq!(
            work.incoming
                .iter()
                .filter(|edge| edge.caller == main.id
                    && edge.role == IncomingRole::DirectCall
                    && edge.origin.source_id() == main_source.source_id
                    && (edge.origin.start(), edge.origin.end()) == (start, start + call.len()))
                .count(),
            1
        );
    }
    let output = Command::new(&executable)
        .current_dir(&directory.0)
        .output()
        .unwrap();
    receipt.verify_executable(&executable).unwrap();
    assert_eq!(output.status.code(), Some(0));
    assert!(output.stderr.is_empty());
    assert_eq!(output.stdout, EXPECTED);
    println!(
        "CF-X03 actual ordinary same-object routes={:?} object={:?} native={:?} stdout={} exit=0",
        actual.counts,
        receipt.object_identity,
        receipt.published_identity,
        output.stdout.len()
    );
}

fn no_artifacts(directory: &FixtureDirectory, executable: &Path) {
    assert!(!executable.exists());
    assert!(!directory.join("program.dSYM").exists());
    assert!(fs::read_dir(&directory.0).unwrap().all(|entry| {
        !entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .contains(".kovenc-")
    }));
}

fn assert_rejected(output: crate::format::CommandOutput, expected: &str) {
    assert_ne!(output.status, 0, "unexpected success: {:?}", output.stdout);
    assert!(output.stdout.is_empty(), "{:?}", output.stdout);
    assert!(
        String::from_utf8_lossy(&output.stderr).contains(expected),
        "unexpected rejection status={} stderr={:?}",
        output.status,
        output.stderr
    );
}

fn alternate_checked(
    output: crate::format::CommandOutput,
    directory: &FixtureDirectory,
    executable: &Path,
) {
    assert_eq!(output.status, 0, "{:?}", output.stderr);
    assert!(output.stdout.is_empty() && output.stderr.is_empty());
    no_artifacts(directory, executable);
}

fn alternate_built(
    args: &[OsString],
    roots: &[&str],
    directory: &FixtureDirectory,
    executable: &Path,
) {
    let (built, authority) =
        crate::unit_build::route_observation::observe_cf_x03_neighbor_build(args, roots);
    assert_eq!(built.status, 0, "{:?}", built.stderr);
    assert!(built.stdout.is_empty() && built.stderr.is_empty());
    authority.expect("actual distinct Basic conditional owner authority, not prepared CF");
    let before = fs::read(executable).unwrap();
    assert!(!before.is_empty());
    let output = Command::new(executable)
        .current_dir(&directory.0)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0));
    assert!(output.stderr.is_empty());
    assert_eq!(output.stdout, EXPECTED);
    assert_eq!(fs::read(executable).unwrap(), before);
    assert!(fs::read_dir(&directory.0).unwrap().all(|entry| {
        !entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .contains(".kovenc-")
    }));
}

#[test]
#[ignore = "CF-X03 alternate V1 authority and moved-root controls"]
fn cf_x03_factory_pair_retains_single_and_project_negative_boundaries() {
    let single = FixtureDirectory::create(Case {
        name: "cf-x03-single",
        ..fixture()
    });
    let path = single.join("main.ko");
    fs::write(&path, SINGLE).unwrap();
    assert_eq!(fs::read(&path).unwrap(), SINGLE.as_bytes());
    let exe = single.join("program");
    alternate_checked(
        crate::check_command::execute(&[path.as_os_str().into()], MessageFormat::Human),
        &single,
        &exe,
    );
    alternate_built(
        &[
            path.as_os_str().into(),
            "--entry".into(),
            "main".into(),
            "-o".into(),
            exe.as_os_str().into(),
        ],
        &[SINGLE],
        &single,
        &exe,
    );

    let second = MAIN.replacen(
        "val second = Guard(\"second\")",
        "val second = makeSecond()",
        1,
    );
    assert_ne!(second, MAIN);
    let second_sink = format!("{SINK}fun makeSecond(): Guard = Guard(\"second\")\n");
    let block = SINK.replacen("= Guard(\"first\")", "{ return Guard(\"first\") }", 1);
    assert_ne!(block, SINK);
    for (name, main, sink, third, expected) in [
        ("cf-x03-third", MAIN.to_owned(), SINK.to_owned(), true, None),
        ("cf-x03-second-factory", second, second_sink, false, None),
        ("cf-x03-block", MAIN.to_owned(), block, false, None),
        (
            "cf-x03-moved-first",
            MAIN.replacen("println(\"join\")", "sinkFirst(first)", 1),
            SINK.to_owned(),
            false,
            Some("L0131"),
        ),
        (
            "cf-x03-moved-second",
            MAIN.replacen("println(\"join\")", "sinkSecond(second)", 1),
            SINK.to_owned(),
            false,
            Some("L0131"),
        ),
    ] {
        let directory = FixtureDirectory::create(Case { name, ..fixture() });
        let manifest = write_project(&directory, &main, &sink);
        if third {
            fs::write(
                directory.join("src/Unrelated.ko"),
                "fun unrelated(): Unit {}\n",
            )
            .unwrap();
        }
        let exe = directory.join("program");
        let checked = check_project(&manifest);
        if let Some(expected) = expected {
            assert_rejected(checked, expected);
            no_artifacts(&directory, &exe);
            assert_rejected(
                crate::native_command::execute_build(
                    &build_args(&manifest, &exe),
                    MessageFormat::Human,
                ),
                expected,
            );
            no_artifacts(&directory, &exe);
        } else {
            alternate_checked(checked, &directory, &exe);
            let mut roots = vec![main.as_str(), sink.as_str()];
            if third {
                roots.push("fun unrelated(): Unit {}\n");
            }
            alternate_built(&build_args(&manifest, &exe), &roots, &directory, &exe);
        }
    }
}
