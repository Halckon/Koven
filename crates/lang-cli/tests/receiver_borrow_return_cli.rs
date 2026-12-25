//! N09: `borrow T from this` on instance methods (generic and non-generic classes/value classes)
//! across both single-file and project CLI modes.

use std::{
    ffi::OsStr,
    fs,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicU64, Ordering},
};

static NEXT_DIR: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn create(label: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "koven-receiver-borrow-{label}-{}-{}",
            std::process::id(),
            NEXT_DIR.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).expect("temp directory must be creatable");
        Self(path)
    }

    fn join(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    fn write(&self, name: &str, text: &str) {
        let path = self.join(name);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("parent directory must be creatable");
        }
        fs::write(path, text).expect("fixture must be writable");
    }

    fn manifest(&self) -> PathBuf {
        self.write(
            "project.toml",
            "schema = \"koven.project\"\nversion = 1\n\n[project]\nlanguage-version = \"1\"\nname = \"receiver-borrow-project\"\nsource-roots = [\"src\"]\n",
        );
        self.join("project.toml")
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn run(arguments: impl IntoIterator<Item = impl AsRef<OsStr>>) -> Output {
    Command::new(env!("CARGO_BIN_EXE_kovenc"))
        .args(arguments)
        .output()
        .expect("kovenc must launch")
}

fn clean(output: Output, expected: &[u8]) {
    assert!(output.status.success(), "{output:?}");
    assert_eq!(output.stdout, expected, "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
}

#[test]
fn generic_receiver_borrow_return_runs_in_single_and_project_modes() {
    const SOURCE: &str = r#"class Inner(val label: String)
class Holder<T>(val item: T) {
    fun get(): borrow T from this = this.item
    fun getBlock(): borrow T from this {
        return this.item
    }
    fun implicit(): borrow T from this = item
    fun forwarded(): borrow T from this = this.get()
    fun forwardedImplicit(): borrow T from this = get()
    fun forwardedBlock(): borrow T from this {
        return get()
    }
    fun identity(): borrow Holder<T> from this = this
}
class PlainHolder(val item: String) {
    fun get(): borrow String from this {
        return this.item
    }
}
class Outer(val inner: Inner) {
    fun nested(): borrow String from this = this.inner.label
}
value class Wrap<T>(val value: T) {
    fun peek(): borrow T from this = this.value
}
class Pair<A, B>(val first: A, val second: B) {
    fun getFirst(offset: Int): borrow A from this = this.first
    fun getSecond(tag: String): borrow B from this = this.second
}
fun show(s: String): Unit { println(s) }
fun checkEq(actual: Int, expected: Int, label: String): Unit {
    if (actual == expected) { println(label) }
}
fun forwardParam(borrow p: Pair<String, Int>): borrow String from p = p.getFirst(7)
fun main(): Unit {
    val hs = Holder("x")
    println(hs.get())
    println(hs.getBlock())
    borrow val b1 = hs.implicit()
    println(b1)
    show(hs.forwarded())
    show(hs.forwardedImplicit())
    show(hs.forwardedBlock())
    borrow val selfRef = hs.identity()
    println(selfRef.item)

    val ph = PlainHolder("plain")
    println(ph.get())

    val hi = Holder(42)
    borrow val b2 = hi.get()
    checkEq(b2, 42, "int-ok")

    val o = Outer(Inner("deep"))
    println(o.nested())

    val w = Wrap("wrapped")
    println(w.peek())

    val pair = Pair("alpha", 9)
    println(pair.getFirst(1))
    borrow val sec = pair.getSecond("tag")
    checkEq(sec, 9, "pair-ok")
    println(forwardParam(pair))
}
"#;
    const EXPECTED: &[u8] =
        b"x\nx\nx\nx\nx\nx\nx\nplain\nint-ok\ndeep\nwrapped\nalpha\npair-ok\nalpha\n";

    let single = TempDir::create("single");
    let source = single.join("main.ko");
    single.write("main.ko", SOURCE);
    clean(run([OsStr::new("check"), source.as_os_str()]), b"");
    clean(run([OsStr::new("run"), source.as_os_str()]), EXPECTED);

    let project = TempDir::create("project");
    let manifest = project.manifest();
    project.write("src/app/Main.ko", &format!("package app\n{SOURCE}"));
    clean(
        run([
            OsStr::new("check"),
            OsStr::new("--project"),
            manifest.as_os_str(),
        ]),
        b"",
    );
    clean(
        run([
            OsStr::new("run"),
            OsStr::new("--project"),
            manifest.as_os_str(),
            OsStr::new("--entry"),
            OsStr::new("app.main"),
        ]),
        EXPECTED,
    );
}

#[test]
fn receiver_borrow_return_rejects_escape_conflict_and_invalid_sources() {
    let cases = [
        (
            "escape-to-val",
            "class Holder<T>(val item: T) { fun get(): borrow T from this = this.item }\nfun main(): Unit { val h = Holder(\"x\"); val x = h.get(); println(x) }\n",
            "error[L0163]",
        ),
        (
            "wrong-origin-temp",
            "class Holder<T>(val item: T) { fun bad(): borrow String from this = \"temp\" }\nfun main(): Unit { val h = Holder(\"x\"); println(h.bad()) }\n",
            "error[L0162]",
        ),
        (
            "own-receiver",
            "class Holder<T>(val item: T) { own fun bad(): borrow T from this = this.item }\nfun main(): Unit { val h = Holder(\"x\"); println(h.bad()) }\n",
            "error[L0162]",
        ),
        (
            "conflicting-mutation",
            "class Holder<T>(var item: T) { fun get(): borrow T from this = this.item\n inout fun set(own v: T): Unit { this.item = v } }\nfun main(): Unit { var h = Holder(\"a\"); borrow val x = h.get(); h.set(\"b\"); println(x) }\n",
            "error[L0135]",
        ),
        (
            "temporary-receiver",
            "class Holder<T>(val item: T) { fun get(): borrow T from this = this.item }\nfun main(): Unit { println(Holder(\"x\").get()) }\n",
            "error[L0164]",
        ),
        (
            "inout-receiver",
            "class Holder<T>(var item: T) { inout fun bad(): borrow T from this = this.item }\nfun main(): Unit { var h = Holder(\"x\"); println(h.bad()) }\n",
            "error[L0164]",
        ),
    ];

    for (label, source, expected_code) in cases {
        let dir = TempDir::create(&format!("neg-{label}"));
        let path = dir.join("neg.ko");
        dir.write("neg.ko", source);
        let output = run([OsStr::new("check"), path.as_os_str()]);
        assert_eq!(output.status.code(), Some(1), "{label}: {output:?}");
        assert!(output.stdout.is_empty(), "{label}: {output:?}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains(expected_code),
            "{label}: expected {expected_code}, got:\n{stderr}"
        );
    }
}

// Guide 10 permits a Copyable read from a borrowed binding. Exercise it in
// the direct caller condition, rather than forwarding it to checkEq.
#[test]
fn generic_receiver_borrowed_scalar_condition_runs_in_both_entries() {
    const SOURCE: &str = r#"class Holder<T>(val item: T) { fun get(): borrow T from this = this.item }
fun consume(own h: Holder<Int>): Unit {}
fun branch(value: Int): Unit {
    val holder = Holder(value)
    borrow val kept = holder.get()
    if (kept == 42) {
        println("match")
    } else {
        println("other")
    }
}
fun main(): Unit {
    branch(42)
    branch(7)
}
"#;
    const CONDITION: &str = "    if (kept == 42) {";
    assert_eq!(SOURCE.matches(CONDITION).count(), 1);
    let moved = SOURCE.replacen(CONDITION, "    consume(holder)\n    if (kept == 42) {", 1);
    let mut observed = Vec::new();
    for (label, project) in [("scalar-if-single", false), ("scalar-if-project", true)] {
        let dir = TempDir::create(label);
        let source = if project {
            "src/app/Main.ko"
        } else {
            "main.ko"
        };
        let path = dir.join(source);
        let invocation = if project {
            dir.manifest()
        } else {
            path.clone()
        };
        let write = |text: &str| {
            if project {
                dir.write(source, &format!("package app\n{text}"));
            } else {
                dir.write(source, text);
            }
        };
        let check = || {
            if project {
                run([
                    OsStr::new("check"),
                    OsStr::new("--project"),
                    invocation.as_os_str(),
                ])
            } else {
                run([OsStr::new("check"), invocation.as_os_str()])
            }
        };
        write(SOURCE);
        let checked = check();
        let executed = checked.status.success().then(|| {
            if project {
                run([
                    OsStr::new("run"),
                    OsStr::new("--project"),
                    invocation.as_os_str(),
                    OsStr::new("--entry"),
                    OsStr::new("app.main"),
                ])
            } else {
                run([OsStr::new("run"), invocation.as_os_str()])
            }
        });

        // The same borrow remains live at the condition, so consuming its
        // owner before that read must still be rejected in both modes.
        write(&moved);
        let rejected = check();
        observed.push((label, checked, executed, rejected));
    }
    // Collect both independent entries before the strict oracle so a first
    // refusal cannot silently hide the other entry or its negative control.
    for (label, checked, executed, rejected) in &observed {
        assert!(
            checked.status.success() && checked.stdout.is_empty() && checked.stderr.is_empty(),
            "{label}: {observed:?}"
        );
        let executed = executed.as_ref().expect("positive check succeeded");
        assert!(
            executed.status.success()
                && executed.stdout == b"match\nother\n"
                && executed.stderr.is_empty(),
            "{label}: {observed:?}"
        );
        assert!(
            rejected.status.code() == Some(1)
                && rejected.stdout.is_empty()
                && String::from_utf8_lossy(&rejected.stderr).contains("error[L0135]"),
            "{label}: {observed:?}"
        );
    }
}
