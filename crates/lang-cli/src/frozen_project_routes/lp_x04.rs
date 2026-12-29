//! Strict actual public entry gate for the separately approved LP-X04
//! invariant + two current-round owners, authored Continue or bare Break.
use super::*;
use sha2::{Digest, Sha256};
use std::path::Path;

const ORIGINAL: &str =
    include_str!("../../../../conformance/refine-extended/pending/lp01_three_same_round_roots.ko");
const EXPECTED: &[u8] = b"callback\ndrop 0\nfallthrough\npeer 0\ndrop 0\ntransfer\ndrop 1\nfallthrough\npeer 1\ncallback\ndrop 2\njump\npeer 2\ndrop 2\ntransfer\ndrop 3\nfallthrough\npeer 3\ncallback\nolder 0\ndone\nolder 0\noutside\n";

fn source() -> String {
    // Verbatim same four changes as the actual FE test
    // an_outer_owner_is_not_a_third_same_round_resource, not a new shape.
    let inside = "        val older = Guard(\"older ${i}\")\n";
    let header = "    while (i < 4) {\n";
    let after = "    println(\"done\")\n";
    for fragment in [inside, header, after, "i >= 3"] {
        assert_eq!(ORIGINAL.matches(fragment).count(), 1);
    }
    ORIGINAL
        .replace(inside, "")
        .replace(
            header,
            &format!("    val older = Guard(\"older ${{i}}\")\n{header}"),
        )
        .replace(after, &format!("    show(older)\n{after}"))
        .replace("i >= 3", "i == 3")
}

