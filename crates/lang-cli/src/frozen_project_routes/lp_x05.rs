//! Strict actual public entry gate for the approved LP-X05 narrow nested Break.
use super::*;
use sha2::{Digest, Sha256};
use std::path::Path;

const ORIGINAL: &str = include_str!(
    "../../../../conformance/refine-extended/pending/lp01_two_invariant_outer_fresh_carrier.ko"
);
const ANCHOR: &str = "        i = i + 1\n";
const INSERT: &str = "        while (i < 5) { println(\"inner\"); break }\n";
const EXPECTED:&[u8]=b"retain\ninner\nfallthrough\ndrop 0\ntransfer\ndrop 1\ninner\nfallthrough\nretain\ninner\njump\ndrop 2\ntransfer\ndrop 3\ninner\nfallthrough\nboth outer owners still live\nread\ndrop older\nread\ndrop younger\ndone\ndrop younger\ndrop older\n";

fn sha(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}
fn run_if_admitted(
    directory: &FixtureDirectory,
    executable: &Path,
    layout: &str,
    checked: &crate::CommandOutput,
    built: &crate::CommandOutput,
) {
    println!(
        "LP-X05 {layout}/check status={} stdout={:?} stderr={:?}",
        checked.status,
        String::from_utf8_lossy(&checked.stdout),
        String::from_utf8_lossy(&checked.stderr)
    );
    println!(
        "LP-X05 {layout}/build status={} artifact={} stdout={:?} stderr={:?}",
        built.status,
        executable.exists(),
        String::from_utf8_lossy(&built.stdout),
        String::from_utf8_lossy(&built.stderr)
    );
    assert_eq!(executable.exists(), built.status == 0);
    assert!(fs::read_dir(&directory.0).unwrap().all(|row| {
        !row.unwrap()
            .file_name()
            .to_string_lossy()
            .contains(".kovenc-")
    }));
    assert_eq!(
        (checked.status, built.status),
        (0, 0),
        "actual {layout} public admission"
    );
    assert!(
        checked.stdout.is_empty()
            && checked.stderr.is_empty()
            && built.stdout.is_empty()
            && built.stderr.is_empty()
    );
    let actual = Command::new(executable)
        .current_dir(&directory.0)
        .output()
        .unwrap();
    println!(
        "LP-X05 {layout}/native status={:?} stdout={:?} stderr={:?}",
        actual.status.code(),
        String::from_utf8_lossy(&actual.stdout),
        String::from_utf8_lossy(&actual.stderr)
    );
    assert_eq!(actual.status.code(), Some(0));
    assert!(actual.stderr.is_empty());
    assert_eq!(
        actual.stdout, EXPECTED,
        "nearest-loop Break, per-round retirement and lexical outer retirement"
    );
}

