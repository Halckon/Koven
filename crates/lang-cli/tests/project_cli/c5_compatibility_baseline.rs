use super::*;

fn assert_both_layouts(provider: &str, caller: &str, expected: &[u8]) {
    let project = TestProject::create("c5-ordinary");
    let manifest = project.manifest(&["src"]);
    let single = project.join("single.ko");
    project.write("single.ko", &format!("{provider}\n{caller}"));
    project.write("src/app/Provider.ko", &format!("package app\n{provider}"));
    project.write("src/app/Main.ko", &format!("package app\n{caller}"));
    for output in [
        run([OsStr::new("run"), single.as_os_str()]),
        run([
            OsStr::new("run"),
            OsStr::new("--project"),
            manifest.as_os_str(),
            OsStr::new("--entry"),
            OsStr::new("app.main"),
        ]),
    ] {
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        assert_eq!(output.stdout, expected, "{output:?}");
        assert!(output.stderr.is_empty(), "{output:?}");
    }
}

#[test]
fn c5_borrowed_resource_receiver_agrees_with_field_and_releases_once() {
    assert_both_layouts(
        include_str!("../../../lang-codegen/tests/fixtures/net0_c5/borrowed_receiver_provider.ko"),
        include_str!("../../../lang-codegen/tests/fixtures/net0_c5/borrowed_receiver_caller.ko"),
        b"peek ok\nrelease fd 7\n",
    );
}
