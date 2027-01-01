//! BR-X04: the exact authored ordinary lexical indexed borrow through
//! unfeatured single-file and split Project CLI entries.
use super::*;

fn original() -> &'static str {
    let frontend = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../lang-frontend/src/ownership_checking/compilation_unit/dataflow/borrow_binding/indexed_lexical_probe.rs"
    ));
    let marker = "const ORIGINAL: &str = r#\"";
    let (_, original) = frontend.split_once(marker).expect("original BR-X04 source");
    let source = original.split_once("\"#;").unwrap().0;
    assert_eq!(source.len(), 247);
    assert_eq!(fingerprint(source), 0xe37b93b8af6a340a);
    source
}

fn fingerprint(text: &str) -> u64 {
    text.bytes().fold(0xcbf29ce484222325u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3)
    })
}

struct Fixture {
    dir: TestProject,
    project: bool,
    entry: PathBuf,
    worker_path: PathBuf,
    worker_text: String,
}

impl Fixture {
    fn new(source: &str, project: bool) -> Self {
        let dir = TestProject::create("brx04-indexed-lexical");
        let (entry, worker_path, worker_text) = if project {
            // The entry, worker, and leaf declarations have distinct actual
            // source identities. Keep the same split as the strict CG gate.
            let (classes, tail) = source.split_once("fun exercise").unwrap();
            let (worker, main) = tail.split_once("fun main").unwrap();
            let worker = format!("package app\nfun exercise{worker}");
            dir.write("src/app/Entry.ko", &format!("package app\nfun main{main}"));
            dir.write("src/app/Work.ko", &worker);
            dir.write("src/app/Holder.ko", &format!("package app\n{classes}"));
            (dir.manifest(&["src"]), dir.join("src/app/Work.ko"), worker)
        } else {
            dir.write("main.ko", source);
            (dir.join("main.ko"), dir.join("main.ko"), source.to_owned())
        };
        Self {
            dir,
            project,
            entry,
            worker_path,
            worker_text,
        }
    }

    fn check(&self) -> Output {
        if self.project {
            run([
                OsStr::new("check"),
                OsStr::new("--project"),
                self.entry.as_os_str(),
            ])
        } else {
            run([OsStr::new("check"), self.entry.as_os_str()])
        }
    }

    fn build(&self, artifact: &Path) -> Output {
        if self.project {
            project_build(&self.entry, "app.main", artifact, None)
        } else {
            run([
                OsStr::new("build"),
                self.entry.as_os_str(),
                OsStr::new("-o"),
                artifact.as_os_str(),
            ])
        }
    }

    fn execute(&self) -> Output {
        if self.project {
            run([
                OsStr::new("run"),
                OsStr::new("--project"),
                self.entry.as_os_str(),
                OsStr::new("--entry"),
                OsStr::new("app.main"),
            ])
        } else {
            run([OsStr::new("run"), self.entry.as_os_str()])
        }
    }

    fn worker_locations(&self, spelling: &str, offset: usize) -> Vec<String> {
        assert_eq!(self.worker_text.matches(spelling).count(), 1);
        let (line, column) = self
            .worker_text
            .lines()
            .enumerate()
            .find_map(|(line, text)| {
                text.find(spelling)
                    .map(|column| (line + 1, column + 1 + offset))
            })
            .expect("actual worker source location");
        if self.project {
            vec![format!("src/app/Work.ko:{line}:{column}")]
        } else {
            let canonical = self.worker_path.canonicalize().unwrap();
            vec![
                format!("{}:{line}:{column}", self.worker_path.display()),
                format!("{}:{line}:{column}", canonical.display()),
            ]
        }
    }
}

