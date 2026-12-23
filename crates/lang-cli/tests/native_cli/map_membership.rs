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
                format!("fun wrong(key: Boolean): Boolean = key {operator} mapOf<Int?, Int>()\n"),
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

fn assert_map_selector_membership(selectors: &str) {
    let helpers = r#"
fun key(n: Int): Int { println("key"); return n }
fun table(): Map<Int, Int> {
    println("map")
    var values = mutableMapOf<Int, Int>()
    values.put(1, 17)
    return values.consume()
}
"#;
    let entry = r#"
fun main(): Unit {
    if (positive(1)) { println("in hit") } else { error("in present key") }
    if (!positive(2)) { println("in miss") } else { error("in absent key") }
    if (!negative(1)) { println("!in hit") } else { error("!in present key") }
    if (negative(2)) { println("!in miss") } else { error("!in absent key") }
}
"#;
    assert_both_native_entries(
        &format!("{helpers}{selectors}{entry}"),
        b"key\nmap\nin hit\nkey\nmap\nin miss\nkey\nmap\n!in hit\nkey\nmap\n!in miss\n",
    );
}

#[test]
fn map_binary_membership_matches_selector_control() {
    assert_map_selector_membership(
        r#"
fun positive(n: Int): Boolean = key(n) in table()
fun negative(n: Int): Boolean = key(n) !in table()
"#,
    );
}

#[test]
fn map_when_selectors_match_binary_and_evaluate_subject_then_map_once() {
    assert_map_selector_membership(
        r#"
fun positive(n: Int): Boolean = when (key(n)) {
    in table() -> true
    else -> false
}
fun negative(n: Int): Boolean = when (key(n)) {
    !in table() -> true
    else -> false
}
"#,
    );
}

fn assert_long_key_selector_membership(selectors: &str) {
    // This concrete Map pair already has an infix native witness in
    // sequential_membership::integer_literal_left_operand_takes_the_element_type.
    let helpers = r#"
fun key(n: Long): Long { println("key"); return n }
fun table(): MutableMap<Long, Int> {
    println("map")
    var values = mutableMapOf<Long, Int>()
    values.put(7L, 17)
    return values
}
"#;
    let entry = r#"
fun main(): Unit {
    if (positive(7L)) { println("in hit") } else { error("missing Long key") }
    if (!positive(8L)) { println("in miss") } else { error("unexpected Long key") }
    if (!negative(7L)) { println("!in hit") } else { error("negated Long hit") }
    if (negative(8L)) { println("!in miss") } else { error("negated Long miss") }
}
"#;
    assert_both_native_entries(
        &format!("{helpers}{selectors}{entry}"),
        b"key\nmap\nin hit\nkey\nmap\nin miss\nkey\nmap\n!in hit\nkey\nmap\n!in miss\n",
    );
}

#[test]
fn map_long_key_binary_membership_is_the_selector_control() {
    assert_long_key_selector_membership(
        r#"
fun positive(n: Long): Boolean = key(n) in table()
fun negative(n: Long): Boolean = key(n) !in table()
"#,
    );
}

#[test]
fn map_long_key_when_selectors_match_the_binary_control() {
    assert_long_key_selector_membership(
        r#"
fun positive(n: Long): Boolean = when (key(n)) {
    in table() -> true
    else -> false
}
fun negative(n: Long): Boolean = when (key(n)) {
    !in table() -> true
    else -> false
}
"#,
    );
}

#[test]
fn map_when_reaches_alternatives_in_order_and_skips_after_a_match() {
    assert_both_native_entries(
        r#"
fun key(n: Int): Int { println("subject"); return n }
fun first(): Map<Int, Int> {
    println("first")
    var values = mutableMapOf<Int, Int>()
    values.put(1, 17)
    return values.consume()
}
fun second(): Map<Int, Int> {
    println("second")
    var values = mutableMapOf<Int, Int>()
    values.put(2, 27)
    return values.consume()
}
fun third(): Map<Int, Int> {
    println("third")
    var values = mutableMapOf<Int, Int>()
    values.put(3, 37)
    return values.consume()
}
fun select(n: Int): Int = when (key(n)) {
    in first(), in second() -> 10
    !in third() -> 20
    else -> 30
}
fun main(): Unit {
    println("${select(1)}")
    println("${select(2)}")
    println("${select(3)}")
    println("${select(4)}")
}
"#,
        b"subject\nfirst\n10\nsubject\nfirst\nsecond\n10\nsubject\nfirst\nsecond\nthird\n30\nsubject\nfirst\nsecond\nthird\n20\n",
    );
}

#[test]
fn map_when_rhs_return_retires_local_and_skips_other_selectors() {
    assert_both_native_entries(
        r#"
class Guard() { deinit() { println("drop") } }
fun key(n: Int): Int { println("subject"); return n }
fun first(): Map<Int, Int> {
    println("first")
    var values = mutableMapOf<Int, Int>()
    values.put(1, 17)
    return values.consume()
}
fun later(): Map<Int, Int> {
    println("later")
    return mapOf<Int, Int>()
}
fun select(n: Int, stop: Boolean): Int = when (key(n)) {
    in (if (stop) { val guard = Guard(); println("return"); return 7 } else { first() }) -> {
        println("selected")
        10
    }
    !in later() -> 30
    else -> 40
}
fun main(): Unit {
    println("${select(1, true)}")
    println("${select(1, false)}")
    println("${select(2, false)}")
}
"#,
        b"subject\nreturn\ndrop\n7\nsubject\nfirst\nselected\n10\nsubject\nfirst\nlater\n30\n",
    );
}

fn assert_borrowed_string_map_membership(selectors: &str) {
    let entry = r#"
fun main(): Unit {
    var values = mutableMapOf<String, Int>()
    values.put("present".clone(), 17)
    val table = values.consume()
    val hit = "present".clone()
    val miss = "missing".clone()
    if (!positive(hit, table)) { error("in present key") }
    if (positive(miss, table)) { error("in absent key") }
    if (negative(hit, table)) { error("!in present key") }
    if (!negative(miss, table)) { error("!in absent key") }
    println(hit)
    println(miss)
    if (table.size != 1) { error("map size changed") }
    println("1")
}
"#;
    assert_both_native_entries(&format!("{selectors}{entry}"), b"present\nmissing\n1\n");
}

#[test]
fn map_borrowed_string_binary_membership_retains_key_and_named_map() {
    assert_borrowed_string_map_membership(
        r#"
fun positive(borrow word: String, table: Map<String, Int>): Boolean = word in table
fun negative(borrow word: String, table: Map<String, Int>): Boolean = word !in table
"#,
    );
}

#[test]
fn map_borrowed_string_when_membership_retains_key_and_named_map() {
    assert_borrowed_string_map_membership(
        r#"
fun positive(borrow word: String, table: Map<String, Int>): Boolean = when (word) {
    in table -> true
    else -> false
}
fun negative(borrow word: String, table: Map<String, Int>): Boolean = when (word) {
    !in table -> true
    else -> false
}
"#,
    );
}
