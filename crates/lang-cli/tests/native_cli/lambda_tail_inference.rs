//! SPEC-0914：唯一泛型候选的无参 lambda 实参以其尾值类型参与类型实参推导。
use super::*;

/// 普通与 `move` 无参 lambda 的尾值推出 `T`；推出的 `T` 与其他实参、返回值一致。
#[test]
fn nullary_lambda_tail_value_infers_the_type_argument() {
    assert_both_native_entries(
        r#"
fun <T> run(body: () -> T): T = body()
fun <T> orElse(fallback: T, body: () -> T): T = body()

fun main(): Unit {
    val number = run { 40 + 2 }
    println("${number}")
    val text = run { "owned".clone() }
    println(text)
    val unit = run { println("side effect") }
    val chosen = orElse(1, { 7 })
    println("${chosen}")
}
"#,
        b"42\nowned\nside effect\n7\n",
    );
}

/// `move` 字面量保留 move 身份，推出的 `T` 满足形参的 Transferable 上界；推不出 Transferable 时报 L0141。
#[test]
fn move_lambda_tail_value_infers_and_checks_bounds() {
    for (name, text, code) in [
        (
            "move-ok",
            "fun <T: Transferable> spawnLike(own body: move () -> T): Int = 0\nfun main(): Unit { val n = spawnLike(move { \"x\".clone() }) }",
            None,
        ),
        (
            "move-bound",
            "fun <T: Transferable> spawnLike(own body: move () -> T): Int = 0\nfun main(): Unit { val n = spawnLike(move { Rc(1) }) }",
            Some("L0141"),
        ),
    ] {
        let directory = TestDirectory::create();
        let source = directory.join(&format!("{name}.ko"));
        fs::write(&source, text).unwrap();
        let output = run([
            OsStr::new("--message-format=json"),
            OsStr::new("check"),
            source.as_os_str(),
        ]);
        let errors = String::from_utf8(output.stderr.clone()).unwrap();
        match code {
            None => assert_eq!(output.status.code(), Some(0), "{name}: {errors}"),
            Some(code) => assert!(
                errors.lines().any(|line| {
                    serde_json::from_str::<serde_json::Value>(line).unwrap()["code"] == code
                }),
                "{name}: {errors}"
            ),
        }
    }
}

/// 推导仍是单向局部的：带参 lambda、没有正常结果（只 abort，R 为 Nothing）与 overload 候选不从 body 推导。
/// （v0.72 起 `return value` 参与 R，`run { return 2 }` 推出 Int，见 SPEC-0916。）
#[test]
fn inference_stays_local_for_parameterized_jump_and_overloaded_lambdas() {
    for (name, text, code) in [
        (
            "parameterized",
            "fun <T> apply(body: (Int) -> T): T = body(1)\nfun main(): Unit { val x = apply { n -> n } }",
            "L0140",
        ),
        (
            "abort-only",
            "fun <T> run(body: () -> T): T = body()\nfun main(): Unit { val x: Int = run { error(\"stop\") } }",
            "L0140",
        ),
        (
            "overloaded",
            "fun <T> pick(body: () -> T): T = body()\nfun <T> pick(value: T, body: () -> T): T = value\nfun main(): Unit { val x = pick { 1 } }",
            "L0123",
        ),
    ] {
        let directory = TestDirectory::create();
        let source = directory.join(&format!("{name}.ko"));
        fs::write(&source, text).unwrap();
        let output = run([
            OsStr::new("--message-format=json"),
            OsStr::new("check"),
            source.as_os_str(),
        ]);
        assert_eq!(output.status.code(), Some(1), "{name}: {output:?}");
        let errors = String::from_utf8(output.stderr).unwrap();
        assert!(
            errors.lines().any(|line| {
                serde_json::from_str::<serde_json::Value>(line).unwrap()["code"] == code
            }),
            "{name}: {errors}"
        );
    }
}
