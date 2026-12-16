//! SPEC-0879：基础数学 `koven.math`。
//! 期望输出由 OpenJDK 25 的 `java.lang.Math` 生成，其 abs/min/max/sqrt/floor/ceil/rint 与
//! `kotlin.math` 的 abs/min/max/sqrt/floor/ceil/round 同语义；浮点文本已由 SPEC-0877 对齐 JVM。
use std::{ffi::OsStr, fs, process::Command};

use super::{TestDirectory, assert_both_native_entries, run};

#[test]
fn math_overloads_match_kotlin_math_on_both_entries() {
    assert_both_native_entries(
        include_str!("../fixtures/math-0879/cases.ko"),
        include_bytes!("../fixtures/math-0879/cases.stdout"),
    );
}

/// SPEC-0974：`pow` 可信扩展须显式 import，标量字面量与局部 receiver 均可调用；特殊值按 C11 附录 F
/// （`1.0.pow(NaN)` 与 `(-1.0).pow(±∞)` 为 1，不同于 JVM），不 abort。`Float.pow(Int)` 经 `Double` 计算，
/// `(-1.0f).pow(16777217)` 保留奇指数的负号（若把 `n` 先转为 `Float` 会变成偶数 16777216）。
#[test]
fn pow_extensions_follow_c_annex_f_on_both_entries() {
    assert_both_native_entries(
        r#"
import koven.math.pow

fun main(): Unit {
    val zero = 0.0
    val nan = zero / zero
    val inf = 1.0 / zero
    val x = 4.0
    val f = 4.0f
    println("${2.0.pow(10)} ${2.0f.pow(3)} ${x.pow(0.5)} ${f.pow(0.5f)}")
    println("${nan.pow(0)} ${1.0.pow(nan)} ${(-1.0).pow(inf)} ${(-1.0).pow(-inf)}")
    println("${(-8.0).pow(1.0 / 3.0)} ${0.0.pow(-1)} ${(-0.0).pow(-1)} ${(-2.0).pow(3)}")
    println("${(-1.0f).pow(16777217)} ${(-2.0f).pow(3)} ${nan.toFloat().pow(0)} ${2.0.pow(-1074)}")
}
"#,
        b"1024.0 8.0 2.0 2.0\n1.0 1.0 1.0 1.0\nNaN Infinity -Infinity -8.0\n-1.0 -8.0 1.0 4.9E-324\n",
    );
}

/// 整数 `abs(MIN_VALUE)` 沿 Guide 04 溢出规则 abort（不同于 Kotlin 的环绕），不 abort 的入口是 `checkedAbs`。
/// SPEC-0881：Float/Double 常量按位物化；`-0.0` 保留符号，常量间引用与对象内常量同样可用。
#[test]
fn float_constants_materialize_exact_bits_on_both_entries() {
    assert_both_native_entries(
        r#"
const val HALF: Float = -0.5f
const val NEGATIVE_ZERO: Double = -0.0
const val COPY: Double = +NEGATIVE_ZERO
object Limits { const val TINY: Double = 0.1 }

fun main(): Unit {
    println("${HALF} ${NEGATIVE_ZERO} ${COPY} ${Limits.TINY} ${1.0 / NEGATIVE_ZERO}")
}
"#,
        b"-0.5 -0.0 -0.0 0.1 -Infinity\n",
    );
}

#[test]
fn integer_abs_of_min_value_aborts() {
    let directory = TestDirectory::create();
    for (name, operand) in [
        ("int", "-2147483647 - 1"),
        ("long", "-9223372036854775807L - 1L"),
    ] {
        let source = directory.join(&format!("{name}.ko"));
        fs::write(
            &source,
            format!(
                "import koven.math.abs\nfun main(): Unit {{\n  println(\"before\")\n  val value = {operand}\n  println(\"${{abs(value)}}\")\n}}\n"
            ),
        )
        .unwrap();
        let executed = run([OsStr::new("run"), source.as_os_str()]);
        assert_eq!(executed.status.code(), Some(134), "{name}: {executed:?}");
        assert_eq!(executed.stdout, b"before\n", "{name}");
        assert!(
            String::from_utf8_lossy(&executed.stderr).starts_with("abort: "),
            "{name}: {executed:?}"
        );
    }
}

/// SPEC-0974：`pow` 的负例诊断。未 import 时扩展不存在（L0165）；`Int` receiver 没有 `pow`（L0080）；
/// 不做 widening（L0123）；用户同名顶层 `pow` 与 exact import 冲突（L0150），同普通函数。
#[test]
fn pow_extension_negative_cases_report_stable_codes() {
    let directory = TestDirectory::create();
    for (name, text, code) in [
        (
            "hidden",
            "fun main(): Unit { val v = 2.0.pow(2.0) }\n",
            "L0165",
        ),
        (
            "integer",
            "import koven.math.*\nfun main(): Unit { val v = 2.pow(3) }\n",
            "L0080",
        ),
        (
            "mixed",
            "import koven.math.pow\nfun main(): Unit { val v: Float = 2.0f.pow(2.0) }\n",
            "L0123",
        ),
        (
            "exact",
            "import koven.math.pow\nfun pow(a: Int, b: Int): Int = a * b\nfun main(): Unit { val v = pow(2, 3) }\n",
            "L0150",
        ),
    ] {
        let source = directory.join(&format!("{name}.ko"));
        fs::write(&source, text).unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_kovenc"))
            .args([
                OsStr::new("--message-format=json"),
                OsStr::new("check"),
                source.as_os_str(),
            ])
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1), "{name}: {output:?}");
        let errors = String::from_utf8(output.stderr).unwrap();
        let codes = errors
            .lines()
            .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap()["code"].clone())
            .collect::<Vec<_>>();
        assert_eq!(codes, [code], "{name}: {errors}");
    }
}

/// 数学原语只对宿主实际加载的 math 标准源授权；用户文件即使冒充同一包名与路径也不能调用。
#[test]
fn user_sources_cannot_call_math_primitives() {
    let directory = TestDirectory::create();
    let plain = directory.join("plain.ko");
    fs::write(
        &plain,
        "fun main(): Unit { val root = mathDoubleSqrt(4.0) }\n",
    )
    .unwrap();
    fs::create_dir_all(directory.join("src/koven/math")).unwrap();
    let forged = directory.join("src/koven/math/math.ko");
    fs::write(
        &forged,
        "package koven.math\nfun forged(x: Float): Float = mathFloatSqrt(x)\n",
    )
    .unwrap();
    let manifest = directory.join("project.toml");
    fs::write(
        &manifest,
        "schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\nname = \"forged-math\"\nsource-roots = [\"src\"]\n",
    )
    .unwrap();
    for arguments in [
        vec![OsStr::new("check"), plain.as_os_str()],
        vec![OsStr::new("check"), forged.as_os_str()],
        vec![
            OsStr::new("check"),
            OsStr::new("--project"),
            manifest.as_os_str(),
        ],
    ] {
        let mut full = vec![OsStr::new("--message-format=json")];
        full.extend(arguments);
        let output = Command::new(env!("CARGO_BIN_EXE_kovenc"))
            .args(&full)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        let errors = String::from_utf8(output.stderr).unwrap();
        assert!(
            errors
                .lines()
                .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
                .any(|record| record["code"] == "L0164"),
            "{errors}"
        );
    }
}
