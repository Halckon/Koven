use super::{OsStr, TestDirectory, assert_both_native_entries, fs, run};

#[test]
fn generic_companion_dispatch_prints_borrowed_fields_without_consuming_receiver() {
    assert_both_native_entries(
        r#"interface View {
    fun print(): Unit
    fun twice(): Unit { this.print(); this.print() }
    companion { fun <V: View> see(v: V): Unit { v.twice() } }
}
class Label<T>(val id: T, val prefix: String, val text: String): View {
    override fun print(): Unit { println(this.text); println(prefix) }
}
fun main(): Unit {
    val a = Label(7, "end", "item")
    View.see(a)
    println(a.text)
}
"#,
        b"item\nend\nitem\nend\nitem\n",
    );
}

#[test]
fn borrowed_class_field_argument_reuses_parent_across_calls() {
    assert_both_native_entries(
        r#"class C(val s: String) {
    fun viaThis(): Unit { emit(this.s); emit(this.s) }
}
fun emit(s: String): Unit { println(s) }
fun viaParam(c: C): Unit { emit(c.s); emit(c.s) }
fun main(): Unit {
    val left = C("left")
    val right = C("right")
    viaParam(left)
    right.viaThis()
    emit(left.s)
    emit(right.s)
}
"#,
        b"left\nleft\nright\nright\nleft\nright\n",
    );
}

#[test]
fn borrowed_class_field_argument_still_cannot_supply_an_own_formal() {
    let dir = TestDirectory::create();
    let source = dir.join("main.ko");
    fs::write(
        &source,
        "class C(val s: String)\nfun take(own s: String): Unit {}\n\
         fun bad(c: C): Unit { take(c.s) }\nfun main(): Unit { bad(C(\"x\")) }\n",
    )
    .unwrap();
    let output = run([OsStr::new("check"), source.as_os_str()]);
    assert_ne!(output.status.code(), Some(0), "{output:?}");
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("L0133"),
        "{output:?}"
    );
}

#[test]
fn copyable_own_receiver_is_read_before_arguments_rebind_its_source() {
    assert_both_native_entries(
        r#"value class V(val i: Int) {
    own fun check(own x: Int): Int = this.i + x
}
fun write(inout v: V): Int { v = V(5); return 7 }
fun main() {
    var v = V(2)
    val n = ((v)).check(write(&v))
    println("${n} ${v.i}")
}
"#,
        b"9 5\n",
    );
}

#[test]
fn resource_value_receiver_field_is_reborrowed_until_each_call_returns() {
    assert_both_native_entries(
        r#"class Guard(val name: String) {
    deinit() { println("drop " + this.name) }
}
value class Lease(val guard: Guard) {
    fun inspect(): Unit { emit(this.guard); emit(this.guard) }
}
fun emit(guard: Guard): Unit { println(guard.name) }
fun main(): Unit {
    val lease = Lease(Guard("lease"))
    lease.inspect()
    println("done")
}
"#,
        b"lease\nlease\ndone\ndrop lease\n",
    );
}

#[test]
fn resource_value_receiver_field_cannot_be_moved_to_an_own_formal() {
    let dir = TestDirectory::create();
    let source = dir.join("main.ko");
    fs::write(
        &source,
        r#"class Guard(val id: Int) { deinit() { println("drop") } }
value class Lease(val guard: Guard) {
    fun reject(): Unit { take(this.guard) }
}
fun take(own guard: Guard): Unit {}
fun main(): Unit { Lease(Guard(1)).reject() }
"#,
    )
    .unwrap();
    let output = run([OsStr::new("check"), source.as_os_str()]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("L0133") || stderr.contains("L0132"),
        "{output:?}"
    );
}
