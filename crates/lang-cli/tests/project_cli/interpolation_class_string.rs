//! Ordinary single-file and project execution of interpolated class String fields.
use super::{OsStr, TestProject, run};

#[test]
fn interpolation_class_string_preserves_owner_and_fragment_order_in_both_entry_modes() {
    const TYPES: &str = r#"
class Token(val label: String) {
    fun explicit(): String = "this=[${this.label}]"
    fun implicit(): String = "implicit=[${label}]"
}
fun step(label: String): Int { println(label); return 7 }
fun fromBorrow(borrow token: Token): String = "${step("before")}/${token.label}/${step("after")}"
"#;
    const MAIN: &str = r#"
fun main(): Unit {
    val token = Token("alpha")
    println("local=[${token.label}]")
    println(fromBorrow(token))
    println(token.explicit())
    println(token.implicit())
    if (token.label != "alpha") { error("interpolation changed receiver") }
}
"#;
    let project = TestProject::create("interpolated-class-string");
    let manifest = project.manifest(&["src"]);
    project.write("single.ko", &format!("{TYPES}\n{MAIN}"));
    project.write("src/app/Token.ko", &format!("package app\n{TYPES}"));
    project.write("src/app/Main.ko", &format!("package app\n{MAIN}"));
    let source = project.join("single.ko");
    for output in [
        run([OsStr::new("run"), source.as_os_str()]),
        run([
            OsStr::new("run"),
            OsStr::new("--project"),
            manifest.as_os_str(),
            OsStr::new("--entry"),
            OsStr::new("app.main"),
        ]),
    ] {
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        assert_eq!(
            output.stdout,
            b"local=[alpha]\nbefore\nafter\n7/alpha/7\nthis=[alpha]\nimplicit=[alpha]\n"
        );
        assert!(output.stderr.is_empty(), "{output:?}");
    }
}
