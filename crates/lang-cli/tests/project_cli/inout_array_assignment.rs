use super::*;

#[test]
fn inout_array_assignment_updates_original_buffer_and_skips_terminal_operands() {
    let provider = r#"
fun index(): Int { println("index"); return 0 }
fun byte(n: Int): UByte { println("value"); return n.toUByte() }
fun put(inout bytes: Array<UByte>): Unit { bytes[index()] = byte(19) }
fun skipIndex(inout bytes: Array<UByte>): Unit { bytes[return] = byte(19) }
fun skipValue(inout bytes: Array<UByte>): Unit { bytes[index()] = return }
fun shift(inout position: Int): Int { position = 1; return 13 }
fun snapshot(inout values: Array<Int>): Unit {
    var i = 0
    values[(i)] = shift(&i)
}
"#;
    let entry = r#"
fun main(): Unit {
    var bytes = arrayOf<UByte>(0u)
    skipIndex(&bytes)
    skipValue(&bytes)
    val zero: UByte = 0u
    if (bytes[0] == zero) { println("unchanged") }
    put(&bytes)
    val written: UByte = 19u
    if (bytes[0] == written) { println("written") }
    var values = arrayOf<Int>(0, 0)
    snapshot(&values)
    if (values[0] == 13 && values[1] == 0) { println("old index") }
}
"#;
    for project in [false, true] {
        let dir = TestProject::create("inout-array-assignment");
        let result = if project {
            let manifest = dir.manifest(&["src"]);
            dir.write("src/app/Write.ko", &format!("package app\n{provider}"));
            dir.write("src/app/Main.ko", &format!("package app\n{entry}"));
            run([
                OsStr::new("run"),
                OsStr::new("--project"),
                manifest.as_os_str(),
                OsStr::new("--entry"),
                OsStr::new("app.main"),
            ])
        } else {
            let source = dir.join("main.ko");
            dir.write("main.ko", &format!("{provider}{entry}"));
            run([OsStr::new("run"), source.as_os_str()])
        };
        assert!(result.status.success(), "{project}: {result:?}");
        assert_eq!(
            result.stdout, b"index\nunchanged\nindex\nvalue\nwritten\nold index\n",
            "{project}: {result:?}",
        );
        assert!(result.stderr.is_empty(), "{project}: {result:?}");
    }
}