fn sha(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn no_temporary_output(root: &Path) {
    assert!(fs::read_dir(root).unwrap().all(|entry| {
        !entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .contains(".kovenc-")
    }));
}

fn native(directory: &FixtureDirectory, executable: &Path, layout: &str, expected: &[u8]) {
    let output = Command::new(executable)
        .current_dir(&directory.0)
        .output()
        .unwrap();
    println!(
        "LP-X04 {layout}/native status={:?} stdout={:?} stderr={:?}",
        output.status.code(),
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(output.status.code(), Some(0));
    assert!(output.stderr.is_empty());
    assert_eq!(
        output.stdout, expected,
        "each current generation and lexical outer must retire once"
    );
}

#[test]
#[ignore = "LP-X04 actual public entries and same-object Project route"]
fn lp_x04_original_outer_and_two_fresh_continue_actual_entries() {
    assert_actual_entries(false);
}

#[test]
#[ignore = "LP-X04 exact bare Break actual public entries and same-object Project route"]
fn lp_x04_original_outer_and_two_fresh_break_actual_entries() {
    assert_actual_entries(true);
}

fn assert_actual_entries(is_break: bool) {
    let original = source();
    assert_eq!(
        sha(ORIGINAL.as_bytes()),
        "ae0990dac15ce217f22673764aa233075a1bf6955101ce2edc8d0fee50dcb6c4"
    );
    assert_eq!(
        sha(original.as_bytes()),
        "67588d5f884987d4b773665fa09e19d197269ff5f5509ed9d25b3d80f7bf8360"
    );
    assert_eq!(original.matches("continue").count(), 1);
    assert_eq!(original.matches("val older =").count(), 1);
    assert_eq!(original.matches("show(older)").count(), 1);
    let (original, expected, name) = if is_break {
        const BREAK_EXPECTED: &[u8] = b"callback\ndrop 0\nfallthrough\npeer 0\ndrop 0\ntransfer\ndrop 1\nfallthrough\npeer 1\ncallback\ndrop 2\njump\npeer 2\ndrop 2\ncallback\nolder 0\ndone\nolder 0\noutside\n";
        let changed = original.replacen("continue", "break", 1);
        assert_eq!(
            sha(changed.as_bytes()),
            "60f2005179adac7644ba421cf5467e9c43dc18f25d5a4804bb404946be3dbcc2"
        );
        assert_eq!(
            sha(BREAK_EXPECTED),
            "30e410441b09d41b662dd22b25b60c22f994dc8dd364776983d10230874c60dd"
        );
        (
            changed,
            BREAK_EXPECTED,
            "lp-x04-one-invariant-two-fresh-break",
        )
    } else {
        (original, EXPECTED, "lp-x04-one-invariant-two-fresh")
    };
    let project_source = [HEADER, original.as_bytes()].concat();
    assert_eq!(
        sha(&project_source),
        if is_break {
            "10d0bb50c3ab18ad6d3572cddeccdd49dcc7e4a8050c10d2ba3d2285d37a65f1"
        } else {
            "adf18743c59a82912a62a93ca8d8a8bac293619308f6e0ac9a7192c848f9a106"
        }
    );
    let case = Case {
        name,
        original: original.as_bytes(),
        expected,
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
    println!(
        "LP-X04 single/check status={} stdout={:?} stderr={:?}",
        checked.status,
        String::from_utf8_lossy(&checked.stdout),
        String::from_utf8_lossy(&checked.stderr)
    );
    println!(
        "LP-X04 single/build status={} artifact={} stdout={:?} stderr={:?}",
        built.status,
        single_exe.exists(),
        String::from_utf8_lossy(&built.stdout),
        String::from_utf8_lossy(&built.stderr)
    );
    assert_eq!(single_exe.exists(), built.status == 0);
    no_temporary_output(&single.0);
    assert_eq!((checked.status, built.status), (0, 0));
    assert!(
        checked.stdout.is_empty()
            && checked.stderr.is_empty()
            && built.stdout.is_empty()
            && built.stderr.is_empty()
    );
    native(&single, &single_exe, "single", expected);

    // The existing same-object observer has an actual sole-root capability.
    // Package this same authored document in Project rather than fake a
    // split-source route: the original FE source was one document as well.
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
    println!(
        "LP-X04 project/check status={} stdout={:?} stderr={:?}",
        checked.status,
        String::from_utf8_lossy(&checked.stdout),
        String::from_utf8_lossy(&checked.stderr)
    );
    println!(
        "LP-X04 project/build status={} artifact={} stdout={:?} stderr={:?}",
        built.status,
        executable.exists(),
        String::from_utf8_lossy(&built.stdout),
        String::from_utf8_lossy(&built.stderr)
    );
    assert_eq!(executable.exists(), built.status == 0);
    no_temporary_output(&project.0);
    assert_eq!((checked.status, built.status), (0, 0));
    let receipt = observed.expect("exact actual build and same-object publication receipt");
    receipt.verify_object_bytes(&receipt.object_bytes).unwrap();
    assert_actual_entry(&receipt, &project_source);
    let actual = reduce(&receipt.codegen, actual_rows(&receipt.codegen)).unwrap();
    println!(
        "LP-X04 project/admission={:?} inventory={:?}",
        receipt.admission, actual.counts
    );
    // Authenticate the exact authored body and its real incoming edge in
    // this same PreparedMixedLoop emission. A proxy with the same start
    // offset, or identical stdout via Compatibility, cannot stand in.
    assert_eq!(receipt.admission, ProjectAdmission::PreparedMixedLoop);
    let work_start = HEADER.len() + original.find("fun work(").unwrap();
    let work_end = HEADER.len() + original.find("\nfun main(): Unit {").unwrap();
    assert_eq!(
        (work_start, work_end),
        (272, if is_break { 695 } else { 698 })
    );
    assert_eq!(
        &project_source[work_start..work_start + "fun work(".len()],
        b"fun work("
    );
    assert_eq!(project_source[work_end - 1], b'}');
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
        panic!("exact authored work route");
    };
    let evidence = work.source.as_ref().expect("actual work source plan");
    assert_eq!(evidence.source_unit, receipt.entry_source_unit);
    assert_eq!(evidence.source_item, evidence.owner_root);
    assert_eq!(evidence.owner_span, work.origin);
    assert_eq!(evidence.lowering_span, work.origin);
    assert_eq!(evidence.role, ProjectSourceRole::Ordinary);
    assert!(
        evidence.lambda.is_none()
            && evidence.type_arguments.is_empty()
            && evidence.static_self.is_none()
            && evidence.callable_arguments.is_empty()
    );
    assert!(
        matches!(evidence.callable, UnitCallableTarget::Declaration(declaration)
        if declaration!=receipt.entry_declaration)
    );
    let [entry] = receipt
        .codegen
        .functions
        .iter()
        .filter(|row| row.id == receipt.codegen.entry)
        .collect::<Vec<_>>()[..]
    else {
        panic!("unique actual main entry");
    };
    let entry_source = entry.source.as_ref().expect("actual entry source identity");
    assert_eq!(
        entry_source.callable,
        UnitCallableTarget::Declaration(receipt.entry_declaration)
    );
    assert_ne!(entry_source.source_token, evidence.source_token);
    let [incoming] = work.incoming.as_slice() else {
        panic!("one actual incoming main direct call");
    };
    assert_eq!(incoming.caller, entry.id);
    assert_eq!(incoming.role, IncomingRole::DirectCall);
    assert_eq!(incoming.origin.source_id(), receipt.entry_source);
    let call_start = HEADER.len() + original.find("work(outside)").unwrap();
    assert_eq!(call_start, if is_break { 754 } else { 757 });
    assert_eq!(
        (incoming.origin.start(), incoming.origin.end()),
        (call_start, call_start + "work(outside)".len())
    );
    assert_eq!(
        (work.route, actual.by_id[&physical(work)]),
        (ProjectRoute::Refine, Route::Refine)
    );
    for row in &receipt.codegen.functions {
        println!(
            "LP-X04 project/function id={:?} name={} source={:?} origin={:?} route={:?} observed={:?} incoming={:?}",
            physical(row),
            row.name,
            row.source,
            row.origin,
            actual.by_id[&physical(row)],
            row.route,
            row.incoming
        );
    }
    receipt.verify_executable(&executable).unwrap();
    assert!(
        checked.stdout.is_empty()
            && checked.stderr.is_empty()
            && built.stdout.is_empty()
            && built.stderr.is_empty()
    );
    native(&project, &executable, "project", expected);
    receipt.verify_executable(&executable).unwrap();
}
