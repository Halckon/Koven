//! SPEC-0288 Map/MutableMap 原生可执行文件运行测试。

use super::emit_link_and_run;
use crate::test_support::diagnostics::assert_diagnostic;

mod constant_operand_tests {
    //! Ordinary source to native only; no allocator replacement or SSA mutation.
    use super::emit_link_and_run;

    #[test]
    fn native_map_basic_grouped_local_and_borrow_keys_keep_storage_identity() {
        let source = r#"
fun inspect(numbers: MutableMap<Int, Int>, key: Int, words: MutableMap<String, Int>, word: String): Unit {
    if (numbers.contains((key))) { println("borrow int") }
    if (numbers.get((key)) == 7) { println("borrow get") }
    if (words.contains((word))) { println("borrow string") }
}
fun main(): Unit {
    var numbers = mutableMapOf<Int, Int>()
    numbers.put(1, 7)
    var words = mutableMapOf<String, Int>()
    words.put("key".clone(), 9)
    val key = 1
    val word = "key".clone()
    inspect(numbers, key, words, word)
    if (numbers.contains((key))) { println("local int") }
    if (words.get((word)) == 9) { println("local string") }
    if (numbers.remove((key)) == 7) { println("remove int") }
    if (words.remove((word)) == 9) { println("remove string") }
    println(word)
}
"#;
        let run = emit_link_and_run("map-basic-grouped-keys.ko", source, "main");
        assert!(run.status.success(), "{run:?}");
        assert_eq!(
        run.stdout,
        b"borrow int\nborrow get\nborrow string\nlocal int\nlocal string\nremove int\nremove string\nkey\n"
    );
        assert!(run.stderr.is_empty(), "{run:?}");
    }

    #[test]
    fn native_map_constant_grouped_char_and_string_keys_use_materialization() {
        let source = r#"
const val HIT: Char = '中'
const val MISS: Char = 'b'
const val WORD: String = "key"
fun main(): Unit {
    var chars = mutableMapOf<Char, Int>()
    chars.put(HIT, 7)
    if (chars.contains((HIT)) && !chars.contains(MISS)) { println("char contains") }
    if (chars.get((HIT)) == 7 && chars[(HIT)] == 7) { println("char get") }
    if (chars.remove((HIT)) == 7 && !chars.contains(HIT)) { println("char remove") }
    var words = mutableMapOf<String, Int>()
    words.put(WORD, 9)
    if (words.contains((WORD))) { println("string contains") }
    if (words.get((WORD)) == 9) { println("string get") }
    if (words.remove((WORD)) == 9) { println("string remove") }
    println(WORD)
}
"#;
        let run = emit_link_and_run("map-constant-grouped-keys.ko", source, "main");
        assert!(run.status.success(), "{run:?}");
        assert_eq!(
        run.stdout,
        b"char contains\nchar get\nchar remove\nstring contains\nstring get\nstring remove\nkey\n"
    );
        assert!(run.stderr.is_empty(), "{run:?}");
    }
}

#[test]
fn native_map_owned_remove_strings_and_inline_values_have_conditional_drops() {
    let source = r#"
value class Text(val text: String)
fun entry(): Unit {
 var strings = mutableMapOf<String, String>()
 strings.put("key".clone(), "value".clone())
 val key = "key".clone()
 val removed = strings.remove(key)
 if (removed != null) { println("string present") }
 val taken = removed!!
 println(taken)
 strings.remove(key)
 strings.put("unused".clone(), "unused value".clone())
 val unused = strings.remove("unused")
 var texts = mutableMapOf<Int, Text>()
 texts.put(1, Text("inline".clone()))
 val inline = texts.remove(1)!!
 println("inline taken")
 texts.remove(1)
 texts.put(2, Text("unused inline".clone()))
 val unusedInline = texts.remove(2)
 println(key)
}
"#;
    let llvm = super::boxed_enum_tests::lower_to_llvm("map_owned_remove.ko", source);
    let run = super::boxed_enum_tests::run_counted_allocations(&llvm, 9);
    assert!(run.status.success(), "{run:?}");
    assert_eq!(run.stdout, b"string present\nvalue\ninline taken\nkey\n");
}

#[test]
fn native_map_owned_remove_resource_preserves_lexical_cleanup() {
    let source = r#"
class Resource(val n: Int) {
 deinit() { if (n == 1) { println("one") } else { println("two") } }
}


fun entry(): Unit {
 var m = mutableMapOf<Int, Resource>()
 m.put(1, Resource(1))
 val removed = m.remove(1)
 m.put(2, Resource(2))
 val missing = m.remove(99)
 println("before block exit")
}
"#;
    let llvm = super::boxed_enum_tests::lower_to_llvm("map_resource_remove.ko", source);
    let run = super::boxed_enum_tests::run_counted_allocations(&llvm, 3);
    assert!(run.status.success(), "{run:?}");
    assert_eq!(run.stdout, b"before block exit\none\ntwo\n");
}

