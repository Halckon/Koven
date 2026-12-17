//! Production Project intake for the sealed ordinary fresh-resource while.
use super::*;

const SOURCE: &str = r#"package app

class Guard(val label: String) { deinit() { println(this.label) } }
fun sink(own arg: Guard): Unit { println("transfer") }
fun work(count: Int): Unit {
    var i = 0
    var take = true
    while (i < count) {
        val item = Guard("drop ${i}")
        if (take) { sink(item) } else { println("retain") }
        println("tail")
        take = !take
        i = i + 1
    }
    println("done")
}
fun main(): Unit {
    work(0)
    work(1)
    work(2)
    work(4)
}
"#;
const EXPECTED: &str = r#"done
transfer
drop 0
tail
done
transfer
drop 0
tail
retain
tail
drop 1
done
transfer
drop 0
tail
retain
tail
drop 1
transfer
drop 2
tail
retain
tail
drop 3
done
"#;

fn check(manifest: &Path) -> Output {
    run([
        OsStr::new("check"),
        OsStr::new("--project"),
        manifest.as_os_str(),
    ])
}

fn rejects_deferred(output: Output) {
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    assert!(
        String::from_utf8_lossy(&output.stderr)
            .contains("ownership analysis contains deferred codegen facts"),
        "{output:?}"
    );
}

#[test]
fn fresh_loop_project_accepts_only_the_reachable_production_receipt() {
    for split in [false, true] {
        let project = TestProject::create("fresh-production-loop");
        let manifest = project.manifest(&["src"]);
        let independent = "fun independent(): Unit { println(\"independent\") }\n";
        if split {
            let (work, main) = SOURCE.rsplit_once("fun main()").unwrap();
            project.write("src/app/Work.ko", work);
            project.write(
                "src/app/Main.ko",
                &format!("package app\nfun main(){main}{independent}"),
            );
        } else {
            project.write("src/app/Main.ko", &format!("{SOURCE}{independent}"));
        }
        let checked = check(&manifest);
        assert!(
            checked.status.success() && checked.stderr.is_empty(),
            "{checked:?}"
        );
        let exe = project.join("program");
        let built = project_build(&manifest, "app.main", &exe, None);
        assert!(
            built.status.success() && built.stderr.is_empty(),
            "{built:?}"
        );
        let output = Command::new(&exe).output().unwrap();
        assert!(
            output.status.success() && output.stderr.is_empty(),
            "{output:?}"
        );
        assert_eq!(output.stdout, EXPECTED.as_bytes());
        let unrelated = project.join("unrelated");
        let rejected = project_build(&manifest, "app.independent", &unrelated, None);
        assert!(
            !rejected.status.success() && !unrelated.exists(),
            "{rejected:?}"
        );
        assert!(
            String::from_utf8_lossy(&rejected.stderr).contains("MissingFact"),
            "{rejected:?}"
        );
    }
}

#[test]
fn fresh_loop_project_rejects_split_owner_and_keeps_test_discovery_unchanged() {
    let project = TestProject::create("fresh-loop-source-boundary");
    let manifest = project.manifest(&["src"]);
    let (owner, work) = SOURCE.split_once("fun work(").unwrap();
    project.write("src/app/Owner.ko", owner);
    project.write("src/app/Main.ko", &format!("package app\nfun work({work}"));
    rejects_deferred(check(&manifest));

    let project = TestProject::create("fresh-loop-test-boundary");
    let manifest = project.manifest(&["src"]);
    project.write("src/app/Main.ko", SOURCE);
    project.write(
        "tests/app/Other.ko",
        "package app\nfun testIndependent(): Unit {}\n",
    );
    let contents = fs::read_to_string(&manifest).unwrap();
    fs::write(&manifest, format!("{contents}test-roots = [\"tests\"]\n")).unwrap();
    let checked = check(&manifest);
    assert!(
        checked.status.success() && checked.stderr.is_empty(),
        "{checked:?}"
    );
    rejects_deferred(run([
        OsStr::new("test"),
        OsStr::new("--project"),
        manifest.as_os_str(),
        OsStr::new("--list"),
    ]));
}
