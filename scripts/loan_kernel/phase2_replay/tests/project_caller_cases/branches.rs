//! 同一文件中两个已解析的 Boolean 条件分别控制 wrapper 的返回和 caller 的分支。
use super::{APP, LEAF, LIB, Outcome, guarded, span_in};
use crate::origin_input::{from_project, project_branch_outcomes};
use koven_offline_kernel::return_origin::check_units;

fn project(arguments: &str, body: &str) -> String {
    let caller = guarded(arguments)
        .replace("fun main(): Unit", "fun probe(route: Boolean): Unit")
        .replace(
            "consume(other)\n    println(view)\n    consume(first)",
            body,
        );
    format!("// 跨文件的字节位置\n{caller}\nfun main(): Unit {{ probe(true); probe(false) }}\n")
}

fn replay(app: &str) -> Result<[Outcome; 2], String> {
    project_branch_outcomes(
        [(APP, app), (LIB, LEAF)],
        (LIB, "leaf"),
        (APP, "nameOf"),
        "probe",
        "view",
    )
}

fn scope_end(app: &str) -> usize {
    app.find("}\n\nfun main(): Unit").unwrap() + 1
}

#[test]
fn two_file_paths_keep_the_bound_occurrence_and_the_callers_closing_brace() {
    // 两个实参指向同一 owner，只有将 from 映回第二个形参才能选中正确的出现位置。
    for flag in ["true", "false"] {
        let arguments = format!("second = first, flag = {flag}, source = first");
        let app = project(
            &arguments,
            "if (route) { println(view); consume(first) } else { consume(other) }",
        )
        .replace("from source {", "from second {")
        .replace("leaf(second, source)", "leaf(source, second)");
        for files in [
            [(APP, app.as_str()), (LIB, LEAF)],
            [(LIB, LEAF), (APP, app.as_str())],
        ] {
            let paths =
                project_branch_outcomes(files, (LIB, "leaf"), (APP, "nameOf"), "probe", "view")
                    .unwrap();
            assert_eq!(
                paths,
                [
                    Outcome::Rejected {
                        code: "L0135",
                        local: 0,
                        primary: span_in(&app, "println(view); consume(", "first"),
                        origin: span_in(&app, "nameOf(second = ", "first"),
                        parameter: span_in(&app, "fun consume(", "own item: Holder"),
                    },
                    Outcome::Accepted {
                        source: 0,
                        field: 0,
                        end: scope_end(&app)
                    },
                ]
            );
        }
    }
}

#[test]
fn both_paths_release_the_second_local_at_the_common_scope_exit() {
    let app = project(
        "flag = false, second = first, source = other",
        "if (route) { println(view) } else { consume(first) }",
    );
    let expected = Outcome::Accepted {
        source: 1,
        field: 0,
        end: scope_end(&app),
    };
    for path in replay(&app).unwrap() {
        assert_eq!(path, expected);
    }
}

#[test]
fn each_path_replays_the_common_prefix_and_join_against_its_own_history() {
    let app = project(
        "first, other, true",
        "consume(other)\n    if (route) { consume(first) } else { println(view) }\n    consume(other)",
    );
    let parameter = span_in(&app, "fun consume(", "own item: Holder");
    assert_eq!(
        replay(&app).unwrap(),
        [
            Outcome::Rejected {
                code: "L0135",
                local: 0,
                primary: span_in(&app, "if (route) { consume(", "first"),
                origin: span_in(&app, "view = nameOf(", "first"),
                parameter,
            },
            Outcome::Rejected {
                code: "L0131",
                local: 1,
                primary: span_in(&app, "else { println(view) }\n    consume(", "other"),
                origin: span_in(&app, "first, other, true)\n    consume(", "other"),
                parameter,
            },
        ]
    );
}

#[test]
fn one_conflicting_arm_cannot_hide_an_unprojectable_sibling_or_join() {
    let supported = "if (route) { consume(first) } else { println(view) }";
    for body in [
        "if (route) { consume(first) } else { if (route) { println(view) } }",
        "if (route) { consume(first) } else { println(view) }\n    println(\"outside\")",
    ] {
        let app = project("first, other, true", body);
        let origin =
            from_project([(APP, &app), (LIB, LEAF)], (LIB, "leaf"), (APP, "nameOf")).unwrap();
        assert!(check_units(&origin.input).is_ok());
        assert!(replay(&app).is_err(), "{body}");
    }
    assert!(matches!(
        replay(&project("first, other, true", supported)),
        Ok([Outcome::Rejected { .. }, Outcome::Accepted { .. }])
    ));
}

#[test]
fn the_project_slice_requires_an_explicit_else_and_the_two_resolved_guards() {
    let body = "if (route) { println(view) } else { consume(other) }";
    let good = project("first, other, true", body);
    let two_parameters = good
        .replace(
            "borrow second: Holder, flag: Boolean",
            "borrow second: Holder",
        )
        .replace(
            "{\n    if (flag) { return leaf(second, source) }\n    return leaf(second, source)\n}",
            "= leaf(second, source)",
        )
        .replace("nameOf(first, other, true)", "nameOf(first, other)");
    for app in [
        good.replace(" else { consume(other) }", ""),
        good.replace("if (route)", "if (true)"),
        good.replace("nameOf(first, other, true)", "nameOf(first, other, route)"),
        good.replace(body, "println(view)"),
        two_parameters,
    ] {
        let origin =
            from_project([(APP, &app), (LIB, LEAF)], (LIB, "leaf"), (APP, "nameOf")).unwrap();
        assert!(check_units(&origin.input).is_ok());
        assert!(replay(&app).is_err(), "{app}");
    }
}

#[test]
fn both_wrapper_exits_must_be_proved_before_publishing_caller_paths() {
    let app = project(
        "first, other, true",
        "if (route) { consume(first) } else { println(view) }",
    )
    .replace(
        "    return leaf(second, source)",
        "    return leaf(source, second)",
    );
    let origin = from_project([(APP, &app), (LIB, LEAF)], (LIB, "leaf"), (APP, "nameOf")).unwrap();
    let wrong_exit = check_units(&origin.input).unwrap_err();
    assert_eq!(
        replay(&app).unwrap_err(),
        format!("callee origin: {wrong_exit:?}")
    );
}
