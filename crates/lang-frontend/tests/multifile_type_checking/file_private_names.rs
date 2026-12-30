//! SPEC-1338：不同文件的同名 `private` 顶层声明互不可见，因此互不冲突、互不影响解析。
use super::type_diagnostics::{Reported, report};

/// 正反两种输入顺序必须得到同一结果。
fn stable(files: &[(&str, &str)]) -> Vec<Reported> {
    let forward = report(files);
    let reversed = files.iter().rev().copied().collect::<Vec<_>>();
    assert_eq!(report(&reversed), forward, "{files:?}");
    forward
}

fn codes(files: &[(&str, &str)]) -> Vec<String> {
    stable(files).into_iter().map(|(code, ..)| code).collect()
}

/// 每个文件用自己的声明：另一文件的签名不同，选错身份就会报类型错误。
#[test]
fn each_file_uses_its_own_private_declarations() {
    let first = "package app\nprivate const val LIMIT: Int = 1\nprivate class R(val a: Int)\n\
                 private fun help(): Int = 1\n\
                 fun first(): Unit { val r = R(app.LIMIT)\nval a: Int = r.a + help() + app.help() }";
    let second = "package app\nprivate const val LIMIT: String = \"x\"\n\
                  private class R(val a: String, val b: Int)\n\
                  private fun help(): String = \"x\"\n\
                  fun second(): Unit { val r = R(app.LIMIT, 1)\nval a: String = r.a + help() + app.help() }";
    let reported = stable(&[("app/a.ko", first), ("app/b.ko", second)]);
    assert!(reported.is_empty(), "{reported:?}");
}

/// 类别不同也互不影响：限定访问不得被另一文件不可见的函数或类型改变含义。
#[test]
fn hidden_declarations_do_not_change_qualified_lookup() {
    let reported = stable(&[
        (
            "app/a.ko",
            "package app\nprivate const val word: String = \"abc\"\n\
             fun first(): Int = app.word.length",
        ),
        (
            "app/b.ko",
            "package app\nprivate fun word(): Int = 1\nfun second(): Int = app.word()",
        ),
        ("app/c.ko", "package app\nprivate class word"),
    ]);
    assert!(reported.is_empty(), "{reported:?}");
}

/// 可见声明与每个 `private` 同形声明各冲突一次，不受 `private` 之间互不冲突的影响。
#[test]
fn visible_functions_conflict_with_private_ones_in_any_file() {
    let private = "package app\nprivate fun f(a: Int): Unit {}";
    for visibility in ["", "public ", "internal "] {
        let visible = format!("package app\n{visibility}fun f(b: Int): Unit {{}}");
        assert_eq!(
            codes(&[
                ("app/a.ko", private),
                ("app/b.ko", private),
                ("app/c.ko", &visible)
            ]),
            ["L0097"],
            "{visibility}"
        );
        assert_eq!(
            codes(&[
                ("app/a.ko", &visible),
                ("app/b.ko", private),
                ("app/c.ko", private)
            ]),
            ["L0097", "L0097"],
            "{visibility}"
        );
    }
    let twice = "package app\nprivate fun f(a: Int): Unit {}\nprivate fun f(b: Int): Unit {}";
    assert_eq!(
        codes(&[("app/a.ko", twice), ("app/b.ko", private)]),
        ["L0097"]
    );
}

/// `private` 函数与可见的不同签名同名函数仍组成同一重载组。
#[test]
fn private_and_visible_overloads_still_form_one_group() {
    let reported = stable(&[
        (
            "app/a.ko",
            "package app\nprivate fun f(a: Int): Int = a\nfun g(): Unit { val x: Int = f(1)\nval y: String = f(\"s\") }",
        ),
        (
            "app/b.ko",
            "package app\nprivate fun f(a: Int): Long = 1L\nfun h(): Unit { val x: Long = f(1) }",
        ),
        ("app/c.ko", "package app\nfun f(a: String): String = \"x\""),
    ]);
    assert!(reported.is_empty(), "{reported:?}");
}