#[test]
fn native_map_owned_remove_missing_assertion_aborts() {
    let run = emit_link_and_run(
        "map_owned_missing.ko",
        "fun main(): Unit {\n var m = mutableMapOf<Int, String>()\n val absent = m.remove(1)!!\n println(absent)\n}",
        "main",
    );
    assert!(!run.status.success(), "{run:?}");
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        assert_eq!(run.status.signal(), Some(6));
    }
}

#[test]
fn native_map_put_preserves_copyable_key_and_value_bindings() {
    let text = r#"
value class Count(val n: Int)
fun main(): Unit {
 var numbers = mutableMapOf<Int, Int>()
 val key = 1
 val value = 0
 numbers.put(key, value)
 if (numbers[key] == value && key == 1) { println("put reused") }
 numbers[key] = value
 if (numbers[key]!! == value) { println("assignment reused") }
 var counts = mutableMapOf<Int, Count>()
 val count = Count(0)
 counts.put(key, count)
 val queried = counts[key]!!
 if (count.n == 0 && queried.n == 0) { println("aggregate reused") }
}
"#;
    let run = emit_link_and_run("map_copyable_put_bindings.ko", text, "main");
    assert!(run.status.success(), "{run:?}");
    assert_eq!(
        run.stdout,
        b"put reused\nassignment reused\naggregate reused\n"
    );
}

#[test]
fn native_map_copyable_queries_preserve_missing_zero_and_false() {
    let text = r#"
fun main(): Unit {
 var numbers = mutableMapOf<String, Int>()
 numbers.put("zero".clone(), 0)
 val key = "zero".clone()
 val hit = numbers[key]
 val missing = numbers.get("absent")
 val otherMissing = numbers["other"]
 if (hit != null && hit == 0 && missing == null) { println("zero present") }
 if (missing == otherMissing && hit != missing && 0 == hit) { println("nullable equality") }
 if (hit != null) { if (hit + 1 == 1) { println("narrowed") } }
 if (hit!! == 0 && hit!! == 0) { println("copy assertion") }
 if (numbers.remove(key) == 0 && numbers.remove(key) == null) { println("remove") }
 println(key)
 var flags = mutableMapOf<Boolean, Boolean>()
 flags.put(true, false)
 val flag = flags[true]
 val absent = flags[false]
 val assertedFlag = flags[true]!!
 if (flag != null && flag == false && !assertedFlag && absent == null) { println("false present") }
}
"#;
    let run = emit_link_and_run("map_copyable_nullable.ko", text, "main");
    assert!(run.status.success(), "{run:?}");
    assert_eq!(
        run.stdout,
        b"zero present\nnullable equality\nnarrowed\ncopy assertion\nremove\nzero\nfalse present\n"
    );
}

#[test]
fn native_map_copyable_value_class_queries_keep_generic_payload_layout() {
    let text = r#"
value class Count(val n: Int)
fun main(): Unit {
 var m = mutableMapOf<Int, Count>()
 m.put(1, Count(0))
 val result = m[1]
 if (m[2] == null && result != null) { println("present count") }
 val payload = result!!
 if (payload.n == 0) { println("payload zero") }
 val removed = m.remove(1)
 val taken = removed!!
 if (taken.n == 0 && m[1] == null) { println("removed count") }
}
"#;
    let run = emit_link_and_run("map_value_class_nullable.ko", text, "main");
    assert!(run.status.success(), "{run:?}");
    assert_eq!(run.stdout, b"present count\npayload zero\nremoved count\n");
}

#[test]
fn native_map_copyable_missing_assertion_aborts() {
    let run = emit_link_and_run(
        "map_missing_assertion.ko",
        "fun main(): Unit {\n val m = mapOf<Int, Int>()\n m[1]!!\n}",
        "main",
    );
    assert!(!run.status.success(), "{run:?}");
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        assert_eq!(run.status.signal(), Some(6));
    }
}

#[test]
fn native_map_borrows_reusable_string_query_key() {
    let text = "fun check(m: Map<String, Int>, key: String): Unit {\n m.contains(key)\n m.contains(key)\n println(key)\n}\nfun main(): Unit {\n val m = mapOf<String, Int>()\n val key = \"query\".clone()\n check(m, key)\n println(key)\n}";
    let run = emit_link_and_run("map_key_borrow.ko", text, "main");
    assert!(run.status.success(), "{run:?}");
    assert_eq!(run.stdout, b"query\nquery\n");
}

#[test]
fn native_map_drops_move_only_entries_on_overwrite_and_scope_exit() {
    let text = "class Resource(val n: Int) {\n deinit() { if (n == 1) { println(\"1\") }\n if (n == 2) { println(\"2\") }\n if (n == 3) { println(\"3\") } }\n}\nfun main(): Unit {\n var m = mutableMapOf<String, Resource>()\n m.put(\"a\".clone(), Resource(1))\n m.put(\"a\".clone(), Resource(2))\n m.put(\"b\".clone(), Resource(3))\n}";
    let run = emit_link_and_run("map_drop.ko", text, "main");
    assert!(run.status.success(), "{run:?}");
    let output = String::from_utf8(run.stdout).unwrap();
    assert_diagnostic!(
        output.starts_with("1\n"),
        "overwritten value must drop at replacement: {output}"
    );
    let mut lines = output.lines().collect::<Vec<_>>();
    lines.sort();
    assert_eq!(lines, ["1", "2", "3"]);
    let counted_source = text.replace("fun main()", "fun entry()");
    let llvm = super::boxed_enum_tests::lower_to_llvm("map_drop.ko", &counted_source);
    let counted = super::boxed_enum_tests::run_counted_allocations(&llvm, 7);
    assert!(counted.status.success(), "{counted:?}");
}

