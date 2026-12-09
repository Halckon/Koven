//! SPEC-0880：constructor 类型实参先采用独立、完整的同 root expected type，再由 operand 推导
//! （Guide 11 v0.57，与 Kotlin 一致）。
use std::{ffi::OsStr, fs, process::Command};

use super::{TestDirectory, assert_both_native_entries};

#[test]
fn expected_type_fixes_constructor_arguments_before_operands() {
    assert_both_native_entries(
        r#"
class Holder<T>(val item: T)

fun widen(): Holder<Long> = Holder(2)

fun main(): Unit {
    val wide: Holder<Long> = Holder(1)
    val optional: Holder<Long>? = Holder(3)
    val sum: Long = wide.item + widen().item
    println("${sum}")
    if (optional != null) {
        println("${optional.item}")
    }
}
"#,
        b"3\n3\n",
    );
}

/// 期望类型与 operand 冲突时在 operand 上报告 L0084；没有期望类型时冲突的 operand 推导失败 L0144。
#[test]
fn expected_conflicts_report_on_the_operand_and_operand_conflicts_stay_l0144() {
    let directory = TestDirectory::create();
    for (name, body, code, span) in [
        (
            "expected",
            "val bad: Holder<String> = Holder(1)",
            "L0084",
            "1",
        ),
        ("operands", "val bad = Pair2(1, \"x\")", "L0144", "Pair2"),
    ] {
        let text = format!(
            "class Holder<T>(val item: T)\nclass Pair2<T>(val first: T, val second: T)\nfun main(): Unit {{ {body} }}\n"
        );
        let source = directory.join(&format!("{name}.ko"));
        fs::write(&source, &text).unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_kovenc"))
            .args([OsStr::new("--message-format=json"), OsStr::new("check")])
            .arg(&source)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1), "{name}: {output:?}");
        let records = String::from_utf8(output.stderr)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
            .collect::<Vec<_>>();
        let [record] = records.as_slice() else {
            panic!("{name}: exactly one diagnostic expected: {records:?}");
        };
        assert_eq!(record["code"], code, "{name}: {record}");
        let start = record["primary"]["byte_start"]
            .as_u64()
            .expect("primary byte start") as usize;
        let body_start = text.find(body).unwrap();
        assert_eq!(
            start,
            body_start + body.rfind(span).unwrap(),
            "{name}: {record}"
        );
    }
}