#[test]
#[ignore = "LP-X05 exact prepared same-source nested Break and outer Continue"]
fn lp_x05_nested_break_and_outer_continue_actual_public_entries() {
    assert_eq!(
        sha(ORIGINAL.as_bytes()),
        "cf150d034cdad840f398aecb6346425e20071ce0d7ebebdca6ee4a6eedea2d3d"
    );
    assert_eq!(ORIGINAL.matches(ANCHOR).count(), 1);
    let original = ORIGINAL.replacen(ANCHOR, &format!("{ANCHOR}{INSERT}"), 1);
    assert_eq!(original.replacen(INSERT, "", 1), ORIGINAL);
    assert_eq!(
        sha(original.as_bytes()),
        "acde768e5a791e8a46ecfaa07fe917519759ec0ca111f2b77754fea8143143a5"
    );
    assert_eq!(
        sha(EXPECTED),
        "b518b3ddd3a79c82c93dd60efebc7985cf815ffe12a5b846e5a2937e5071d4df"
    );
    let project_source = [HEADER, original.as_bytes()].concat();
    assert_eq!(
        sha(&project_source),
        "f2f2cd6621fcee1ab99a3ac3fb23e718338483ae5d55a91c1f99d243948ef1c4"
    );
    let case = Case {
        name: "lp-x05-nested-break",
        original: original.as_bytes(),
        expected: EXPECTED,
    };
    let single = FixtureDirectory::create(case);
    let single_source = single.join("single.ko");
    let single_exe = single.join("program");
    fs::write(&single_source, &original).unwrap();
    assert_eq!(fs::read(&single_source).unwrap(), original.as_bytes());
    let checked = crate::check_command::execute(
        &[single_source.as_os_str().to_owned()],
        MessageFormat::Human,
    );
    let built = crate::native_command::execute_build(
        &[
            single_source.as_os_str().to_owned(),
            OsString::from("-o"),
            single_exe.as_os_str().to_owned(),
        ],
        MessageFormat::Human,
    );
    run_if_admitted(&single, &single_exe, "single", &checked, &built);

    let project = FixtureDirectory::create(case);
    let manifest = project.join("project.toml");
    let user = project.join(USER_PATH);
    let executable = project.join("program");
    fs::create_dir_all(user.parent().unwrap()).unwrap();
    fs::write(&manifest, MANIFEST).unwrap();
    fs::write(&user, &project_source).unwrap();
    assert_eq!(fs::read(&user).unwrap(), project_source);
    let checked = crate::check_command::execute(
        &[OsString::from("--project"), manifest.as_os_str().to_owned()],
        MessageFormat::Human,
    );
    let (built, observed) = observe_build(
        &[
            OsString::from("--project"),
            manifest.as_os_str().to_owned(),
            OsString::from("--entry"),
            OsString::from(ENTRY),
            OsString::from("-o"),
            executable.as_os_str().to_owned(),
        ],
        MessageFormat::Human,
    );
    assert_eq!(
        (checked.status, built.status),
        (0, 0),
        "actual same-object Project admission"
    );
    let receipt =
        observed.expect("actual successful Project build must have its same-object observation");
    receipt.verify_object_bytes(&receipt.object_bytes).unwrap();
    receipt.verify_executable(&executable).unwrap();
    assert_actual_entry(&receipt, &project_source);
    let actual = reduce(&receipt.codegen, actual_rows(&receipt.codegen)).unwrap();
    let work_start = HEADER.len() + original.find("fun work()").unwrap();
    let work_end = HEADER.len() + original.find("\nfun main(): Unit {").unwrap();
    assert_eq!((work_start, work_end), (209, 732));
    let [work] = receipt
        .codegen
        .functions
        .iter()
        .filter(|row| {
            !row.synthetic_origin
                && row.origin.source_id() == receipt.entry_source
                && (row.origin.start(), row.origin.end()) == (work_start, work_end)
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("exact original work body");
    };
    let [incoming] = work.incoming.as_slice() else {
        panic!("one actual direct entry call");
    };
    assert_eq!(incoming.caller, receipt.codegen.entry);
    assert_eq!(incoming.role, IncomingRole::DirectCall);
    assert_eq!(incoming.origin.source_id(), receipt.entry_source);
    let call_start = HEADER.len() + original.rfind("work()").unwrap();
    assert_eq!(call_start, 752);
    assert_eq!(
        (incoming.origin.start(), incoming.origin.end()),
        (call_start, call_start + "work()".len())
    );
    assert_eq!(receipt.admission, ProjectAdmission::PreparedMixedLoop);
    {
        let source = work
            .source
            .as_ref()
            .expect("actual authored work source receipt");
        assert_eq!(source.source_unit, receipt.entry_source_unit);
        assert_eq!(source.owner_span, work.origin);
        assert_eq!(source.lowering_span, work.origin);
        assert_eq!(source.source_item, source.owner_root);
        assert_eq!(source.role, ProjectSourceRole::Ordinary);
        assert!(
            source.lambda.is_none()
                && source.type_arguments.is_empty()
                && source.static_self.is_none()
                && source.callable_arguments.is_empty()
        );
        assert!(
            matches!(source.callable,UnitCallableTarget::Declaration(declaration) if declaration!=receipt.entry_declaration)
        );
    }
    println!(
        "LP-X05 actual admission={:?} inventory={:?} work source={:?} route={:?} classification={:?}",
        receipt.admission,
        actual.counts,
        work.source,
        work.route,
        actual.by_id[&physical(work)]
    );
    run_if_admitted(&project, &executable, "project", &checked, &built);
    receipt.verify_executable(&executable).unwrap();
    assert_eq!(
        (work.route, actual.by_id[&physical(work)]),
        (ProjectRoute::Refine, Route::Refine)
    );
}
