//! 调用方和消费函数位于 wrapper 文件，leaf 的已解析来源决定哪个实参保持活跃。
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

#[test]
fn the_selected_actual_is_live_through_its_last_read_in_the_wrapper_unit() {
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
            let expected = if early_move {
                Outcome::Rejected {
                    code: "L0135",
                    local,
                    primary: span_in(&app, "    consume(", owner),
                    origin: span_in(&app, prefix, owner),
                    parameter: span_in(&app, "fun consume(", "own item: Holder"),
                }
            } else {
                Outcome::Accepted {
                    source: local,
                    field: 0,
                    end: span_in(&app, "    ", "println(view)").end,
                }
            };
            for files in [[(LIB, LEAF), (APP, &app)], [(APP, &app), (LIB, LEAF)]] {
                let actual =
                    project_caller_outcome(files, (LIB, "leaf"), (APP, "nameOf"), "main", "view")
                        .unwrap();
                assert_eq!(actual, expected, "{initializer} early={early_move}");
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
        "caller and consumer must be declared in the wrapper file"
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
