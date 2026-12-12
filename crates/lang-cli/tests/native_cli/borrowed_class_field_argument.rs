use super::{OsStr, TestDirectory, assert_both_native_entries, fs, run};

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