#[test]
fn native_map_string_values_drop_without_copying() {
    let text = "fun entry(): Unit {\n var m = mutableMapOf<String, String>()\n m.put(\"key\".clone(), \"first\".clone())\n m.put(\"key\".clone(), \"second\".clone())\n if (m.contains(\"key\")) { println(\"present\") }\n}";
    let llvm = super::boxed_enum_tests::lower_to_llvm("map_string_values.ko", text);
    let counted = super::boxed_enum_tests::run_counted_allocations(&llvm, 5);
    assert!(counted.status.success(), "{counted:?}");
    assert_eq!(counted.stdout, b"present\n");
}

#[test]
fn native_map_remove_delivers_owned_value_and_preserves_colliding_entry() {
    let text = "class Payload(val n: Int)\nfun entry(): Unit {\n var m = mutableMapOf<Int, Payload>()\n m.put(1, Payload(1))\n m.put(17, Payload(17))\n val removed = m.remove(1)\n if (removed != null) { println(\"removed\") }\n if (m.contains(17)) { println(\"collision survives\") }\n m.put(1, Payload(2))\n if (m.size == 2) { println(\"tombstone reused\") }\n m.remove(99)\n}";
    let llvm = super::boxed_enum_tests::lower_to_llvm("map_remove_owner.ko", text);
    let counted = super::boxed_enum_tests::run_counted_allocations(&llvm, 4);
    assert!(counted.status.success(), "{counted:?}");
    assert_eq!(
        counted.stdout,
        b"removed\ncollision survives\ntombstone reused\n"
    );
}

#[test]
fn native_map_churn_reclaims_deleted_slots_without_hanging() {
    let mut text = String::from(
        "class Payload {}\nfun entry(): Unit {\n var m = mutableMapOf<Int, Payload>()\n",
    );
    for key in 0..32 {
        text.push_str(&format!(" m.put({key}, Payload())\n m.remove({key})\n"));
    }
    text.push_str(" if (m.size == 0) { println(\"empty\") }\n if (!m.contains(99)) { println(\"missing\") }\n}");
    let llvm = super::boxed_enum_tests::lower_to_llvm("map_tombstones.ko", &text);
    // 32 payloads, the initial buffer and one rehash at 12 used/deleted slots.
    let counted = super::boxed_enum_tests::run_counted_allocations(&llvm, 34);
    assert!(counted.status.success(), "{counted:?}");
    assert_eq!(counted.stdout, b"empty\nmissing\n");
}

#[test]
fn native_map_reused_tombstones_do_not_trigger_spurious_growth() {
    let mut text = String::from(
        "class Payload {}\nfun entry(): Unit {\n var m = mutableMapOf<Int, Payload>()\n",
    );
    for _ in 0..32 {
        text.push_str(" m.put(1, Payload())\n m.remove(1)\n");
    }
    text.push_str("}\n");
    let llvm = super::boxed_enum_tests::lower_to_llvm("map_repeated_tombstone.ko", &text);
    let counted = super::boxed_enum_tests::run_counted_allocations(&llvm, 33);
    assert!(counted.status.success(), "{counted:?}");
}

#[test]
fn native_map_growth_moves_owners_without_dropping_entries() {
    let mut text = String::from(
        "class Payload {}\nfun entry(): Unit {\n var m = mutableMapOf<Int, Payload>()\n",
    );
    for key in 0..20 {
        text.push_str(&format!(" m.put({key}, Payload())\n"));
    }
    for key in 0..20 {
        text.push_str(&format!(
            " if (m.contains({key})) {{ println(\"present\") }}\n"
        ));
    }
    text.push_str(" if (m.size == 20) { println(\"size 20\") }\n}");
    let llvm = super::boxed_enum_tests::lower_to_llvm("map_growth_owners.ko", &text);
    let counted = super::boxed_enum_tests::run_counted_allocations(&llvm, 22);
    assert!(counted.status.success(), "{counted:?}");
    assert_eq!(
        counted.stdout,
        format!("{}size 20\n", "present\n".repeat(20)).as_bytes()
    );
}

#[test]
fn native_map_boolean_and_char_keys_use_exact_equality() {
    let text = "const val ASCII: Char = 'a'\nconst val UNICODE: Char = '中'\nconst val ABSENT: Char = 'b'\nfun main(): Unit {\n var flags = mutableMapOf<Boolean, Int>()\n flags.put(true, 1)\n flags.put(false, 2)\n if (flags.size == 2 && flags.contains(true) && flags.contains(false)) { println(\"flags\") }\n var chars = mutableMapOf<Char, String>()\n chars.put(ASCII, \"ascii\".clone())\n chars.put(UNICODE, \"unicode\".clone())\n if (chars.size == 2 && chars.contains(UNICODE) && !chars.contains(ABSENT)) { println(\"chars\") }\n}";
    let run = emit_link_and_run("map_scalar_keys.ko", text, "main");
    assert!(run.status.success(), "{run:?}");
    assert_eq!(run.stdout, b"flags\nchars\n");
}

