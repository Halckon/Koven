//! 调用方和消费函数位于同一文件，leaf 的已解析来源决定哪个实参保持活跃。
mod branches;

use super::{LEAF, at, origin_input::project_caller_outcome};
use koven_offline_kernel::{input::Span, return_origin::caller::Outcome};

const APP: &str = "src/app/Same.ko";
const LIB: &str = "src/lib/Same.ko";
const CALLER: &str = include_str!("../../../differential_cases/wrapper-origin-project/Caller.ko");

fn span_in(text: &str, prefix: &str, token: &str) -> Span {
    let needle = format!("{prefix}{token}");
    let mut sites = text.match_indices(&needle);
    let start = sites.next().unwrap().0 + prefix.len();
    assert!(sites.next().is_none(), "{needle}");
    at(start, token)
}

const CLIENT: &str = "src/client/Same.ko";

fn split_caller(app: &str) -> (&str, String) {
    let (wrapper, body) = app.split_once("fun consume(").unwrap();
    (
        wrapper,
        format!(
            "package client\nimport lib.Holder\nimport app.nameOf\n\n// 调用方 🍂\nfun consume({body}"
        ),
    )
}

#[test]
fn the_selected_actual_is_live_through_its_last_read_in_the_caller_file() {
    for (initializer, owner, other, local, prefix) in [
        (
            "nameOf(first, other)",
            "first",
            "other",
            0,
            "view = nameOf(",
        ),
        (
            "nameOf(second = first, source = other)",
            "other",
            "first",
            1,
            "source = ",
        ),
    ] {
        for early_move in [false, true] {
            let before = if early_move { owner } else { other };
            let after = if early_move { other } else { owner };
            let body = format!("consume({before})\n    println(view)\n    consume({after})");
            let app = CALLER.replace("nameOf(first, other)", initializer).replace(
                "consume(other)\n    println(view)\n    consume(first)",
                &body,
            );
            let expected = |text: &str| {
                if early_move {
                    Outcome::Rejected {
                        code: "L0135",
                        local,
                        primary: span_in(text, "    consume(", owner),
                        origin: span_in(text, prefix, owner),
                        parameter: span_in(text, "fun consume(", "own item: Holder"),
                    }
                } else {
                    Outcome::Accepted {
                        source: local,
                        field: 0,
                        end: span_in(text, "    ", "println(view)").end,
                    }
                }
            };
            for files in [[(LIB, LEAF), (APP, &app)], [(APP, &app), (LIB, LEAF)]] {
                let actual =
                    project_caller_outcome(files, (LIB, "leaf"), (APP, "nameOf"), "main", "view")
                        .unwrap();
                assert_eq!(actual, expected(&app), "{initializer} early={early_move}");
            }

            let (wrapper, client) = split_caller(&app);
            let [a, b, c] = [(LIB, LEAF), (APP, wrapper), (CLIENT, client.as_str())];
            for files in [
                [a, b, c],
                [a, c, b],
                [b, a, c],
                [b, c, a],
                [c, a, b],
                [c, b, a],
            ] {
                let actual = super::origin_input::project_caller_in(
                    files,
                    (LIB, "leaf"),
                    (APP, "nameOf"),
                    (CLIENT, "main"),
                    "view",
                )
                .unwrap();
                assert_eq!(
                    actual,
                    expected(&client),
                    "{initializer} early={early_move}"
                );
            }
        }
    }
}

#[test]
fn a_selected_foreign_consumer_cannot_supply_wrapper_local_parameter_coordinates() {
    let declaration = "fun consume(own item: Holder): Unit {}";
    let lib = format!("{LEAF}\n{declaration}\n");
    // 两个本地空函数使一个有效的空体与外部消费声明具有相同的 arena 下标。
    let app = CALLER
        .replace(declaration, "fun dummy0(): Unit {}\nfun dummy1(): Unit {}")
        .replace("import lib.leaf", "import lib.leaf\nimport lib.consume");
    let reason = project_caller_outcome(
        [(APP, &app), (LIB, &lib)],
        (LIB, "leaf"),
        (APP, "nameOf"),
        "main",
        "view",
    )
    .unwrap_err();
    assert_eq!(
        reason,
        "caller and consumer must be declared in the same file"
    );
}

