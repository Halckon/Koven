//! SPEC-0898 / ADR-0044：project manifest 的 `language-version` 在公开 CLI 上的行为。
use std::{
    ffi::OsStr,
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicU64, Ordering},
};

static NEXT: AtomicU64 = AtomicU64::new(0);

/// 每个用例独占的临时项目目录。
struct Project(PathBuf);

impl Project {
    fn new(language_version: Option<&str>) -> Self {
        let root = std::env::temp_dir().join(format!(
            "koven-language-version-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(root.join("src/app")).unwrap();
        let version = language_version
            .map(|value| format!("language-version = {value}\n"))
            .unwrap_or_default();
        fs::write(
            root.join("project.toml"),
            format!(
                "schema = \"koven.project\"\nversion = 1\n[project]\nname = \"lv\"\n{version}source-roots = [\"src\"]\n"
            ),
        )
        .unwrap();
        fs::write(
            root.join("src/app/Main.ko"),
            "package app\nfun main(): Unit { println(\"hi\") }\n",
        )
        .unwrap();
        Self(root)
    }

    fn manifest(&self) -> PathBuf {
        self.0.join("project.toml")
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn kovenc(arguments: &[&OsStr]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_kovenc"))
        .args(arguments)
        .output()
        .unwrap()
}

fn check(manifest: &Path, json: bool) -> Output {
    let mut arguments = Vec::new();
    if json {
        arguments.push(OsStr::new("--message-format=json"));
    }
    arguments.extend([
        OsStr::new("check"),
        OsStr::new("--project"),
        manifest.as_os_str(),
    ]);
    kovenc(&arguments)
}

#[test]
fn declared_language_version_one_checks_and_runs_silently() {
    let project = Project::new(Some("\"1\""));
    let checked = check(&project.manifest(), false);
    assert_eq!(checked.status.code(), Some(0), "{checked:?}");
    assert!(checked.stderr.is_empty(), "{checked:?}");
    let ran = kovenc(&[
        OsStr::new("run"),
        OsStr::new("--project"),
        project.manifest().as_os_str(),
        OsStr::new("--entry"),
        OsStr::new("app.main"),
    ]);
    assert_eq!(ran.status.code(), Some(0), "{ran:?}");
    assert_eq!(ran.stdout, b"hi\n");
    assert!(ran.stderr.is_empty(), "{ran:?}");
}

#[test]
fn missing_language_version_warns_in_human_output_only() {
    let project = Project::new(None);
    let checked = check(&project.manifest(), false);
    assert_eq!(checked.status.code(), Some(0), "{checked:?}");
    let stderr = String::from_utf8_lossy(&checked.stderr);
    assert!(
        stderr.starts_with("warning: project.toml does not declare project.language-version"),
        "{stderr}"
    );
    assert_eq!(stderr.lines().count(), 1, "{stderr}");
    let ran = kovenc(&[
        OsStr::new("run"),
        OsStr::new("--project"),
        project.manifest().as_os_str(),
        OsStr::new("--entry"),
        OsStr::new("app.main"),
    ]);
    assert_eq!(ran.status.code(), Some(0), "{ran:?}");
    assert_eq!(ran.stdout, b"hi\n");
    assert!(
        String::from_utf8_lossy(&ran.stderr).starts_with("warning:"),
        "{ran:?}"
    );
    let json = check(&project.manifest(), true);
    assert_eq!(json.status.code(), Some(0), "{json:?}");
    assert!(json.stderr.is_empty(), "{json:?}");
}

#[test]
fn unsupported_language_version_fails_and_lists_supported_values() {
    let project = Project::new(Some("\"2\""));
    let checked = check(&project.manifest(), false);
    assert_ne!(checked.status.code(), Some(0), "{checked:?}");
    let stderr = String::from_utf8_lossy(&checked.stderr);
    assert!(
        stderr.contains("unsupported project.language-version \"2\"; supported: \"1\""),
        "{stderr}"
    );
    assert!(!stderr.contains("warning:"), "{stderr}");
}

/// `--` 之后是程序实参：单文件 run 不得把其中的 `--project` 当作编译器选项去读取 manifest。
#[test]
fn program_arguments_after_separator_never_trigger_the_manifest_warning() {
    let project = Project::new(None);
    let source = project.0.join("single.ko");
    fs::write(
        &source,
        "fun main(args: Array<String>): Unit { for (arg in args) { println(arg) } }\n",
    )
    .unwrap();
    let ran = kovenc(&[
        OsStr::new("run"),
        source.as_os_str(),
        OsStr::new("--"),
        OsStr::new("--project"),
        project.manifest().as_os_str(),
    ]);
    assert_eq!(ran.status.code(), Some(0), "{ran:?}");
    assert_eq!(
        ran.stdout,
        format!("--project\n{}\n", project.manifest().display()).into_bytes(),
        "{ran:?}"
    );
    assert!(ran.stderr.is_empty(), "{ran:?}");
}