#[test]
fn native_map_short_circuit_queries_clean_up_both_exits() {
    let mut text = String::new();
    for (name, condition, marker) in [
        ("andSkip", "m.contains(2) && m.contains(1)", "unexpected"),
        ("andEvaluate", "m.contains(1) && m.contains(1)", "and"),
        ("orSkip", "m.contains(1) || m.contains(2)", "or skip"),
        (
            "orEvaluate",
            "m.contains(2) || m.contains(1)",
            "or evaluate",
        ),
    ] {
        text.push_str(&format!("fun {name}(): Unit {{\n var m = mutableMapOf<Int, String>()\n m.put(1, \"value\".clone())\n if ({condition}) {{ println(\"{marker}\") }}\n}}\n"));
    }
    text.push_str("fun entry(): Unit {\n andSkip()\n andEvaluate()\n orSkip()\n orEvaluate()\n}");
    let llvm = super::boxed_enum_tests::lower_to_llvm("map_short_circuit.ko", &text);
    let counted = super::boxed_enum_tests::run_counted_allocations(&llvm, 8);
    assert!(counted.status.success(), "{counted:?}");
    assert_eq!(counted.stdout, b"and\nor skip\nor evaluate\n");
}

#[test]
fn native_map_empty_construction_and_size() {
    let text = r#"
        fun main(): Unit {
            val m: Map<Int, Int> = mapOf<Int, Int>()
            if (m.size == 0) {
                println("size 0")
            }
            if (!m.contains(42)) {
                println("not contains")
            }
        }
    "#;
    let run = emit_link_and_run("map_empty.ko", text, "main");
    assert!(run.status.success(), "{run:?}");
    let stdout = String::from_utf8(run.stdout).expect("utf8 stdout");
    assert_eq!(stdout, "size 0\nnot contains\n");
}

#[test]
fn native_map_size_delivers_a_borrowed_integer_to_a_normal_function() {
    let text = r#"
fun observe(size: Int): Unit {
    if (size == 0) { println("empty") }
    if (size == 1) { println("one") }
}
fun main(): Unit {
    val immutable = mapOf<Int, Int>()
    observe(immutable.size)
    var mutable = mutableMapOf<Int, Int>()
    mutable.put(1, 7)
    observe((mutable.size))
}
"#;
    let run = emit_link_and_run("map-size-borrow-temporary.ko", text, "main");
    super::boxed_enum_tests::assert_success(&run, b"empty\none\n");
}

#[test]
fn native_mutable_map_put_and_lookup() {
    let text = r#"
        fun main(): Unit {
            var mm: MutableMap<Int, Int> = mutableMapOf<Int, Int>()
            mm.put(1, 100)
            mm.put(2, 200)
            if (mm.size == 2) {
                println("size 2")
            }
            if (mm.contains(1)) {
                println("has 1")
            }
            if (!mm.contains(99)) {
                println("no 99")
            }
            val v1: Int? = mm[1]
            if (v1 == 100) {
                println("val1 100")
            }
            mm[3] = 300
            if (mm.size == 3) {
                println("size 3")
            }
            val v3: Int? = mm[3]
            if (v3 == 300) {
                println("val3 300")
            }
        }
    "#;
    let run = emit_link_and_run("map_put.ko", text, "main");
    assert!(run.status.success(), "{run:?}");
    let stdout = String::from_utf8(run.stdout).expect("utf8 stdout");
    assert_eq!(stdout, "size 2\nhas 1\nno 99\nval1 100\nsize 3\nval3 300\n");
}

#[test]
fn native_mutable_map_overwrite_key() {
    let text = r#"
        fun main(): Unit {
            var mm: MutableMap<Int, Int> = mutableMapOf<Int, Int>()
            mm.put(1, 10)
            mm.put(1, 20)
            if (mm.size == 1) {
                println("size 1")
            }
            val v: Int? = mm[1]
            if (v == 20) {
                println("val 20")
            }
        }
    "#;
    let run = emit_link_and_run("map_overwrite.ko", text, "main");
    assert!(run.status.success(), "{run:?}");
    let stdout = String::from_utf8(run.stdout).expect("utf8 stdout");
    assert_eq!(stdout, "size 1\nval 20\n");
}

#[test]
fn native_mutable_map_remove_key() {
    let text = r#"
        fun main(): Unit {
            var mm: MutableMap<Int, Int> = mutableMapOf<Int, Int>()
            mm.put(1, 10)
            mm.put(2, 20)
            mm.remove(1)
            if (mm.size == 1) {
                println("size 1 after rem")
            }
            if (!mm.contains(1)) {
                println("no 1")
            }
            if (mm.contains(2)) {
                println("has 2")
            }
            // 墓碑复用：重新插入 1
            mm.put(1, 100)
            if (mm.size == 2) {
                println("size 2 re-insert")
            }
            val v1: Int? = mm[1]
            if (v1 == 100) {
                println("val1 100")
            }
        }
    "#;
    let run = emit_link_and_run("map_remove.ko", text, "main");
    assert!(run.status.success(), "{run:?}");
    let stdout = String::from_utf8(run.stdout).expect("utf8 stdout");
    assert_eq!(
        stdout,
        "size 1 after rem\nno 1\nhas 2\nsize 2 re-insert\nval1 100\n"
    );
}

