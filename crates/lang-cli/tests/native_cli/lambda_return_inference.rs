//! SPEC-0916：无 expected type 的无参 lambda 以尾值与 body 内 `return value` 的封闭 join 定型。
//!
//! 修复前 `return` 只对照一个从不与尾值汇合的 deferred 类型检查：`{ return 5 }` 定型为
//! `() -> Nothing` 而运行时返回 5（lowering MissingFact），`return "x"` 与尾值 `2` 混型也被接受。
use super::*;

/// 以 JSON 诊断格式检查单文件，返回退出码与诊断码。
fn check_codes(name: &str, text: &str) -> (Option<i32>, Vec<String>, String) {
    let directory = TestDirectory::create();
    let source = directory.join(&format!("{name}.ko"));
    fs::write(&source, text).unwrap();
    let output = run([
        OsStr::new("--message-format=json"),
        OsStr::new("check"),
        source.as_os_str(),
    ]);
    let errors = String::from_utf8(output.stderr).unwrap();
    let codes = errors
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .filter_map(|value| value["code"].as_str().map(str::to_owned))
        .collect();
    (output.status.code(), codes, errors)
}

/// `return value` 与可落空的尾值共同决定 `R`：只有 return 的 lambda 不再是 `() -> Nothing`
/// （修复前运行即 lowering MissingFact），早退的 return 与尾值汇合，裸 return 为 `Unit`。
#[test]
fn standalone_lambda_returns_join_with_the_tail_value() {
    assert_both_native_entries(
        r#"
fun pick(early: Boolean): Int {
    val f = {
        if (early) {
            return 10
        }
        2
    }
    return f() + 1
}

fun main(): Unit {
    val only = { return 5 }
    println("${only() + 1}")
    println("${pick(false)} ${pick(true)}")
    val unit = {
        println("bare")
        return
    }
    unit()
}
"#,
        b"6\n3 11\nbare\n",
    );
}

/// 类型层：内层 lambda 的 return 只决定内层的 `R`；有 expected 的 lambda 中 `return null` 照常适配。
/// （两者的 native lowering 是既有缺口，与本片无关，故只验证 `check`。）
#[test]
fn nested_and_typed_lambda_returns_check() {
    for (name, text) in [
        (
            "nested",
            "fun main(): Unit {\n    val outer = {\n        val inner = { return \"inner\" }\n        val text: String = inner()\n        3\n    }\n    val three: Int = outer()\n}\n",
        ),
        (
            "typed-null",
            "fun maybe(early: Boolean): Int? {\n    val f: () -> Int? = {\n        if (early) {\n            return null\n        }\n        1\n    }\n    return f()\n}\nfun main(): Unit {}\n",
        ),
    ] {
        let (status, codes, errors) = check_codes(name, text);
        assert_eq!(status, Some(0), "{name}: {codes:?} {errors}");
    }
}

/// 混型的 return 与尾值没有公共类型：报 L0089，而不是静默接受。
#[test]
fn mismatched_lambda_returns_are_rejected() {
    for (name, text) in [
        (
            "return-vs-tail",
            "fun main(): Unit {\n    val early = true\n    val f = {\n        if (early) {\n            return \"x\"\n        }\n        2\n    }\n}\n",
        ),
        (
            "return-vs-return",
            "fun main(): Unit {\n    val early = true\n    val f = {\n        if (early) {\n            return 1\n        }\n        return \"y\"\n    }\n}\n",
        ),
    ] {
        let (status, codes, errors) = check_codes(name, text);
        assert_eq!(status, Some(1), "{name}: {errors}");
        assert_eq!(codes, ["L0089"], "{name}: {errors}");
    }
}

/// 泛型推导读取同一 `R`：`return 7` 推出 `T = Int`；没有正常结果（只 abort）的 lambda 仍为 L0140。
#[test]
fn generic_inference_reads_lambda_returns() {
    assert_both_native_entries(
        r#"
fun <T> make(body: () -> T): T = body()

fun main(): Unit {
    val early = true
    val n = make({
        if (early) {
            return 7
        }
        1
    })
    val m: Int = make({ return 8 })
    println("${n + m}")
}
"#,
        b"15\n",
    );
    let (status, codes, errors) = check_codes(
        "abort-only",
        "fun <T> make(body: () -> T): T = body()\nfun main(): Unit {\n    val n = make({ error(\"no value\") })\n}\n",
    );
    assert_eq!(status, Some(1), "{errors}");
    assert_eq!(codes, ["L0140"], "{errors}");
}

/// T1 验收程序的写法：`thread(move { ...; return 2 })` 推出 `Thread<Int>`。
#[test]
fn thread_body_may_end_with_return() {
    let (status, codes, errors) = check_codes(
        "thread-return",
        "import koven.concurrent.*\nfun main(): Unit {\n    val worker: Thread<Int> = thread(move {\n        println(\"working\")\n        return 2\n    })\n    val done: Thread<Unit> = thread(move {\n        println(\"done\")\n        return\n    })\n    val n: Int = worker.join()\n}\n",
    );
    assert_eq!(status, Some(0), "{codes:?} {errors}");
}

/// 无 expected 的 lambda 里 `return null` 与独立 `null` 一样无法推导（L0083）；需写出 Function 类型。
#[test]
fn untyped_lambda_return_null_needs_an_expected_type() {
    let (status, codes, errors) = check_codes(
        "return-null",
        "fun main(): Unit {\n    val early = true\n    val f = {\n        if (early) {\n            return null\n        }\n        1\n    }\n}\n",
    );
    assert_eq!(status, Some(1), "{errors}");
    assert_eq!(codes, ["L0083"], "{errors}");
}
