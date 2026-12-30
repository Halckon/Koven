use std::ffi::OsString;

use super::parse_library_build_args;
use lang_codegen::c_abi::sanitize_library_header_guard;

fn os(args: &[&str]) -> Vec<OsString> {
    args.iter().map(OsString::from).collect()
}

#[test]
fn header_guard_sanitizes_hyphens_into_valid_c_macro_identifier() {
    let math = sanitize_library_header_guard("my-math-2");
    assert!(math.starts_with("KOVEN_MY_MATH_2_") && math.ends_with("_H"));
    assert_ne!(
        sanitize_library_header_guard("foo-bar"),
        sanitize_library_header_guard("foo_bar")
    );
}

#[test]
fn duplicate_single_value_library_flags_are_rejected() {
    let base = [
        "a.ko",
        "--lib-kind",
        "static",
        "--lib-name",
        "demo",
        "--export",
        "f",
        "--out-dir",
        "dist",
    ];
    for (extra, expected) in [
        (
            &["--lib-kind", "shared"][..],
            "duplicate option `--lib-kind`",
        ),
        (
            &["--lib-name", "other"][..],
            "duplicate option `--lib-name`",
        ),
        (&["-o", "dist2"][..], "duplicate option `--out-dir`"),
        (
            &["--header-name", "a.h", "--header-name", "b.h"][..],
            "duplicate option `--header-name`",
        ),
        (
            &["--source-root", "r1", "--source-root", "r2"][..],
            "duplicate option `--source-root`",
        ),
    ] {
        let mut full = base.to_vec();
        full.extend_from_slice(extra);
        let err = parse_library_build_args(&os(&full))
            .err()
            .expect("duplicate flag must fail");
        assert!(err.contains(expected), "got: {err}");
    }
}

#[test]
fn missing_required_flags_and_invalid_names_are_rejected() {
    for (args, expected) in [
        (
            &[
                "a.ko",
                "--lib-name",
                "demo",
                "--export",
                "f",
                "--out-dir",
                "dist",
            ][..],
            "missing --lib-kind",
        ),
        (
            &[
                "a.ko",
                "--lib-kind",
                "static",
                "--export",
                "f",
                "--out-dir",
                "dist",
            ][..],
            "missing --lib-name",
        ),
        (
            &[
                "a.ko",
                "--lib-kind",
                "static",
                "--lib-name",
                "demo",
                "--export",
                "f",
            ][..],
            "missing --out-dir",
        ),
        (
            &[
                "a.ko",
                "--lib-kind",
                "static",
                "--lib-name",
                "demo",
                "--out-dir",
                "dist",
            ][..],
            "at least one --export is required",
        ),
        (
            &[
                "a.ko",
                "--lib-kind",
                "static",
                "--lib-name",
                "bad name",
                "--export",
                "f",
                "--out-dir",
                "dist",
            ][..],
            "invalid --lib-name",
        ),
        (
            &[
                "a.ko",
                "--lib-kind",
                "static",
                "--lib-name",
                "demo",
                "--header-name",
                "sub/bad.h",
                "--export",
                "f",
                "--out-dir",
                "dist",
            ][..],
            "invalid --header-name",
        ),
        (
            &[
                "a.ko",
                "--lib-kind",
                "static",
                "--lib-name",
                "demo",
                "--header-name",
                ".",
                "--export",
                "f",
                "--out-dir",
                "dist",
            ][..],
            "invalid --header-name",
        ),
    ] {
        let err = parse_library_build_args(&os(args))
            .err()
            .expect("invalid invocation must fail");
        assert!(err.contains(expected), "args={args:?}, got: {err}");
    }
}

#[test]
fn rejects_leading_dash_or_dot_and_whitespace_in_lib_and_header_names() {
    for bad_lib in ["-evil", "---", "bad name", ""] {
        let args = [
            "a.ko",
            "--lib-kind",
            "static",
            "--lib-name",
            bad_lib,
            "--export",
            "f",
            "--out-dir",
            "dist",
        ];
        let err = parse_library_build_args(&os(&args))
            .err()
            .expect("invalid --lib-name must fail");
        assert!(
            err.contains("invalid --lib-name"),
            "lib={bad_lib:?}, got: {err}"
        );
    }

    for bad_header in [
        "-flag.h",
        ".hidden.h",
        "a..b.h",
        "space name.h",
        "sub/a.h",
        "sub\\a.h",
        "api.ko",
        "API.KO",
        "api.",
    ] {
        let args = [
            "a.ko",
            "--lib-kind",
            "static",
            "--lib-name",
            "demo",
            "--header-name",
            bad_header,
            "--export",
            "f",
            "--out-dir",
            "dist",
        ];
        let err = parse_library_build_args(&os(&args))
            .err()
            .expect("invalid --header-name must fail");
        assert!(
            err.contains("invalid --header-name"),
            "header={bad_header:?}, got: {err}"
        );
    }

    // Valid names with internal hyphens, underscores, digits, and dots remain accepted.
    let ok = parse_library_build_args(&os(&[
        "a.ko",
        "--lib-kind",
        "static",
        "--lib-name",
        "my-math_2",
        "--header-name",
        "api.v1-rc.h",
        "--export",
        "f",
        "--out-dir",
        "dist",
    ]))
    .expect("valid hyphenated lib and dotted header names must parse");
    assert_eq!(ok.lib_name, "my-math_2");
    assert_eq!(ok.header_name, "api.v1-rc.h");
}