#[test]
fn native_mutable_map_growth_and_rehash() {
    let text = r#"
        fun main(): Unit {
            var mm: MutableMap<Int, Int> = mutableMapOf<Int, Int>()
            // 插入 20 个条目以触发超过 16 初始容量的扩容与重哈希
            mm.put(0, 0)
            mm.put(1, 10)
            mm.put(2, 20)
            mm.put(3, 30)
            mm.put(4, 40)
            mm.put(5, 50)
            mm.put(6, 60)
            mm.put(7, 70)
            mm.put(8, 80)
            mm.put(9, 90)
            mm.put(10, 100)
            mm.put(11, 110)
            mm.put(12, 120)
            mm.put(13, 130)
            mm.put(14, 140)
            mm.put(15, 150)
            mm.put(16, 160)
            mm.put(17, 170)
            mm.put(18, 180)
            mm.put(19, 190)

            if (mm.size == 20) {
                println("size 20")
            }
            val v0: Int? = mm[0]
            val v10: Int? = mm[10]
            val v19: Int? = mm[19]
            if (v0 == 0) {
                println("v0 ok")
            }
            if (v10 == 100) {
                println("v10 ok")
            }
            if (v19 == 190) {
                println("v19 ok")
            }
        }
    "#;
    let run = emit_link_and_run("map_grow.ko", text, "main");
    assert!(run.status.success(), "{run:?}");
    let stdout = String::from_utf8(run.stdout).expect("utf8 stdout");
    assert_eq!(stdout, "size 20\nv0 ok\nv10 ok\nv19 ok\n");
}

#[test]
fn native_mutable_map_string_keys() {
    let text = r#"
        fun main(): Unit {
            var sm: MutableMap<String, Int> = mutableMapOf<String, Int>()
            sm.put("hello", 1)
            sm.put("world", 2)
            if (sm.size == 2) {
                println("str size 2")
            }
            if (sm.contains("hello")) {
                println("has hello")
            }
            if (!sm.contains("foo")) {
                println("no foo")
            }
            val h: Int? = sm["hello"]
            if (h == 1) {
                println("hello is 1")
            }
            sm.remove("hello")
            if (!sm.contains("hello")) {
                println("hello removed")
            }
            if (sm.size == 1) {
                println("str size 1")
            }
        }
    "#;
    let run = emit_link_and_run("map_string.ko", text, "main");
    assert!(run.status.success(), "{run:?}");
    let stdout = String::from_utf8(run.stdout).expect("utf8 stdout");
    assert_eq!(
        stdout,
        "str size 2\nhas hello\nno foo\nhello is 1\nhello removed\nstr size 1\n"
    );
}

#[test]
fn native_map_operands_follow_argument_control_flow() {
    let run = emit_link_and_run(
        "map_argument_cfg.ko",
        r#"
fun main(): Unit {
 var m = mutableMapOf<Int, Int>()
 m.put(if (true) { 1 } else { 2 }, if (false) { 4 } else { 3 })
 if (m.size == 1) { println("put") }
 if (m.get(if (true) { 1 } else { 2 }) == 3) { println("get") }
 if (m.contains(if (false) { 2 } else { 1 })) { println("contains") }
 if (m.remove(if (true) { 1 } else { 2 }) == 3) { println("remove") }
 if (m.size == 0) { println("empty") }
 var strings = mutableMapOf<String, Int>()
 val key = "key".clone()
 strings.put(key, if (true) { 3 } else { 4 })
 strings.put("key".clone(), if (false) { 4 } else { 5 })
 if (strings.size == 1 && strings.get("key") == 5) { println("string key") }
}
"#,
        "main",
    );
    assert!(run.status.success(), "{run:?}");
    assert_eq!(
        run.stdout,
        b"put\nget\ncontains\nremove\nempty\nstring key\n"
    );
}

#[test]
fn native_map_mutation_collects_drop_glue_before_abort() {
    for (declarations, body) in [
        (
            "class Resource(val n: Int) { deinit() { println(\"drop\") } }",
            "var m = mutableMapOf<Int, Resource>()\n m.put(1, Resource(1))\n error(\"stop\")",
        ),
        (
            "",
            "var m = mutableMapOf<String, Int>()\n val key = \"key\".clone()\n m.remove(key)\n error(key)",
        ),
    ] {
        let text = format!("{declarations}\nfun main(): Unit {{\n {body}\n}}");
        let run = emit_link_and_run("map_abort_drop_glue.ko", &text, "main");
        assert!(!run.status.success(), "{run:?}");
        #[cfg(unix)]
        {
            use std::os::unix::process::ExitStatusExt;
            assert_eq!(run.status.signal(), Some(6));
        }
    }
}