#[test]
fn no_read_ends_at_the_initializer_and_repeated_reads_end_at_the_final_statement() {
    let old = "consume(other)\n    println(view)\n    consume(first)";
    for (suffix, last) in [
        ("consume(first)\n    consume(other)", "nameOf(first, other)"),
        (
            "println(view)\n    consume(other)\n    println(view)\n    consume(first)",
            "println(view)",
        ),
    ] {
        let app = CALLER.replace(old, suffix);
        let outcome = project_caller_outcome(
            [(APP, &app), (LIB, LEAF)],
            (LIB, "leaf"),
            (APP, "nameOf"),
            "main",
            "view",
        )
        .unwrap();
        assert_eq!(
            outcome,
            Outcome::Accepted {
                source: 0,
                field: 0,
                end: app.rfind(last).unwrap() + last.len(),
            }
        );
    }
}

#[test]
fn repeated_owner_uses_the_occurrence_bound_to_the_declared_return_source() {
    let app = CALLER
        .replace(
            "from source = leaf(second, source)",
            "from second = leaf(source, second)",
        )
        .replace(
            "nameOf(first, other)",
            "nameOf(second = first, source = first)",
        )
        .replace(
            "consume(other)\n    println(view)\n    consume(first)",
            "consume(first)\n    println(view)\n    consume(other)",
        );
    let outcome = project_caller_outcome(
        [(LIB, LEAF), (APP, &app)],
        (LIB, "leaf"),
        (APP, "nameOf"),
        "main",
        "view",
    )
    .unwrap();
    assert_eq!(
        outcome,
        Outcome::Rejected {
            code: "L0135",
            local: 0,
            primary: span_in(&app, "    consume(", "first"),
            origin: span_in(&app, "nameOf(second = ", "first"),
            parameter: span_in(&app, "fun consume(", "own item: Holder"),
        }
    );
}

/// 保留双文件基线的两个真实出口，用 caller 语料的消费函数和 main 驱动它。
fn guarded(arguments: &str) -> String {
    let (wrapper, _) = super::WRAPPER.split_once("fun main()").unwrap();
    let (_, caller) = CALLER.split_once("fun consume(").unwrap();
    format!("{wrapper}fun consume({caller}")
        .replace("nameOf(first, other)", &format!("nameOf({arguments})"))
}

fn guarded_outcome(app: &str) -> Result<Outcome, String> {
    project_caller_outcome(
        [(LIB, LEAF), (APP, app)],
        (LIB, "leaf"),
        (APP, "nameOf"),
        "main",
        "view",
    )
}

#[test]
fn a_literal_guard_does_not_renumber_shared_formals_or_end_the_result_loan() {
    for literal in [false, true] {
        for (left, right) in [
            ("source = first", "second = other"),
            ("second = other", "source = first"),
        ] {
            let flag = format!("flag = {literal}");
            for arguments in [
                format!("{flag}, {left}, {right}"),
                format!("{left}, {flag}, {right}"),
                format!("{left}, {right}, {flag}"),
            ] {
                let app = guarded(&arguments);
                assert_eq!(
                    guarded_outcome(&app).unwrap(),
                    Outcome::Accepted {
                        source: 0,
                        field: 0,
                        end: span_in(&app, "    ", "println(view)").end,
                    },
                    "{arguments}"
                );
                let early = app.replace(
                    "consume(other)\n    println(view)\n    consume(first)",
                    "consume(first)\n    println(view)\n    consume(other)",
                );
                assert_eq!(
                    guarded_outcome(&early).unwrap(),
                    Outcome::Rejected {
                        code: "L0135",
                        local: 0,
                        primary: span_in(&early, "    consume(", "first"),
                        origin: span_in(&early, "source = ", "first"),
                        parameter: span_in(&early, "fun consume(", "own item: Holder"),
                    },
                    "{arguments}"
                );
            }
        }
    }
}

#[test]
fn a_well_typed_boolean_call_cannot_disappear_from_argument_evaluation() {
    let app = guarded("source = first, flag = decide(), second = other")
        + "\nfun decide(): Boolean { println(\"decide\"); return true }\n";
    let project = super::origin_input::from_project(
        [(LIB, LEAF), (APP, &app)],
        (LIB, "leaf"),
        (APP, "nameOf"),
    )
    .unwrap();
    assert!(koven_offline_kernel::return_origin::check_units(&project.input).is_ok());
    assert_eq!(
        guarded_outcome(&app).unwrap_err(),
        "guard argument must be a Boolean literal"
    );
}

