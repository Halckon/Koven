use super::*;

#[test]
fn inout_array_replace_returns_old_and_skips_commit_on_early_rhs_return() {
    let helper = r#"
fun pick(): Int { println("index"); return 0 }
fun shift(inout index: Int): Int { index = 1; println("rhs"); return 17 }
fun byte(): UByte { println("byte"); return 19u }
"#;
    let caller = r#"
fun intReplace(inout items: Array<Int>): Int {
    var index = 0
    return replace(&items[(index)], shift(&index))
}
fun byteReplace(inout items: Array<UByte>): UByte { return replace(&items[pick()], byte()) }
fun skip(inout items: Array<Int>): Int { return replace(&items[pick()], return 23) }
fun main(): Unit {
    var ints = arrayOf<Int>(5, 9)
    var bytes = arrayOf<UByte>(6u, 7u)
    val old = intReplace(&ints)
    val oldByte = byteReplace(&bytes)
    val skipped = skip(&ints)
    val first: UByte = 19u
    val previous: UByte = 6u
    if (old == 5 && ints[0] == 17 && ints[1] == 9 && oldByte == previous &&
        bytes[0] == first && skipped == 23) { println("replace ok") }
}
"#;
    for project in [false, true] {
        let dir = TestProject::create("inout-array-replace");
        let output = if project {
            let manifest = dir.manifest(&["src"]);
            dir.write("src/app/Helpers.ko", &format!("package app\n{helper}"));
            dir.write("src/app/Main.ko", &format!("package app\n{caller}"));
            run([
                OsStr::new("run"),
                OsStr::new("--project"),
                manifest.as_os_str(),
                OsStr::new("--entry"),
                OsStr::new("app.main"),
            ])
        } else {
            let source = dir.join("main.ko");
            dir.write("main.ko", &format!("{helper}{caller}"));
            run([OsStr::new("run"), source.as_os_str()])
        };
        assert!(output.status.success(), "{project}: {output:?}");
        assert_eq!(
            output.stdout, b"rhs\nindex\nbyte\nindex\nreplace ok\n",
            "{output:?}"
        );
        assert!(output.stderr.is_empty(), "{output:?}");
    }
}
