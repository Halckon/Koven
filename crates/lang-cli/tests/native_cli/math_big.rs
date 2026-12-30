//! SPEC-1590：`koven.math` 的任意精度数值 `BigInt`、`BigDecimal`、`RoundingMode` 与 `MathError`。
//! 期望输出逐项来自交接文档的验收表、附件 69 条向量和 Python 整数商余（向零截断后恢复符号）对照。
use std::{ffi::OsStr, fs, process::Command};

use super::{TestDirectory, assert_both_native_entries};

#[test]
fn big_numbers_match_handoff_cases_on_both_entries() {
    assert_both_native_entries(
        include_str!("../fixtures/math-big-1590/cases.ko"),
        include_bytes!("../fixtures/math-big-1590/cases.stdout"),
    );
}

#[test]
fn big_numbers_match_ledger_ratio_vectors_on_both_entries() {
    assert_both_native_entries(
        include_str!("../fixtures/math-big-1590/ratio69.ko"),
        include_bytes!("../fixtures/math-big-1590/ratio69.stdout"),
    );
}

#[test]
fn big_numbers_match_seeded_random_oracle_on_both_entries() {
    assert_both_native_entries(
        include_str!("../fixtures/math-big-1590/random.ko"),
        include_bytes!("../fixtures/math-big-1590/random.stdout"),
    );
}

fn json_codes(arguments: &[&OsStr]) -> Vec<String> {
    let mut full = vec![OsStr::new("--message-format=json")];
    full.extend_from_slice(arguments);
    let output = Command::new(env!("CARGO_BIN_EXE_kovenc"))
        .args(&full)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    String::from_utf8(output.stderr)
        .unwrap()
        .lines()
        .map(|line| {
            serde_json::from_str::<serde_json::Value>(line).unwrap()["code"]
                .as_str()
                .unwrap()
                .to_owned()
        })
        .collect()
}

/// 用户源码不能直接构造（L0143），也不能读取或解构私有系数（L0080）；冒充 `koven.math` 包名与
/// `koven/math/big.ko` 路径的用户文件同样不能构造标准 `BigInt`。
#[test]
fn user_sources_cannot_forge_or_read_big_number_representation() {
    let directory = TestDirectory::create();
    let cases = [
        (
            "construct.ko",
            "import koven.math.*\nfun main(): Unit {\n    var raw = MutableList<Int>()\n    raw.add(0)\n    val forged = BigInt(true, raw)\n}\n",
            "L0143",
        ),
        (
            "decimal.ko",
            "import koven.math.*\nfun main(): Unit {\n    val forged = BigDecimal(false, MutableList<Int>(), 2)\n}\n",
            "L0143",
        ),
        (
            "field.ko",
            "import koven.math.*\nfun main(): Unit {\n    val x = BigDecimal.fromLong(5L)\n    println(\"${x.limbs.size}\")\n}\n",
            "L0080",
        ),
    ];
    for (name, text, code) in cases {
        let path = directory.join(name);
        fs::write(&path, text).unwrap();
        let codes = json_codes(&[OsStr::new("check"), path.as_os_str()]);
        assert!(
            codes.iter().any(|actual| actual == code),
            "{name}: {codes:?}"
        );
    }
    fs::create_dir_all(directory.join("src/koven/math")).unwrap();
    // 有用户源导入时才追加标准 big 源；冒充文件与标准源同包，仍不能构造。
    fs::write(
        directory.join("src/main.ko"),
        "import koven.math.*\nfun main(): Unit {}\n",
    )
    .unwrap();
    fs::write(
        directory.join("src/koven/math/big.ko"),
        "package koven.math\nfun forged(): BigInt = BigInt(false, MutableList<Int>())\n",
    )
    .unwrap();
    let manifest = directory.join("project.toml");
    fs::write(
        &manifest,
        "schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\nname = \"forged-big\"\nsource-roots = [\"src\"]\n",
    )
    .unwrap();
    let codes = json_codes(&[
        OsStr::new("check"),
        OsStr::new("--project"),
        manifest.as_os_str(),
    ]);
    assert!(codes.iter().any(|code| code == "L0143"), "{codes:?}");
}

/// SPEC-1590：没有导入 `koven.math.*` 或大数名称的程序不追加 big 源，大数名称照常未解析（L0080）；
/// 只精确导入 `koven.math.abs` 时同样不追加，原有函数不受影响。
#[test]
fn big_number_names_need_an_import_of_the_big_number_surface() {
    let directory = TestDirectory::create();
    for (name, text) in [
        (
            "plain.ko",
            "fun main(): Unit {\n    val x = BigInt.fromLong(1L)\n}\n",
        ),
        (
            "abs_only.ko",
            "import koven.math.abs\nfun main(): Unit {\n    val y = abs(-1)\n    val x = BigInt.fromLong(1L)\n}\n",
        ),
    ] {
        let path = directory.join(name);
        fs::write(&path, text).unwrap();
        let codes = json_codes(&[OsStr::new("check"), path.as_os_str()]);
        assert_eq!(codes, ["L0080"], "{name}");
    }
}

#[test]
fn exact_big_number_imports_load_the_source_on_both_entries() {
    assert_both_native_entries(
        "import koven.math.BigInt\nimport koven.math.abs\n\nfun main(): Unit {\n    println(BigInt.fromLong(-9223372036854775807L - 1L).abs().toString())\n    println(\"${abs(-2)}\")\n}\n",
        b"9223372036854775808\n2\n",
    );
}

/// 复审 P2：用户在 `koven.math.BigInt` 下声明的子包按最长 package 前缀解析；对它的精确导入与通配导入
/// 都不加载 big 源，用户函数照常解析和运行。
#[test]
fn user_subpackages_under_big_number_names_resolve_without_the_big_source() {
    let directory = TestDirectory::create();
    fs::create_dir_all(directory.join("src/koven/math/BigInt")).unwrap();
    fs::write(
        directory.join("src/koven/math/BigInt/helper.ko"),
        "package koven.math.BigInt\n\nfun helper(): Int = 7\n\nfun other(): Int = 8\n",
    )
    .unwrap();
    fs::write(
        directory.join("src/exact.ko"),
        "import koven.math.BigInt.helper\n\nfun exactValue(): Int = helper()\n",
    )
    .unwrap();
    fs::write(
        directory.join("src/main.ko"),
        "import koven.math.BigInt.*\n\nfun main(): Unit {\n    println(\"${exactValue()} ${other()}\")\n}\n",
    )
    .unwrap();
    let manifest = directory.join("project.toml");
    fs::write(
        &manifest,
        "schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\nname = \"big-subpackage\"\nsource-roots = [\"src\"]\n",
    )
    .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_kovenc"))
        .args([
            OsStr::new("run"),
            OsStr::new("--project"),
            manifest.as_os_str(),
            OsStr::new("--entry"),
            OsStr::new("main"),
        ])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(output.stdout, b"7 8\n");
}
