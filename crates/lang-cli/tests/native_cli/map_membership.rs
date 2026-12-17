use super::{OsStr, TestDirectory, assert_both_native_entries, fs, run};

#[test]
fn infix_membership_evaluates_the_key_once_before_the_map() {
    assert_both_native_entries(
        r#"
fun key(): String {
    println("key")
    return "present".clone()
}
fun table(): Map<String, Int> {
    println("map")
    var values = mutableMapOf<String, Int>()
    values.put("present".clone(), 17)
    return values.consume()
}
fun main(): Unit {
    if (!(key() in table())) { error("missing key") }
    if (key() !in table()) { error("negated present key") }
    if (!table().contains(key())) { error("method lookup") }
    val values = table()
    var probe = "present".clone()
    if (!(probe in values) || probe !in values) { error("borrowed key") }
    if ("missing" in values || !("missing" !in values)) { error("negated absent key") }
    println(probe)
    probe = "missing".clone()
    if (probe in values) { error("key may be rebound after the query") }
    var numbers = mutableMapOf<Int, Int>()
    numbers.put(-2, 3)
    if (-2 !in numbers || !(numbers.contains(-2)) || 2 in numbers) { error("Int key") }
}
"#,
        b"key\nmap\nkey\nmap\nmap\nkey\nmap\npresent\n",
    );
}

#[test]
fn infix_membership_releases_the_key_when_an_operand_returns() {
    assert_both_native_entries(
        r#"
fun key(): String {
    println("key")
    return "present".clone()
}
fun table(): Map<String, Int> {
    println("map")
    return mapOf<String, Int>()
}
fun earlyKey(stop: Boolean): Boolean {
    return (if (stop) { println("return:key"); return true } else { key() }) in table()
}

fun earlyMap(stop: Boolean): Boolean {
    return key() in (if (stop) { println("return:map"); return true } else { table() })
}

fun earlyMapBorrow(borrow word: String, stop: Boolean): Boolean {
    return word !in (if (stop) { println("return:borrow"); return false } else { table() })
}

fun main(): Unit {
    if (!earlyKey(true) || earlyKey(false)) { error("key return") }
    if (!earlyMap(true) || earlyMap(false)) { error("map return") }
    val word = "still alive".clone()
    if (earlyMapBorrow(word, true) || !earlyMapBorrow(word, false)) {
        error("borrow return")
    }
    println(word)
}
"#,
        b"return:key\nkey\nmap\nkey\nreturn:map\nkey\nmap\nreturn:borrow\nmap\nstill alive\n",
    );
}

#[test]
fn infix_membership_rejects_wrong_key_types_and_overlapping_key_access() {
    let directory = TestDirectory::create();
    fs::create_dir(directory.join("src")).unwrap();
    let source = directory.join("src/main.ko");
    let manifest = directory.join("project.toml");
    fs::write(
        &manifest,
        "schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\nname = \"map-membership\"\nsource-roots = [\"src\"]\n",
    )
    .unwrap();

    for operator in ["in", "!in"] {
        for (text, code, message) in [
            (
                format!("fun wrong(key: Boolean): Boolean = key {operator} mapOf<Int, Int>()\n"),
                "L0084",
                "expression type does not match the expected type",
            ),
            (
                format!(
                    "fun take(own input: String): Map<String, Int> = mapOf<String, Int>()\n\
                     fun conflict(own key: String): Boolean = key {operator} take(key)\n"
                ),
                "L0135",
                "move conflicts with an active loan",
            ),
            (
                format!(
                    "fun conflict(flag: Boolean): Boolean {{ var key = 1;\n\
                     return key {operator} (if (flag) {{ key = 2; mapOf<Int, Int>() }}\n\
                     else {{ mapOf<Int, Int>() }}) }}\n"
                ),
                "L0135",
                "mutation conflicts with an active loan",
            ),
        ] {
            fs::write(&source, text).unwrap();
            for output in [
                run([OsStr::new("check"), source.as_os_str()]),
                run([
                    OsStr::new("check"),
                    OsStr::new("--project"),
                    manifest.as_os_str(),
                ]),
            ] {
                let stderr = String::from_utf8(output.stderr).unwrap();
                assert_eq!(output.status.code(), Some(1), "{stderr}");
                assert!(output.stdout.is_empty(), "{stderr}");
                assert_eq!(stderr.matches("error[").count(), 1, "{stderr}");
                assert!(
                    stderr.starts_with(&format!("error[{code}] ")) && stderr.contains(message),
                    "{stderr}"
                );
            }
        }
    }
}

#[test]
fn word_count_original_uses_infix_membership_in_both_entries() {
    assert_both_native_entries(
        include_str!("../../../../conformance/programs/word_count/main.ko"),
        include_bytes!("../../../../conformance/programs/word_count/expected.txt"),
    );
}

#[test]
fn generic_map_borrowed_queries_keep_both_types_on_both_entries() {
    assert_both_native_entries(
        r#"
fun <K : Hashable, V> has(items: Map<K, V>, key: K): Boolean = items.contains(key)
fun <K : Hashable, V> count(items: MutableMap<K, V>): Int = items.size
fun main() {
    var a = mutableMapOf<String, Int>()
    if (count(a) != 0) { error("empty") }
    a.put("key", 5)
    if (count(a) != 1) { error("one") }
    val b = a.consume()
    if (!has(b, "key") || has(b, "other")) { error("string key") }
    var x = mutableMapOf<Int, String>()
    x.put(42, "value")
    if (count(x) != 1) { error("int count") }
    val y = x.consume()
    if (!has(y, 42) || has(y, 0)) { error("int key") }
    println("done")
}
"#,
        b"done\n",
    );
}
