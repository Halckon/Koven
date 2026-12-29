//! CF-X04: exact multi-source early-return support already observed by raw
//! native probes. This test attributes the same emitted Project object, not
//! a separate forced lowering or an inferred route.
use super::*;
use crate::project_route_observation::observe_cf_x04_build;
use sha2::{Digest, Sha256};
use std::path::Path;

const MAIN: &str = include_str!("cf_x04/Main.ko.in");
const FIRST: &str = include_str!("cf_x04/SinkFirst.ko.in");
const SECOND: &str = include_str!("cf_x04/SinkSecond.ko.in");
const TOML: &str = include_str!("cf_x04/project.toml.in");
const EXPECTED: &[u8] = include_bytes!("cf_x04/expected.stdout.in");

fn sha(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn write_project(directory: &FixtureDirectory, main: &str) -> PathBuf {
    let manifest = directory.join("project.toml");
    fs::create_dir(directory.join("src")).unwrap();
    fs::write(&manifest, TOML).unwrap();
    for (name, text) in [
        ("Main.ko", main),
        ("SinkFirst.ko", FIRST),
        ("SinkSecond.ko", SECOND),
    ] {
        let path = directory.join(&format!("src/{name}"));
        fs::write(&path, text).unwrap();
        assert_eq!(fs::read(path).unwrap(), text.as_bytes());
    }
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

#[test]
#[ignore = "CF-X04 actual sibling early Return same-object Project observation"]
fn cf_x04_early_return_observes_actual_sibling_project() {
    for (text, expected) in [
        (
            MAIN,
            "c50f1e9c9cb0ec94ce40e93a517e0f98194fd25694b12f3d6aa9d22fdacc3cb2",
        ),
        (
            FIRST,
            "2b9aed0c5e8174c8365a25a2e79b9e3bb5c5365490f8e3a0a8f5f766bab69dfb",
        ),
        (
            SECOND,
            "29230149c3260f3f0ae113ad5e00c0fcea645cbecbd8ddfc534361ebc778cb18",
        ),
        (
            TOML,
            "4d8834f2c1efa56cba69ffc30d4bb98505f967b9e92ddc18f0c202aca121848c",
        ),
    ] {
        assert_eq!(sha(text.as_bytes()), expected);
    }
    assert_eq!(
        sha(EXPECTED),
        "a5fbbd65f1dc151f88e9d19128abc3a0e9fea3d2111b0cde18038916ddaf2ae2"
    );
    let case = Case {
        name: "cf-x04-early-return",
        original: MAIN.as_bytes(),
        expected: EXPECTED,
    };
    let directory = FixtureDirectory::create(case);
    let manifest = write_project(&directory, MAIN);
    let executable = directory.join("program");
    let (built, receipt) =
        observe_cf_x04_build(&build_args(&manifest, &executable), MessageFormat::Human);
    assert_eq!(built.status, 0, "{:?}", built.stderr);
    assert!(built.stdout.is_empty() && built.stderr.is_empty());
    let receipt = receipt.expect("actual Project build receipt");
    assert_eq!(receipt.manifest, manifest);
    assert_eq!(receipt.executable, executable);
    assert_eq!(receipt.selector, ["main"]);
    assert_eq!(receipt.entry_source_text, MAIN);
    assert!(!receipt.object_bytes.is_empty() && !receipt.published_bytes.is_empty());
    assert_ne!(receipt.object_identity, receipt.published_identity);
    receipt.verify_object_bytes(&receipt.object_bytes).unwrap();
    let mut wrong = receipt.object_bytes.clone();
    wrong[0] ^= 1;
    assert!(receipt.verify_object_bytes(&wrong).is_err());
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
    let caller = source("Main.ko", MAIN);
    let first = source("SinkFirst.ko", FIRST);
    let second = source("SinkSecond.ko", SECOND);
    assert_eq!(caller.source_id, receipt.entry_source);
    assert_eq!(caller.source_unit, receipt.entry_source_unit);
    assert_ne!(first.source_unit, second.source_unit);
    assert!(![first.source_unit, second.source_unit].contains(&caller.source_unit));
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
        if let Some(evidence) = row.source.as_ref() {
            assert_eq!(evidence.source_unit, source.source_unit);
            assert_eq!(evidence.source_item.source_unit(), source.source_unit);
            assert_eq!(evidence.role, ProjectSourceRole::Ordinary);
            assert_eq!(evidence.owner_span, row.origin);
            assert_eq!(evidence.lowering_span, row.origin);
            assert!(matches!(
                evidence.callable,
                UnitCallableTarget::Declaration(_)
            ));
        } else {
            assert_eq!(actual.by_id[&physical(row)], Route::Unclassified);
        }
        row
    };
    let work = actor(caller, "fun work(");
    let main = actor(caller, "fun main(");
    let sinks = [
        actor(first, "fun sinkFirst("),
        actor(second, "fun sinkSecond("),
    ];
    assert_eq!(main.id, receipt.codegen.entry);
    assert_eq!(
        [work, main, sinks[0], sinks[1]]
            .into_iter()
            .map(physical)
            .collect::<BTreeSet<_>>()
            .len(),
        4
    );
    for (row, call) in sinks
        .into_iter()
        .zip(["sinkFirst(first)", "sinkSecond(second)"])
    {
        let [edge] = row.incoming.as_slice() else {
            panic!("exact one sibling call {call}")
        };
        assert_eq!(edge.caller, work.id);
        assert_eq!(edge.role, IncomingRole::DirectCall);
        assert_eq!(edge.origin.source_id(), caller.source_id);
        let start = MAIN.find(call).unwrap();
        assert_eq!(
            (edge.origin.start(), edge.origin.end()),
            (start, start + call.len())
        );
    }
    for row in &receipt.codegen.functions {
        println!(
            "CF-X04 actual id={:?} name={} route={:?} source={:?} incoming={:?}",
            physical(row),
            row.name,
            actual.by_id[&physical(row)],
            row.source,
            row.incoming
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
        "CF-X04 actual same-object admission={:?} routes={:?} object={} native={} stdout={} physical cleanup requires separate SSA selector",
        receipt.admission,
        actual.counts,
        receipt.object_bytes.len(),
        receipt.published_bytes.len(),
        output.stdout.len()
    );

    // The raw dual-entry negatives remain ordinary source diagnostics.
    for (name, old, new) in [
        (
            "true",
            "sinkFirst(first); return",
            "sinkFirst(first); sinkFirst(first); return",
        ),
        ("false", "println(\"join\")", "sinkSecond(second)"),
    ] {
        assert_eq!(MAIN.matches(old).count(), 1);
        let changed = MAIN.replacen(old, new, 1);
        assert_eq!(
            sha(changed.as_bytes()),
            if name == "true" {
                "ff84c1bbec155ff9cb7126f6ac0aaee37734628af5f95c6cdfa7d338ff6a04f8"
            } else {
                "06b5df25c34cfef98d2a70dc5fbf6a3bee0ccb226204b2aeae93b9cb35a486ec"
            }
        );
        let negative = FixtureDirectory::create(Case { name, ..case });
        let manifest = write_project(&negative, &changed);
        let exe = negative.join("program");
        let checked = crate::check_command::execute(
            &["--project".into(), manifest.as_os_str().into()],
            MessageFormat::Human,
        );
        let built = crate::native_command::execute_build(
            &build_args(&manifest, &exe),
            MessageFormat::Human,
        );
        for result in [checked, built] {
            assert_eq!(result.status, 1);
            assert!(String::from_utf8_lossy(&result.stderr).contains("L0131"));
        }
        assert!(!exe.exists());
        assert!(!negative.join("program.dSYM").exists());
        assert!(fs::read_dir(&negative.0).unwrap().all(|entry| {
            !entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .contains(".kovenc-")
        }));
    }
}