#[test]
fn equals_syntax_flags_parse_and_enforce_duplicates_and_non_empty_values() {
    let single = parse_library_build_args(&os(&[
        "src/a.ko",
        "--source-root=src",
        "--lib-kind=shared",
        "--lib-name=eq_demo",
        "--header-name=eq_api.h",
        "--export=add:eq_add",
        "--export=sub",
        "--out-dir=rel_dist",
    ]))
    .expect("single-file --flag=value invocation must parse");
    assert_eq!(single.lib_name, "eq_demo");
    assert_eq!(single.header_name, "eq_api.h");
    assert_eq!(
        single.exports,
        vec![
            ("add".to_owned(), "eq_add".to_owned()),
            ("sub".to_owned(), "sub".to_owned())
        ]
    );

    let project = parse_library_build_args(&os(&[
        "--project=project.toml",
        "--lib-kind=static",
        "--lib-name=proj_eq",
        "--export=api.add:proj_add",
        "--out-dir=dist",
    ]))
    .expect("--project=... invocation must parse");
    assert_eq!(project.lib_name, "proj_eq");

    // Mixed space and equals duplicate must still be rejected.
    let dup_err = parse_library_build_args(&os(&[
        "a.ko",
        "--lib-kind=static",
        "--lib-name",
        "a",
        "--lib-name=b",
        "--export=f",
        "--out-dir=dist",
    ]))
    .err()
    .expect("mixed duplicate --lib-name must fail");
    assert!(
        dup_err.contains("duplicate option `--lib-name`"),
        "{dup_err}"
    );

    // Empty inline values must fail cleanly.
    for (args, expected) in [
        (
            &[
                "--project=",
                "--lib-kind=static",
                "--lib-name=a",
                "--export=f",
                "--out-dir=d",
            ][..],
            "missing value for `--project`",
        ),
        (
            &[
                "a.ko",
                "--lib-kind=",
                "--lib-name=a",
                "--export=f",
                "--out-dir=d",
            ][..],
            "missing value for `--lib-kind`",
        ),
        (
            &[
                "a.ko",
                "--lib-kind=static",
                "--lib-name=a",
                "--export=",
                "--out-dir=d",
            ][..],
            "missing value for `--export`",
        ),
    ] {
        let err = parse_library_build_args(&os(args))
            .err()
            .expect("empty inline flag value must fail");
        assert!(err.contains(expected), "args={args:?}, got: {err}");
    }
}

#[test]
fn rejects_invalid_reserved_and_duplicate_c_export_names_early() {
    let demo_guard = format!("f:{}", sanitize_library_header_guard("demo"));
    for (export_arg, expected) in [
        ("f:123bad", "invalid C export identifier"),
        ("f:my-bad", "invalid C export identifier"),
        ("f:int", "invalid C export identifier"),
        ("f:return", "invalid C export identifier"),
        ("f:class", "invalid C export identifier"),
        ("f:namespace", "invalid C export identifier"),
        ("f:nullptr", "invalid C export identifier"),
        ("f:main", "conflicts with process entry"),
        ("f:koven_rt", "conflicts with Koven runtime"),
        ("f:malloc", "conflicts with Koven runtime"),
        ("f:KOVEN_API", "conflicts with Koven runtime"),
        ("f:int32_t", "conflicts with Koven runtime"),
        ("f:intmax_t", "conflicts with Koven runtime"),
        ("f:INT32_MAX", "conflicts with Koven runtime"),
        (
            demo_guard.as_str(),
            "collides with generated header guard macro",
        ),
    ] {
        let err = parse_library_build_args(&os(&[
            "a.ko",
            "--lib-kind=static",
            "--lib-name=demo",
            "--export",
            export_arg,
            "--out-dir=dist",
        ]))
        .err()
        .expect("invalid or reserved C export symbol must fail early");
        assert!(
            err.contains(expected),
            "export={export_arg}, expected `{expected}`, got: {err}"
        );
    }

    let dup_err = parse_library_build_args(&os(&[
        "a.ko",
        "--lib-kind=static",
        "--lib-name=demo",
        "--export=f1:shared_sym",
        "--export=f2:shared_sym",
        "--out-dir=dist",
    ]))
    .err()
    .expect("duplicate C export symbol must fail early");
    assert!(
        dup_err.contains("duplicate C export symbol `shared_sym`"),
        "{dup_err}"
    );
}