#[test]
fn native_map_put_control_exit_single_runs_normal_sources() {
    for (name, text, expected) in map_put_control_exit_cases() {
        let run = emit_link_and_run(&name, &text, "entry");
        assert!(run.status.success(), "{name}: {run:?}");
        assert_eq!(run.stdout, expected.as_bytes(), "{name}");
    }
}

#[test]
fn native_map_put_control_exit_unit_runs_normal_sources() {
    use lang_frontend::{
        name_resolution::{
            SourceUnitInput, index_compilation_unit, resolve_compilation_unit_names,
        },
        ownership_checking::check_compilation_unit_ownership,
        type_checking::check_compilation_unit_types,
    };

    for (name, text, expected) in map_put_control_exit_cases() {
        let mut sources = super::SourceMap::new();
        let source = sources
            .add_source("p/entry.ko", format!("package p\n{text}"))
            .unwrap();
        let parsed = super::parse_file(&sources, &super::lex(&sources, source).unwrap()).unwrap();
        assert!(
            parsed.diagnostics().is_empty(),
            "{name}: {:?}",
            parsed.diagnostics()
        );
        let inputs = [SourceUnitInput::new("root", "p/entry.ko", source, &parsed)];
        let (environment, types) = super::standard_environments();
        let index = index_compilation_unit(&sources, &inputs).unwrap();
        let names = resolve_compilation_unit_names(&sources, &inputs, &index, &environment)
            .unwrap()
            .validate()
            .unwrap();
        let typed = check_compilation_unit_types(&sources, &inputs, &names, &types)
            .unwrap()
            .validate()
            .unwrap();
        let owned = check_compilation_unit_ownership(&sources, &inputs, &names, &types, &typed)
            .unwrap()
            .validate()
            .unwrap();
        let entry = names
            .names()
            .index()
            .declarations()
            .iter()
            .find(|declaration| declaration.name() == "entry")
            .unwrap()
            .id();
        let directory = super::TestDirectory::create();
        let object = directory.join("map-put-exit.o");
        let executable = directory.join("map-put-exit");
        crate::emit_native_unit_object(
            &sources, &inputs, &names, &types, &typed, &owned, entry, &object,
        )
        .unwrap_or_else(|error| panic!("{name}: {error:?}"));
        let linked = super::Command::new(crate::test_support::clang())
            .arg(&object)
            .arg("-o")
            .arg(&executable)
            .output()
            .unwrap();
        assert!(linked.status.success(), "{name}: {linked:?}");
        let run = super::Command::new(&executable).output().unwrap();
        assert!(run.status.success(), "{name}: {run:?}");
        assert_eq!(run.stdout, expected.as_bytes(), "{name}");
    }
}

fn map_put_control_exit_cases() -> Vec<(String, String, String)> {
    let mut cases = Vec::new();
    for (name, operand, completes) in [
        ("mixed", "if (flag) { return } else { 8 }", true),
        ("mixed_reversed", "if (flag) { 8 } else { return }", true),
        ("both", "if (flag) { return } else { return }", false),
        ("direct", "return", false),
    ] {
        for key_exits in [false, true] {
            let operation = if key_exits {
                format!("m.put({operand}, later())")
            } else {
                format!("m.put(8, {operand})")
            };
            let text = format!(
                "fun later(): Int {{ println(\"later\"); return 8 }}\nfun inspect(own flag: Boolean): Unit {{\n var m = mutableMapOf<Int, Int>()\n {operation}\n if (m[8] != 8) {{ error(\"wrong entry\") }}\n println(\"after\")\n}}\nfun entry(): Unit {{ inspect(false); inspect(true); println(\"done\") }}"
            );
            let expected = if completes {
                if key_exits {
                    "later\nafter\ndone\n"
                } else {
                    "after\ndone\n"
                }
            } else {
                "done\n"
            };
            cases.push((format!("{name}-key-{key_exits}"), text, expected.into()));
        }
    }
    cases.push((
        "key-then-value".into(),
        "fun inspect(own flag: Boolean, own other: Boolean): Unit {\n var m = mutableMapOf<Int, Int>()\n m.put(if (flag) { return } else { 8 }, if (other) { return } else { 8 })\n if (m[8] != 8) { error(\"wrong entry\") }\n println(\"after\")\n}\nfun entry(): Unit { inspect(false, false); inspect(false, true); inspect(true, false); inspect(true, true); println(\"done\") }".into(),
        "after\ndone\n".into(),
    ));
    for operand in [
        "if (flag) { 7 } else { 8 }",
        "when (flag) { true -> 7; false -> 8 }",
        "if (flag && (flag || false)) { 7 } else { 8 }",
    ] {
        let text = format!(
            "fun inspect(own flag: Boolean): Unit {{\n var m = mutableMapOf<Int, Int>()\n m.put(1, {operand})\n if (m[1] == 7) {{ println(\"seven\") }} else {{ println(\"eight\") }}\n}}\nfun entry(): Unit {{ inspect(false); inspect(true) }}"
        );
        cases.push((operand.into(), text, "eight\nseven\n".into()));
    }
    for key in ["\"key\".clone()", "key", "(key)"] {
        let text = format!(
            "class Resource(val label: String) {{ deinit() {{ println(label) }} }}\nfun inspect(own flag: Boolean): Unit {{\n var m = mutableMapOf<String, Resource>()\n m.put(\"key\".clone(), Resource(\"old\"))\n val key = \"key\".clone()\n m.put({key}, if (flag) {{ return }} else {{ Resource(\"new\") }})\n println(\"after\")\n}}\nfun entry(): Unit {{ inspect(false); inspect(true); println(\"done\") }}"
        );
        cases.push((
            format!("resource-{key}"),
            text,
            "old\nafter\nnew\nold\ndone\n".into(),
        ));
    }
    cases
}

