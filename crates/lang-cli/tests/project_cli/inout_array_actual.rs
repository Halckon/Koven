use super::*;

fn run_actual(project: bool, provider: &str, caller: &str) -> Output {
    let dir = TestProject::create("inout-array-actual");
    if project {
        let manifest = dir.manifest(&["src"]);
        dir.write("src/app/Helpers.ko", &format!("package app\n{provider}"));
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
        dir.write("main.ko", &format!("{provider}{caller}"));
        run([OsStr::new("run"), source.as_os_str()])
    }
}

#[test]
fn inout_array_actual_mutates_original_array_once_and_rejects_conflicts() {
    let helpers = r#"
fun pick(): Int { println("index"); return 0 }
fun store(inout cell: Int): Unit { cell = 17 }
fun storeByte(inout cell: UByte): Unit { cell = 19u }
fun clash(inout left: Int, inout right: Int): Unit { left = right }
"#;
    let success = r#"
fun edit(inout items: Array<Int>): Unit { store(&items[pick()]) }
fun editByte(inout items: Array<UByte>): Unit { storeByte(&items[pick()]) }
fun main(): Unit {
    var ints = arrayOf<Int>(0, 1)
    var bytes = arrayOf<UByte>(0u, 1u)
    edit(&ints)
    editByte(&bytes)
    val expected: UByte = 19u
    val untouched: UByte = 1u
    if (ints[0] == 17 && ints[1] == 1 && bytes[0] == expected && bytes[1] == untouched) {
        println("original backing")
    }
}
"#;
    let overlap = r#"
fun edit(inout items: Array<Int>): Unit { clash(&items[0], &items[0]) }
fun main(): Unit {
    var items = arrayOf<Int>(0)
    edit(&items)
}
"#;
    let bounds = r#"
fun edit(inout items: Array<Int>): Unit { store(&items[2]) }
fun main(): Unit {
    var items = arrayOf<Int>(0)
    edit(&items)
    println("after-bounds")
}
"#;
    for project in [false, true] {
        let output = run_actual(project, helpers, success);
        assert!(output.status.success(), "{project}: {output:?}");
        assert_eq!(
            output.stdout, b"index\nindex\noriginal backing\n",
            "{output:?}"
        );
        assert!(output.stderr.is_empty(), "{output:?}");

        let output = run_actual(project, helpers, overlap);
        assert!(!output.status.success(), "{project}: {output:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("L0135"),
            "{output:?}"
        );
        assert!(output.stdout.is_empty(), "{output:?}");

        let output = run_actual(project, helpers, bounds);
        assert!(!output.status.success(), "{project}: {output:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("out of bounds"),
            "{output:?}"
        );
        assert!(output.stdout.is_empty(), "{output:?}");
    }
}
