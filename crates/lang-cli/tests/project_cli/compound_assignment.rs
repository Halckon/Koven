use super::*;

#[test]
fn inout_scalar_compound_assignment_supports_integers_and_floats() {
    let provider = r#"
fun bumpInt(inout x: Int, delta: Int): Unit {
    x += delta
    x *= 3
    x -= 4
    x /= 2
    x %= 7
}

fun bumpLong(inout n: Long, step: Long): Unit {
    n += step
    n *= 2L
    n -= 3L
}

fun bumpFloat(inout f: Float): Unit {
    f += 1.5f
    f *= 2.0f
    f -= 1.0f
    f /= 2.0f
}

fun bumpDouble(inout d: Double, k: Double): Unit {
    d += 0.5
    d *= k
    d -= 1.0
    d /= 2.0
    d %= 3.0
}

fun selfRef(inout x: Int): Unit {
    x += x + 1
}

fun mutateThenReturn(inout x: Int): Int {
    x = 10
    return 3
}

fun snapshotBeforeRhs(inout x: Int): Unit {
    x += mutateThenReturn(&x)
}
"#;
    let entry = r#"
fun main(): Unit {
    var i = 5
    bumpInt(&i, 4)
    // (((5 + 4) * 3) - 4) / 2 % 7 = (27 - 4) / 2 % 7 = 11 % 7 = 4
    println("${i}")

    var l = 10L
    bumpLong(&l, 5L)
    // ((10 + 5) * 2) - 3 = 27
    println("${l}")

    var f = 1.0f
    bumpFloat(&f)
    // (((1.0 + 1.5) * 2.0) - 1.0) / 2.0 = 2.0
    if (f == 2.0f) { println("float-ok") }

    var d = 2.0
    bumpDouble(&d, 4.0)
    // (((2.0 + 0.5) * 4.0) - 1.0) / 2.0 % 3.0 = 4.5 % 3.0 = 1.5
    if (d == 1.5) { println("double-ok") }

    var s = 6
    selfRef(&s)
    // 6 + (6 + 1) = 13
    println("${s}")

    var snap = 4
    snapshotBeforeRhs(&snap)
    // old value 4 + 3 = 7 (not 10 + 3)
    println("${snap}")
}
"#;
    for project in [false, true] {
        let dir = TestProject::create("inout-scalar-compound");
        let result = if project {
            let manifest = dir.manifest(&["src"]);
            dir.write("src/app/Ops.ko", &format!("package app\n{provider}"));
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
            result.stdout, b"4\n27\nfloat-ok\ndouble-ok\n13\n7\n",
            "{project}: {result:?}",
        );
        assert!(result.stderr.is_empty(), "{project}: {result:?}");
    }
}