#[test]
fn native_map_membership_frees_keys_on_normal_and_early_paths() {
    let source = r#"
fun key(): String = "live".clone()
fun table(): Map<String, Int> = mapOf<String, Int>()
fun query(stop: Boolean): Boolean {
    return key() !in (if (stop) { return false } else { table() })
}
fun borrowed(borrow key: String, stop: Boolean): Boolean {
    return key in (if (stop) { return true } else { table() })
}
fun entry(): Unit {
    if (query(true) || !query(false)) { error("temporary paths") }
    val word = key()
    if (!borrowed(word, true) || borrowed(word, false)) { error("borrowed paths") }
    println(word)
}
"#;
    let llvm = super::boxed_enum_tests::lower_to_llvm("map_membership_key_drops.ko", source);
    // The early temporary is first. Each completed query drops its own Map buckets.
    // The normal temporary is released after its Map, then the caller's key last.
    let run = super::boxed_enum_tests::run_counted_allocations_in_order(&llvm, &[0, 2, 1, 4, 3]);
    super::boxed_enum_tests::assert_success(&run, b"live\n");
}

#[test]
fn map_structural_key_ir_reuses_helpers_for_repeated_field_types() {
    let source = r#"
value class Leaf(val index: Int)
value class Branch(val left: Leaf, val right: Leaf)
value class Key(val left: Branch, val right: Branch)
fun entry(): Unit {
    var table = mutableMapOf<Key, Int>()
    val key = Key(Branch(Leaf(1), Leaf(2)), Branch(Leaf(3), Leaf(4)))
    table.put(key, 9)
    if (table.get(key) != 9) { error("lookup") }
}
"#;
    let llvm = super::boxed_enum_tests::lower_to_llvm("map_structural_key_helpers.ko", source);
    for operation in ["hash", "equal"] {
        let symbol = format!("@koven.map.{operation}.t");
        let definitions = llvm
            .lines()
            .filter(|line| line.starts_with("define internal ") && line.contains(&symbol))
            .count();
        assert_eq!(definitions, 3, "one {operation} helper for each aggregate");
    }
}

#[test]
fn native_map_structural_string_key_releases_each_allocation_once() {
    let source = r#"
value class MetricKey(val region: String, val tier: Int)
fun entry(): Unit {
    var table = mutableMapOf<MetricKey, Int>()
    table.put(MetricKey("us".clone(), 1), 10)
    val query = MetricKey("us".clone(), 1)
    if (table.get(query) != 10) { error("read") }
    table.put(MetricKey("us".clone(), 1), 20)
    if (table.remove(query) != 20) { error("remove") }
    table.put(MetricKey("eu".clone(), 2), 30)
    if (table.contains(query)) { error("query key remains borrowed") }
    println("string key")
}
"#;
    let llvm = super::boxed_enum_tests::lower_to_llvm("map_structural_key_drops.ko", source);
    // One table and four independently allocated String fields.
    let counted = super::boxed_enum_tests::run_counted_allocations(&llvm, 5);
    super::boxed_enum_tests::assert_success(&counted, b"string key\n");
}

#[test]
fn map_key_helpers_skip_empty_enum_payload_memory() {
    let llvm = super::boxed_enum_tests::lower_to_llvm(
        "map-key-empty-payload.ko",
        r#"
enum class Key { Full(value: Int), Empty }
fun entry(): Unit {
    var table = mutableMapOf<Key, Int>()
    table.put(Key.Full(7), 5)
    if (table.contains(Key.Empty)) { println("empty") }
}
"#,
    );
    for helper in ["@koven.map.hash.t", "@koven.map.equal.t"] {
        let body = llvm
            .split("\ndefine ")
            .find(|definition| {
                definition
                    .lines()
                    .next()
                    .is_some_and(|head| head.contains(helper))
            })
            .unwrap_or_else(|| panic!("missing {helper} helper\n{llvm}"));
        let (_, cases) = body.split_once("\ncase0:").expect("nonempty variant");
        let (full, empty) = cases.split_once("\ncase1:").expect("empty variant");
        let (empty, _) = empty.split_once("\n}").expect("helper end");
        assert!(
            full.contains("load "),
            "{helper} must load its active payload\n{full}"
        );
        for instruction in ["alloca ", "getelementptr ", "load ", "store "] {
            assert!(
                !empty.contains(instruction),
                "{helper} empty variant contains {instruction:?}\n{empty}"
            );
        }
    }
}