fn clean(output: Output, stdout: &[u8]) {
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(output.stdout, stdout, "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
}

#[test]
fn indexed_lexical_borrow_ordinary_cli_check_build_run() {
    for project in [false, true] {
        let fixture = Fixture::new(original(), project);
        clean(fixture.check(), b"");
        let executable = fixture.dir.join("app");
        clean(fixture.build(&executable), b"");
        clean(
            Command::new(&executable)
                .current_dir(fixture.dir.path())
                .output()
                .unwrap(),
            b"kept\n",
        );
        clean(fixture.execute(), b"kept\n");
        assert_no_build_temporaries(fixture.dir.path());
    }
}

#[cfg(unix)]
#[test]
fn indexed_lexical_borrow_ordinary_cli_bounds_before_read() {
    use std::os::unix::process::ExitStatusExt;

    let source = original().replacen("source[0]", "source[1]", 1);
    assert_eq!(fingerprint(&source), 0x0e9a311b5ce246d7);
    for project in [false, true] {
        let fixture = Fixture::new(&source, project);
        let expected = fixture
            .worker_locations("source[1]", 0)
            .into_iter()
            .map(|location| format!("abort: index 1 out of bounds for size 1\n  at {location}\n"))
            .collect::<Vec<_>>();
        clean(fixture.check(), b"");
        let executable = fixture.dir.join("app");
        clean(fixture.build(&executable), b"");
        let artifact = Command::new("bash")
            .args(["-c", "ulimit -c 0 || exit 125; exec \"$1\"", "brx04-bounds"])
            .arg(&executable)
            .current_dir(fixture.dir.path())
            .output()
            .unwrap();
        assert_eq!(artifact.status.signal(), Some(6), "{artifact:?}");
        assert!(artifact.stdout.is_empty(), "{artifact:?}");
        assert!(
            expected
                .iter()
                .any(|text| artifact.stderr == text.as_bytes()),
            "{artifact:?}"
        );
        let executed = fixture.execute();
        assert_eq!(executed.status.code(), Some(134), "{executed:?}");
        assert!(executed.stdout.is_empty(), "{executed:?}");
        assert!(
            expected
                .iter()
                .any(|text| executed.stderr == text.as_bytes()),
            "{executed:?}"
        );
        assert_no_build_temporaries(fixture.dir.path());
    }
}

#[test]
fn indexed_lexical_borrow_ordinary_cli_rejects_unproved_places_and_live_move() {
    let source = original();
    let mutation = source.replace("val source =", "var source =").replace(
        "    println(live)",
        "    source = listOf(Holder(Leaf(\"changed\"), 0))\n    println(live)",
    );
    assert_eq!(mutation.len(), 295);
    assert_eq!(fingerprint(&mutation), 0x352e66d48d9b9200);
    let computed = source.replace("source[0]", "source[0 + 0]");
    let moved = source.replace(
        "    println(live)",
        "    val moved = source\n    println(live)",
    );
    for (source, code) in [(mutation, "L0162"), (computed, "L0162"), (moved, "L0135")] {
        for project in [false, true] {
            let fixture = Fixture::new(&source, project);
            let executable = fixture.dir.join("must-not-exist");
            let location = if code == "L0135" {
                fixture.worker_locations("val moved = source", "val moved = ".len())
            } else {
                fixture.worker_locations("borrow val live", 0)
            };
            let expected = location
                .iter()
                .map(|location| format!("error[{code}] {location}-"))
                .collect::<Vec<_>>();
            for output in [fixture.check(), fixture.build(&executable)] {
                assert_eq!(output.status.code(), Some(1), "{output:?}");
                assert!(output.stdout.is_empty(), "{output:?}");
                let diagnostics = std::str::from_utf8(&output.stderr).unwrap();
                let first = diagnostics.lines().find(|line| line.starts_with("error["));
                assert!(
                    first
                        .is_some_and(|line| expected.iter().any(|prefix| line.starts_with(prefix))),
                    "{diagnostics}"
                );
                if code == "L0135" {
                    assert!(!diagnostics.contains("error[L0162]"), "{diagnostics}");
                }
                assert!(
                    !executable.exists(),
                    "rejected ordinary source emitted an artifact"
                );
            }
            assert_no_build_temporaries(fixture.dir.path());
        }
    }
}