#[test]
fn a_literal_guard_cannot_hide_a_wrong_origin_on_the_unselected_exit() {
    use koven_offline_kernel::return_origin::{OriginUnit, UnitFailure, check_units};
    for (flag, unselected) in [
        (true, "    return leaf(second, source)"),
        (false, "if (flag) { return leaf(second, source)"),
    ] {
        let app = guarded(&format!("first, other, {flag}")).replace(
            unselected,
            &unselected.replace("leaf(second, source)", "leaf(source, second)"),
        );
        let project = super::origin_input::from_project(
            [(LIB, LEAF), (APP, &app)],
            (LIB, "leaf"),
            (APP, "nameOf"),
        )
        .unwrap();
        let error = check_units(&project.input).unwrap_err();
        assert!(matches!(
            error,
            UnitFailure::Mismatch {
                unit: OriginUnit::Wrapper,
                ..
            }
        ));
        assert_eq!(
            guarded_outcome(&app).unwrap_err(),
            format!("callee origin: {error:?}")
        );
    }
}

#[test]
fn a_third_file_cannot_substitute_another_wrapper_or_supply_foreign_consumer_spans() {
    let (wrapper, client) = split_caller(CALLER);
    let check = |app: &str, client: &str, selected: &str| {
        super::origin_input::project_caller_in(
            [(CLIENT, client), (APP, app), (LIB, LEAF)],
            (LIB, "leaf"),
            (APP, selected),
            (CLIENT, "main"),
            "view",
        )
    };
    let alternate = wrapper
        .lines()
        .find(|line| line.starts_with("fun nameOf"))
        .unwrap()
        .replace("nameOf", "alsoName");
    let app = format!("{wrapper}{alternate}\n");
    check(&app, &client, "nameOf").unwrap();
    assert_eq!(
        check(&app, &client, "alsoName").unwrap_err(),
        "expected a direct call to the selected borrow-return function"
    );

    let consume = "fun consume(own item: Holder): Unit {}";
    let app = format!("{wrapper}{consume}\n");
    let foreign = client
        .replace(consume, "")
        .replace("import app.nameOf", "import app.nameOf\nimport app.consume");
    assert_eq!(
        check(&app, &foreign, "nameOf").unwrap_err(),
        "caller and consumer must be declared in the same file"
    );

    let reason = super::origin_input::project_caller_in(
        [
            (LIB, LEAF),
            (APP, CALLER),
            (CLIENT, "package client\nfun unused(): Unit {}\n"),
        ],
        (LIB, "leaf"),
        (APP, "nameOf"),
        (APP, "main"),
        "view",
    )
    .unwrap_err();
    assert_eq!(
        reason,
        "expected the caller in the wrapper or a separate third file"
    );
}

#[test]
fn the_straight_project_query_checks_the_caller_signature_before_its_body_or_proof() {
    let app = CALLER.replace("fun main()", "fun probe(route: Boolean)");
    let wrong_origin = app.replace("leaf(second, source)", "leaf(source, second)");
    let errors =
        [(&app, "view"), (&wrong_origin, "view"), (&app, "missing")].map(|(text, binding)| {
            project_caller_outcome(
                [(LIB, LEAF), (APP, text)],
                (LIB, "leaf"),
                (APP, "nameOf"),
                "probe",
                binding,
            )
            .unwrap_err()
        });
    assert_eq!(errors, ["requires a parameterless straight-line caller"; 3]);

    // 第三文件调用方同样在读取函数体和建立证明之前按签名拒绝。
    let (wrapper, client) = split_caller(&app);
    let wrong_wrapper = wrapper.replace("leaf(second, source)", "leaf(source, second)");
    let errors = [
        (wrapper, client.as_str(), "view"),
        (&wrong_wrapper, &client, "view"),
        (wrapper, &client, "missing"),
    ]
    .map(|(wrapper, client, binding)| {
        super::origin_input::project_caller_in(
            [(CLIENT, client), (APP, wrapper), (LIB, LEAF)],
            (LIB, "leaf"),
            (APP, "nameOf"),
            (CLIENT, "probe"),
            binding,
        )
        .unwrap_err()
    });
    assert_eq!(errors, ["requires a parameterless straight-line caller"; 3]);
}
