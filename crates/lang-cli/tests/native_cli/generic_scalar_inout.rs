//! 泛型 `inout` 形参特化为标量/Copyable 类型时的赋值与转发（SPEC-1335 G4）。
use super::assert_both_native_entries;

#[test]
fn generic_inout_parameter_assignment_works_for_copyable_and_move_only() {
    assert_both_native_entries(
        r#"
class Res(val id: Int) {
    deinit() { println("drop:" + this.id.toString()) }
}

fun <T> replace_val(inout slot: T, own v: T): Unit {
    slot = v
}

fun <T> forward_replace(inout slot: T, own v: T): Unit {
    replace_val(&slot, v)
}

fun main(): Unit {
    var x: Int = 1
    replace_val(&x, 9)
    forward_replace(&x, 42)
    println("int:" + x.toString())

    var b: Boolean = false
    replace_val(&b, true)
    if (b) { println("bool:true") }

    var opt: Int? = null
    replace_val<Int?>(&opt, 7)
    println("opt:" + (opt ?: 0).toString())

    var r = Res(1)
    replace_val(&r, Res(2))
    println("res:" + r.id.toString())
}
"#,
        b"int:42\nbool:true\nopt:7\ndrop:1\nres:2\ndrop:2\n",
    );
}

/// TM-X05: same SPEC-1335 direct/one-relay contract, with only the missing
/// MoveOnly representatives. These are observations, not a production change.
mod relay_census {
    use super::super::*;

    const REPLACE: &str = r#"fun <T> replace_val(inout slot: T, own v: T): Unit {
    slot = v
}
fun <T> forward_replace(inout slot: T, own v: T): Unit {
    replace_val(&slot, v)
}
"#;

    fn assert_delivery(caller: &str, expected: &[u8]) {
        let source = format!("{REPLACE}{caller}");
        let directory = TestDirectory::create();
        let single = directory.join("single.ko");
        fs::write(&single, &source).unwrap();
        fs::create_dir_all(directory.join("src/app")).unwrap();
        fs::write(
            directory.join("src/app/Main.ko"),
            format!("package app\n{source}"),
        )
        .unwrap();
        let manifest = directory.join("project.toml");
        fs::write(
            &manifest,
            "schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\nname = \"generic-inout-relay\"\nsource-roots = [\"src\"]\n",
        )
        .unwrap();

        let mut failures = Vec::new();
        for label in ["single", "project"] {
            let checked = if label == "single" {
                run([OsStr::new("check"), single.as_os_str()])
            } else {
                run([
                    OsStr::new("check"),
                    OsStr::new("--project"),
                    manifest.as_os_str(),
                ])
            };
            println!("{label} FE: {checked:?}");
            if checked.status.code() != Some(0) || !checked.stderr.is_empty() {
                failures.push(format!("{label} FE: {checked:?}"));
                println!("{label} build/CG and native not run: FE failed");
                continue;
            }
            let executable = directory.join(format!("{label}-exe").as_str());
            let built = if label == "single" {
                run([
                    OsStr::new("build"),
                    single.as_os_str(),
                    OsStr::new("-o"),
                    executable.as_os_str(),
                ])
            } else {
                run([
                    OsStr::new("build"),
                    OsStr::new("--project"),
                    manifest.as_os_str(),
                    OsStr::new("--entry"),
                    OsStr::new("app.main"),
                    OsStr::new("-o"),
                    executable.as_os_str(),
                ])
            };
            println!("{label} build/CG: {built:?}");
            if built.status.code() != Some(0)
                || !built.stdout.is_empty()
                || !built.stderr.is_empty()
                || !executable.is_file()
            {
                failures.push(format!(
                    "{label} build/CG: {built:?}; executable exists: {}",
                    executable.is_file()
                ));
                println!("{label} native not run: build/CG failed");
                continue;
            }
            let native = bounded_iteration_run::run(&executable);
            println!("{label} native: {native:?}");
            if native.status.code() != Some(0)
                || native.stdout != expected
                || !native.stderr.is_empty()
            {
                failures.push(format!(
                    "{label} native: {native:?}; expected stdout {expected:?}"
                ));
            }
        }
        assert!(
            failures.is_empty(),
            "TM-X05 delivery failures: {failures:#?}"
        );
    }

    #[test]
    #[ignore = "TM-X05 census: independently verify same generic inout one-relay String contract"]
    fn string_one_relay_replaces_and_returns_caller_place() {
        assert_delivery(
            r#"fun make(s: String): String { println("rhs " + s); return s.clone() }
fun main(): Unit {
    var r = "original"
    forward_replace<String>(&r, make("second"))
    println("got " + r)
    forward_replace<String>(&r, make("third"))
    println("got " + r)
    println("done")
}
"#,
            b"rhs second\ngot second\nrhs third\ngot third\ndone\n",
        );
    }

    #[test]
    #[ignore = "TM-X05 census: independently verify same generic inout one-relay Resource contract"]
    fn resource_one_relay_replaces_and_drops_each_slot_once() {
        assert_delivery(
            r#"class Res(val id: Int) { deinit() { println("drop:${id}") } }
fun make(id: Int): Res { println("rhs:${id}"); return Res(id) }
fun main(): Unit {
    var r = Res(1)
    forward_replace<Res>(&r, make(2))
    println("got:${r.id}")
    forward_replace<Res>(&r, make(3))
    println("got:${r.id}")
    println("done")
}
"#,
            b"rhs:2\ndrop:1\ngot:2\nrhs:3\ndrop:2\ngot:3\ndone\ndrop:3\n",
        );
    }
}
