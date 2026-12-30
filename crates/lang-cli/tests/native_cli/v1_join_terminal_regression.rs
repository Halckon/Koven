//! Public native regression for the original V1-1502 and V1-1490 raw
//! programs and their previously working controls. No synthetic rewriting
//! of the source except the original package app wrapper for Project.
use super::*;
use std::process::Stdio;

struct Case {
    id: &'static str,
    project_name: &'static str,
    raw: &'static str,
    bytes: [usize; 2],
    fnv: [u64; 2],
    sha: [&'static str; 2],
    execution: Option<(i32, &'static [u8])>,
}
const CASES: [Case; 7] = [
    Case {
        id: "1502-result-minimal",
        project_name: "seek",
        raw: include_str!(
            "../../../lang-codegen/src/ssa/unit_lower/compatibility_census/canonical_std_graph/v1_result_join/minimal.ko.in"
        ),
        bytes: [121, 133],
        fnv: [0xaf4c2f2c7246eef4, 0xe7ca7ebf3fcca7a5],
        sha: [
            "9351b665b1f45dfd32d7efa9f890fa3489aa9651382cc7ef42e60e8c1fc5ee98",
            "7e80f105d6e59a2e74624568cdb84ef4b2120a3d4490b00a966388e7f8549c73",
        ],
        execution: None,
    },
    Case {
        id: "1502-result-direct",
        project_name: "seek",
        raw: include_str!(
            "../../../lang-codegen/src/ssa/unit_lower/compatibility_census/canonical_std_graph/v1_result_join/direct.ko.in"
        ),
        bytes: [217, 229],
        fnv: [0x923b4b6af376c24c, 0x818faad8adf3245d],
        sha: [
            "8e8b889ef6f1ee5682b793aec3da7abb8f33a018777cf8edd1db1465c6981367",
            "d374a86b716f95194f70762473e1f725bcc43c98816a999df998596d12e65b8f",
        ],
        execution: Some((0, b"e\n")),
    },
    Case {
        id: "1502-result-alternative",
        project_name: "seek",
        raw: include_str!(
            "../../../lang-codegen/src/ssa/unit_lower/compatibility_census/canonical_std_graph/v1_result_join/alternative.ko.in"
        ),
        bytes: [254, 266],
        fnv: [0x9d2e168fb364eaaa, 0x8b2f583099d79cb5],
        sha: [
            "141dbc0c47f16954a75f8e4b97c9b454380e0e890e7ba964321bb04bb3bf7ece",
            "97b5f7a926a885507365d19a45efe9a6bca1794fbfe386f9389591df4017e05c",
        ],
        execution: Some((0, b"e\n")),
    },
    Case {
        id: "1490-second_empty",
        project_name: "probe",
        raw: include_str!(
            "../../../lang-codegen/src/ssa/unit_lower/compatibility_census/canonical_std_graph/v1_string_terminal/second_empty.ko.in"
        ),
        bytes: [122, 134],
        fnv: [0xcd297b3d5a1e380b, 0xe2f5e400c5c69218],
        sha: [
            "fea2f10c448ed4854f51dc72523ec3c9da501c816e84f15660e293df3e321c39",
            "a543250bec636dfeceba98f77f03dc35f5e912c37b1e1215e9507fb804260712",
        ],
        execution: Some((2, b"")),
    },
    Case {
        id: "1490-order_swap",
        project_name: "probe",
        raw: include_str!(
            "../../../lang-codegen/src/ssa/unit_lower/compatibility_census/canonical_std_graph/v1_string_terminal/order_swap.ko.in"
        ),
        bytes: [122, 134],
        fnv: [0x8b257537a2386241, 0x6533d7c41af28d2a],
        sha: [
            "cd267727cafad10569ed55c54558f0787d5a29767326c6185250b7a06aacd40a",
            "69f2d21eb052a89dc57f98be3540431d58c39fa09470589638329bb452c81e4e",
        ],
        execution: Some((2, b"")),
    },
    Case {
        id: "1490-arg_last",
        project_name: "probe",
        raw: include_str!(
            "../../../lang-codegen/src/ssa/unit_lower/compatibility_census/canonical_std_graph/v1_string_terminal/arg_last.ko.in"
        ),
        bytes: [183, 195],
        fnv: [0x6488cbc6a01a4593, 0x6e6d672bde26c3da],
        sha: [
            "88df740f5fe9e51c995baf3a35cb20ef9cfee7ffe28adbfb8532f6312c2dd7af",
            "69d3f3ead8770732c249ebbff0688a42204105f32d9b3aee2fbe276e658e42df",
        ],
        execution: Some((2, b"xa\n")),
    },
    Case {
        id: "1490-bound_arg",
        project_name: "probe",
        raw: include_str!(
            "../../../lang-codegen/src/ssa/unit_lower/compatibility_census/canonical_std_graph/v1_string_terminal/bound_arg.ko.in"
        ),
        bytes: [207, 219],
        fnv: [0x63b0fb419b1f955f, 0x63f4fb19128a6eaa],
        sha: [
            "90af99922c79a117edbac1a8a11edfc4ad74e530c8c502676b25059469fdf8ef",
            "d6fd76682eb1ca080a77e66feab4c973ff81764d25b51be12947220f3e048f5e",
        ],
        execution: Some((2, b"xa\n")),
    },
];

fn fingerprint(text: &str) -> u64 {
    text.as_bytes()
        .iter()
        .fold(0xcbf29ce484222325, |hash, byte| {
            (hash ^ u64::from(*byte)).wrapping_mul(0x100000001b3)
        })
}

#[test]
fn v1_1502_original_result_join_checks_builds_and_preserves_output() {
    check_cases("1502-");
}

#[test]
fn v1_1490_original_string_terminal_checks_builds_and_preserves_exit() {
    check_cases("1490-");
}

fn check_cases(prefix: &str) {
    for case in CASES.iter().filter(|row| row.id.starts_with(prefix)) {
        let directory = TestDirectory::create();
        fs::create_dir_all(directory.join("src/app")).unwrap();
        let single = directory.join("single.ko");
        let project = directory.join("src/app/Main.ko");
        let manifest = directory.join("project.toml");
        let project_text = format!("package app\n{}", case.raw);
        fs::write(&single, case.raw).unwrap();
        fs::write(&project, &project_text).unwrap();
        fs::write(
            &manifest,
            format!(
                "schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\nname = \"{}\"\nsource-roots = [\"src\"]\n",
                case.project_name
            ),
        ).unwrap();
        for (layout, (label, source)) in [("single", &single), ("project", &project)]
            .into_iter()
            .enumerate()
        {
            let text = fs::read_to_string(source).unwrap();
            assert_eq!(text.len(), case.bytes[layout]);
            assert_eq!(fingerprint(&text), case.fnv[layout]);
            println!(
                "{} {label} source_bytes={} SHA256={}",
                case.id,
                text.len(),
                case.sha[layout]
            );
            let exe = directory.join(label);
            assert!(!exe.exists());
            let checked = if layout == 0 {
                run([OsStr::new("check"), single.as_os_str()])
            } else {
                run([
                    OsStr::new("check"),
                    OsStr::new("--project"),
                    manifest.as_os_str(),
                ])
            };
            assert_eq!(
                checked.status.code(),
                Some(0),
                "{} {label} check: {checked:?}",
                case.id
            );
            assert!(!exe.exists());
            let built = if layout == 0 {
                run([
                    OsStr::new("build"),
                    single.as_os_str(),
                    OsStr::new("-o"),
                    exe.as_os_str(),
                ])
            } else {
                run([
                    OsStr::new("build"),
                    OsStr::new("--project"),
                    manifest.as_os_str(),
                    OsStr::new("--entry"),
                    OsStr::new("app.main"),
                    OsStr::new("-o"),
                    exe.as_os_str(),
                ])
            };
            assert_eq!(
                built.status.code(),
                Some(0),
                "{} {label} build: {built:?}",
                case.id
            );
            assert!(
                built.stdout.is_empty() && built.stderr.is_empty(),
                "{} {label}: {built:?}",
                case.id
            );
            assert!(exe.is_file() && exe.metadata().unwrap().len() > 0);
            // The original minimal source deliberately reaches error("end").
            // It is a build-only regression; never execute this artifact.
            let Some((code, stdout)) = case.execution else {
                assert_eq!(case.id, "1502-result-minimal");
                continue;
            };
            let output = bounded_iteration_run::run_command(
                Command::new(&exe)
                    .stdin(Stdio::null())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped()),
            );
            assert_eq!(
                output.status.code(),
                Some(code),
                "{} {label} native: {output:?}",
                case.id
            );
            assert_eq!(output.stdout, stdout, "{} {label}: {output:?}", case.id);
            assert!(output.stderr.is_empty(), "{} {label}: {output:?}", case.id);
        }
    }
}