#[test]
fn native_enum_map_keys_release_each_string_and_table_allocation() {
    let source = r#"
enum class Part { Text(text: String), Unset }
enum class Key { Name(part: Part), Alias(part: Part), Empty }

fun entry(): Unit {
    var table = mutableMapOf<Key, Int>()
    table.put(Key.Name(Part.Text("北\0部".clone())), 10)
    val query = Key.Name(Part.Text("北\0部".clone()))
    table.put(Key.Alias(Part.Text("北\0部".clone())), 12)
    table.put(Key.Name(Part.Text("北\0部".clone())), 20)
    if (table.remove(query) != 20 || query in table) { error("remove active String") }
    if (Key.Alias(Part.Text("北\0部")) !in table) { error("preserve other tag") }
    table.put(Key.Empty, 30)
    println("enum key allocations")
}
"#;
    let llvm = super::boxed_enum_tests::lower_to_llvm("enum_map_key_drops.ko", source);
    // The map buffer and four owner Strings returned by clone.
    let run = super::boxed_enum_tests::run_counted_allocations(&llvm, 5);
    super::boxed_enum_tests::assert_success(&run, b"enum key allocations\n");
}

#[test]
fn native_nullable_string_keys_release_each_key_and_query_once() {
    let source = r#"
value class Field(val text: String?, val lane: Int?)
fun make(text: String): String? = text.clone()
fun entry(): Unit {
    var table = mutableMapOf<String?, Int>()
    val absent: String? = null
    table.put(null, 1)
    table.put(make("a"), 2)
    table.put(make("a"), 3)
    if (table[make("a")] != 3 || make("b") in table) { error("temporary query") }
    if (table.remove(make("a")) != 3 || table.remove(absent) != 1) { error("remove") }
    table.put(make("c"), 4)
    var fields = mutableMapOf<Field, Int>()
    fields.put(Field(null, 1), 5)
    fields.put(Field(make("a"), null), 6)
    if (fields[Field(make("a"), null)] != 6 || Field(null, null) in fields) { error("field") }
    println("nullable key allocations")
}
"#;
    let llvm = super::boxed_enum_tests::lower_to_llvm("nullable_key_drops.ko", source);
    // 两张表各一块缓冲区；`make` 共调用八次，每次分配一个 String。
    let run = super::boxed_enum_tests::run_counted_allocations(&llvm, 10);
    super::boxed_enum_tests::assert_success(&run, b"nullable key allocations\n");
}

/// 非空的自有值作可空键：放入时移入可空层，查询时借出具名键或释放临时值。
#[test]
fn native_present_owned_values_serve_as_nullable_keys_once() {
    let source = r#"
value class Name(val text: String)
fun make(text: String): String = text.clone()
fun early(table: Map<String?, Int>, stop: Boolean): Int {
    var other = mutableMapOf<String?, Int>()
    other.put(make("held"), if (stop) return 0 else 1)
    return table[make("a")] ?: 9
}
fun entry(): Unit {
    var table = mutableMapOf<String?, Int>()
    val first = make("a")
    table.put(first, 1)
    val name = make("a")
    val sure: String? = make("a")
    if (table[name] != 1 || name !in table || table[make("a")] != 1) { error("query") }
    if (sure != null && (table[sure] != 1 || sure !in table)) { error("narrowed") }
    if (!table.withValue(name, { value -> println("scoped") })) { error("scoped") }
    if (table.remove(name) != 1 || name in table) { error("remove") }
    table.put(name, 2)
    val fixed = table.consume()
    if (early(fixed, true) != 0 || early(fixed, false) != 2) { error("early exit") }
    var names = mutableMapOf<Name?, Int>()
    names.put(Name(make("n")), 3)
    if (names[Name(make("n"))] != 3 || Name(make("m")) in names) { error("value class") }
    println("present keys")
}
"#;
    let llvm = super::boxed_enum_tests::lower_to_llvm("present_nullable_keys.ko", source);
    // `make` 共十次；Map 构造即分配缓冲区，共四张：table、两次 early 各一张 other、names。
    let run = super::boxed_enum_tests::run_counted_allocations(&llvm, 14);
    super::boxed_enum_tests::assert_success(&run, b"scoped\npresent keys\n");
}

#[test]
fn native_string_enum_value_class_keys_release_each_owned_field() {
    let source = r#"
value class Part(val text: String, val marker: String, val number: Long)
enum class Key { First(part: Part), Empty }

fun make(): Key = Key.First(Part("北\0部".clone(), "tag".clone(), 4294967297L))

fun entry(): Unit {
    var table = mutableMapOf<Key, Int>()
    table.put(make(), 1)
    val query = make()
    table.put(make(), 2)
    if (table.remove(query) != 2 || query in table) { error("remove mixed key") }
    table.put(make(), 3)
    table.put(Key.Empty, 4)
    val fixed = table.consume()
    if (fixed[query] != 3 || fixed[Key.Empty] != 4) { error("consume mixed key") }
    println("mixed key allocations")
}
"#;
    let llvm = super::boxed_enum_tests::lower_to_llvm("mixed_map_key_drops.ko", source);
    // Four keys allocate two Strings each, and one buffer holds the Map buckets.
    let run = super::boxed_enum_tests::run_counted_allocations(&llvm, 9);
    super::boxed_enum_tests::assert_success(&run, b"mixed key allocations\n");
}
