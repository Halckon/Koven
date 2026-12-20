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

#[test]
fn container_element_compound_assignment_supports_floats_and_inout_arrays() {
    let provider = r#"
fun bumpInoutInt(inout xs: Array<Int>, i: Int): Unit {
    xs[i] += 5
    xs[i] *= 2
    xs[i] -= 4
}

fun bumpInoutDouble(inout xs: Array<Double>, i: Int): Unit {
    xs[i] += 0.5
    xs[i] *= 4.0
    xs[i] /= 2.0
}

fun shiftIndex(inout idx: Int): Int {
    idx = 1
    return 10
}

fun snapshotInoutIndex(inout xs: Array<Int>): Unit {
    var i = 0
    xs[i] += shiftIndex(&i)
}

fun rhsSideEffect(): Double {
    println("rhs-should-not-run")
    return 1.0
}

fun oobInout(inout xs: Array<Double>): Unit {
    xs[5] += rhsSideEffect()
}
"#;
    let entry = r#"
fun main(): Unit {
    var ints = arrayOf<Int>(3, 20)
    bumpInoutInt(&ints, 0)
    // ((3 + 5) * 2) - 4 = 12
    println("${ints[0]}")

    var doubles = arrayOf<Double>(1.5, 4.0)
    bumpInoutDouble(&doubles, 0)
    // ((1.5 + 0.5) * 4.0) / 2.0 = 4.0
    if (doubles[0] == 4.0) { println("inout-double-ok") }

    var snap = arrayOf<Int>(5, 100)
    snapshotInoutIndex(&snap)
    // snap[0] = 5 + 10 = 15, snap[1] stays 100
    println("${snap[0]},${snap[1]}")

    var floats = mutableListOf<Float>(2.0f, 5.0f)
    floats[0] += 1.5f
    floats[0] *= 2.0f
    floats[1] -= 2.5f
    floats[1] /= 0.5f
    if (floats[0] == 7.0f && floats[1] == 5.0f) { println("mlist-float-ok") }

    var localDoubles = arrayOf<Double>(7.5)
    localDoubles[0] %= 2.0
    if (localDoubles[0] == 1.5) { println("array-double-rem-ok") }
}
"#;
    for project in [false, true] {
        let dir = TestProject::create("container-element-compound");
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
            result.stdout, b"12\ninout-double-ok\n15,100\nmlist-float-ok\narray-double-rem-ok\n",
            "{project}: {result:?}",
        );
        assert!(result.stderr.is_empty(), "{project}: {result:?}");
    }

    // Out-of-bounds abort must occur before RHS side effects on inout Array<Double>.
    let dir = TestProject::create("container-element-compound-oob");
    let source = dir.join("main.ko");
    dir.write(
        "main.ko",
        &format!("{provider}\nfun main(): Unit {{ var xs = arrayOf<Double>(1.0); oobInout(&xs) }}"),
    );
    let oob = run([OsStr::new("run"), source.as_os_str()]);
    assert!(!oob.status.success(), "oob must abort: {oob:?}");
    assert!(
        oob.stdout.is_empty(),
        "RHS side effect must not run before OOB abort: {oob:?}"
    );
}