#[test]
fn rejects_header_name_colliding_with_library_artifact_filename() {
    for static_header in ["libdemo.a", "LIBDEMO.A"] {
        let static_err = parse_library_build_args(&os(&[
            "a.ko",
            "--lib-kind=static",
            "--lib-name=demo",
            &format!("--header-name={static_header}"),
            "--export=f",
            "--out-dir=dist",
        ]))
        .err()
        .expect("static header collision must fail");
        assert!(
            static_err.contains("collides with library artifact `libdemo.a`"),
            "header={static_header}, got: {static_err}"
        );
    }

    let shared_artifact = if cfg!(target_os = "macos") {
        "libdemo.dylib"
    } else {
        "libdemo.so"
    };
    for shared_header in [
        shared_artifact.to_owned(),
        shared_artifact.to_ascii_uppercase(),
    ] {
        let shared_err = parse_library_build_args(&os(&[
            "a.ko",
            "--lib-kind=shared",
            "--lib-name=demo",
            &format!("--header-name={shared_header}"),
            "--export=f",
            "--out-dir=dist",
        ]))
        .err()
        .expect("shared header collision must fail");
        assert!(
            shared_err.contains(&format!(
                "collides with library artifact `{shared_artifact}`"
            )),
            "header={shared_header}, got: {shared_err}"
        );
    }
}

#[test]
fn rejects_empty_space_separated_project_source_root_and_out_dir_values() {
    for (args, expected) in [
        (
            &[
                "",
                "--lib-kind",
                "static",
                "--lib-name",
                "demo",
                "--export",
                "f",
                "--out-dir",
                "dist",
            ][..],
            "usage: kovenc build",
        ),
        (
            &[
                "--project",
                "",
                "--lib-kind",
                "static",
                "--lib-name",
                "demo",
                "--export",
                "f",
                "--out-dir",
                "dist",
            ][..],
            "missing value for `--project`",
        ),
        (
            &[
                "a.ko",
                "--source-root",
                "",
                "--lib-kind",
                "static",
                "--lib-name",
                "demo",
                "--export",
                "f",
                "--out-dir",
                "dist",
            ][..],
            "missing value for `--source-root`",
        ),
        (
            &[
                "a.ko",
                "--lib-kind",
                "static",
                "--lib-name",
                "demo",
                "--export",
                "f",
                "--out-dir",
                "",
            ][..],
            "missing value for `--out-dir`",
        ),
    ] {
        let err = parse_library_build_args(&os(args))
            .err()
            .expect("empty path flag value must fail");
        assert!(err.contains(expected), "args={args:?}, got: {err}");
    }
}

#[test]
fn rejects_header_names_shadowing_required_c_standard_headers() {
    for bad_header in [
        "stdint.h",
        "STDINT.H",
        "stdbool.h",
        "StdBool.h",
        "stddef.h",
        "STDDEF.H",
    ] {
        let err = parse_library_build_args(&os(&[
            "a.ko",
            "--lib-kind=static",
            "--lib-name=demo",
            "--header-name",
            bad_header,
            "--export=f",
            "--out-dir=dist",
        ]))
        .err()
        .expect("shadowing standard header must fail");
        assert!(
            err.contains("must not shadow required C standard header"),
            "header={bad_header}, got: {err}"
        );
    }

    for bad_lib in ["stdint", "stdbool", "stddef", "STDBOOL"] {
        let err = parse_library_build_args(&os(&[
            "a.ko",
            "--lib-kind=static",
            "--lib-name",
            bad_lib,
            "--export=f",
            "--out-dir=dist",
        ]))
        .err()
        .expect("default header derived from standard header lib-name must fail");
        assert!(
            err.contains("must not shadow required C standard header"),
            "lib={bad_lib}, got: {err}"
        );
    }

    let ok = parse_library_build_args(&os(&[
        "a.ko",
        "--lib-kind=static",
        "--lib-name=stdbool",
        "--header-name=my_bool.h",
        "--export=f",
        "--out-dir=dist",
    ]))
    .expect("explicit non-shadowing --header-name with --lib-name stdbool must succeed");
    assert_eq!(ok.lib_name, "stdbool");
    assert_eq!(ok.header_name, "my_bool.h");
}
