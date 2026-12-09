//! SPEC-0913：`koven.text` 的 `StringBuilder` 与 `buildString`。
//! 构造只发生在受信 text 标准源内，用户只能经 `buildString` 取得 inout 视图，
//! 内部存储始终是合法 UTF-8，因此 `toString` 的结果总是合法 String。
use super::*;

/// 多字节 UTF-8 追加、byteLength 计字节、clear 后重用；toString 返回独立副本。
#[test]
fn build_string_appends_utf8_counts_bytes_and_clears() {
    assert_both_native_entries(
        r#"
import koven.text.buildString

fun main(): Unit {
    val greeting = buildString { b ->
        b.append("héllo")
        b.append(", ")
        b.append("世界")
    }
    println(greeting)
    val sizes = buildString { b ->
        b.append("é")
        val first = b.byteLength()
        val snapshot = b.toString()
        b.append("!")
        b.append(snapshot)
        println("${first} ${b.byteLength()}")
    }
    println(sizes)
    val reset = buildString { b ->
        b.append("discard")
        b.clear()
        b.append("kept")
    }
    println(reset)
    println(buildString { b -> })
}
"#,
        "héllo, 世界\n2 5\né!é\nkept\n\n".as_bytes(),
    );
}

/// 用户代码不能构造 StringBuilder（否则可放入非法 UTF-8 字节），也看不到内部存储。
#[test]
fn user_code_cannot_construct_or_read_builder_storage() {
    for (name, text, code) in [
        (
            "construct",
            "import koven.text.StringBuilder\nfun main(): Unit { val b = StringBuilder(mutableListOf<UByte>(255u)) }",
            Some("L0143"),
        ),
        (
            "replace",
            "import koven.text.StringBuilder\nimport koven.text.buildString\nfun main(): Unit { val s = buildString { b -> b = StringBuilder(MutableList<UByte>()) } }",
            Some("L0143"),
        ),
        (
            "copy",
            "import koven.text.buildString\nfun main(): Unit { val s = buildString { b -> val c = b } }",
            Some("L0133"),
        ),
        (
            "storage",
            "import koven.text.buildString\nfun main(): Unit { val s = buildString { b -> val n = b.bytes.size } }",
            None,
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
        if let Some(code) = code {
            let errors = String::from_utf8(output.stderr).unwrap();
            assert!(
                errors.lines().any(|line| {
                    serde_json::from_str::<serde_json::Value>(line).unwrap()["code"] == code
                }),
                "{name}: {errors}"
            );
        }
    }
}

/// Char 与全部数值类型按插值文本追加；整数字面量按默认 Int 选中重载。
#[test]
fn append_overloads_write_display_text_of_chars_and_numbers() {
    assert_both_native_entries(
        r#"
import koven.text.buildString

fun main(): Unit {
    val byte: Byte = -1
    val short: Short = 2
    val ubyte: UByte = 255u
    val ushort: UShort = 4u
    val float: Float = 0.5f
    println(buildString { b ->
        b.append('é')
        b.append(42)
        b.append(' ')
        b.append(byte)
        b.append(short)
        b.append(7L)
        b.append(ubyte)
        b.append(ushort)
        b.append(9u)
        b.append(10uL)
        b.append(' ')
        b.append(float)
        b.append(' ')
        b.append(1.5)
    })
}
"#,
        "é42 -1272554910 0.5 1.5\n".as_bytes(),
    );
}

/// `StringBuilder` 是 move-only 的 owner：用户可在签名中写类型并转交 inout，但不能复制。
#[test]
fn builder_type_is_nameable_and_forwarded_by_inout() {
    assert_both_native_entries(
        r#"
import koven.text.StringBuilder
import koven.text.buildString

fun greet(inout builder: StringBuilder, name: String): Unit {
    builder.append("hi ")
    builder.append(name)
}

fun main(): Unit {
    println(buildString { b ->
        greet(&b, "koven")
        b.append('!')
    })
}
"#,
        b"hi koven!\n",
    );
}
