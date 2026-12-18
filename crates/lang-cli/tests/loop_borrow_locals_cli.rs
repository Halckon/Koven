//! SPEC-1022：E3 循环体内借用局部（Guide v0.94 R-loop）的端到端 `kovenc run` 行为验证。

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
};

fn run_koven(source: &str) -> String {
    let dir = TempDir::new();
    let file = dir.path().join("main.ko");
    fs::write(&file, source).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_kovenc"))
        .current_dir(dir.path())
        .args(["run", "main.ko"])
        .output()
        .expect("kovenc run must launch");
    assert_eq!(
        out.status.code(),
        Some(0),
        "kovenc run failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr),
    );
    assert!(
        out.stderr.is_empty(),
        "unexpected stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).expect("utf-8 stdout")
}

#[test]
fn r_loop_while_for_range_loop_and_last_use_mutation() {
    let source = r#"
class Res(var n: Int)

fun view(r: Res): borrow Res from r = r
fun view_s(s: String): borrow String from s = s
fun bump(inout r: Res): Unit { r.n = r.n + 1 }

fun main(): Unit {
    // while + class + last-use 后 bump(&x)
    var x = Res(1)
    var i = 0
    while (i < 3) {
        borrow val l = view(x)
        println("${l.n}")
        bump(&x)
        i = i + 1
    }
    println("${x.n}")

    // while + String
    val tag = "hi"
    var s_count = 0
    while (s_count < 2) {
        borrow val ls = view_s(tag)
        println(ls)
        s_count = s_count + 1
    }

    // for (k in 0..3)（闭区间）+ last-use 后重新赋值
    var y = Res(10)
    for (k in 0..3) {
        borrow val l = view(y)
        println("${l.n}")
        y = Res(k + 20)
    }
    println("${y.n}")

    // loop + 局部 owner 作来源
    var step = 0
    loop {
        val local = Res(100 + step)
        borrow val l = view(local)
        println("${l.n}")
        step = step + 1
        if (step == 2) {
            break
        }
    }
}
"#;
    let stdout = run_koven(source);
    assert_eq!(stdout, "1\n2\n3\n4\nhi\nhi\n10\n20\n21\n22\n23\n100\n101\n");
}

#[test]
fn r_loop_if_continue_break_return_and_derived_borrow() {
    let source = r#"
class Res(var n: Int)

fun view(r: Res): borrow Res from r = r
fun bump(inout r: Res): Unit { r.n = r.n + 10 }

fun early_return_loop(): Int {
    var x = Res(5)
    var i = 0
    loop {
        borrow val l = view(x)
        if (i == 2) {
            return l.n + i
        }
        i = i + 1
    }
}

fun main(): Unit {
    // if 里的 continue
    var x = Res(1)
    var i = 0
    while (i < 3) {
        borrow val l = view(x)
        if (i == 1) {
            println("skip")
            i = i + 1
            continue
        }
        println("${l.n + i}")
        i = i + 1
    }
    bump(&x)
    println("${x.n}")

    // if 里的 break + 派生借用 borrow val m = l
    var y = Res(3)
    var j = 0
    while (j < 4) {
        borrow val l = view(y)
        borrow val m = l
        if (j == 2) {
            println("stop")
            break
        }
        println("${m.n + j}")
        j = j + 1
    }
    bump(&y)
    println("${y.n}")

    // 直线派生借用 + last-use 后 bump(&z)
    var z = Res(2)
    var k = 0
    while (k < 2) {
        borrow val l = view(z)
        borrow val m = l
        println("${m.n}")
        bump(&z)
        k = k + 1
    }
    println("${z.n}")

    // return 退出循环
    println("${early_return_loop()}")
}
"#;
    let stdout = run_koven(source);
    assert_eq!(stdout, "1\nskip\n3\n11\n3\n4\nstop\n13\n2\n12\n22\n7\n");
}

#[test]
fn r_loop_outer_borrow_crosses_inner_loop_while_inner_rebuilds() {
    let source = r#"
class Res(var n: Int)

fun view(r: Res): borrow Res from r = r
fun bump(inout r: Res): Unit { r.n = r.n + 1 }

fun main(): Unit {
    var x = Res(10)
    var y = Res(1)
    var outer = 0
    while (outer < 2) {
        borrow val l = view(x)
        var inner = 0
        while (inner < 2) {
            borrow val m = view(y)
            println("${l.n + m.n}")
            bump(&y)
            inner = inner + 1
        }
        println("${l.n}")
        outer = outer + 1
    }
    bump(&x)
    println("${x.n}")
    println("${y.n}")
}
"#;
    let stdout = run_koven(source);
    assert_eq!(stdout, "11\n12\n10\n13\n14\n10\n11\n5\n");
}

#[test]
fn r_loop_for_element_child_grandchild_and_post_loop_mutation() {
    let source = r#"
class Res(val n: Int)

fun view(r: Res): borrow Res from r = r
fun view_s(s: String): borrow String from s = s

fun find_return(): Int {
    val xs = listOf(Res(4), Res(9), Res(12))
    for (item in xs) {
        borrow val l = view(item)
        borrow val m = view(l)
        if (m.n == 9) {
            return m.n
        }
    }
    return -1
}

fun main(): Unit {
    // for (item in xs) 子借用、孙借用、continue、循环后 xs.add
    var xs = mutableListOf(Res(1), Res(2), Res(3))
    for (item in xs) {
        borrow val l = view(item)
        borrow val m = view(l)
        if (m.n == 2) {
            continue
        }
        println("${m.n}")
    }
    xs.add(Res(4))
    println("${xs.size}")

    // for (item in xs) 孙借用 + break + 循环后 xs.add
    for (item in xs) {
        borrow val l = view(item)
        borrow val m = view(l)
        if (m.n == 3) {
            break
        }
        println("${m.n * 10}")
    }
    xs.add(Res(5))
    println("${xs.size}")

    // for (item in xs) + return
    println("${find_return()}")

    // List<String> 来源
    val words = listOf("a", "b")
    for (w in words) {
        borrow val lw = view_s(w)
        println(lw)
    }
}
"#;
    let stdout = run_koven(source);
    assert_eq!(stdout, "1\n3\n4\n10\n20\n5\n9\na\nb\n");
}

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "koven-r-loop-cli-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed),
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(self.path());
    }
}
