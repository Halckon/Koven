//! The ordinary project host lowers one source-qualified conditional resource transfer.
use super::*;

#[test]
fn project_conditional_resource_crosses_the_real_class_and_own_call_source() {
    let project = TestProject::create("resource-cross-source");
    let manifest = project.manifest(&["src"]);
    let resource = r#"
package app
class Guard(val label: String) { deinit() { println(this.label) } }
fun sink(own item: Guard): Unit { println("consume") }
"#;
    let caller = r#"
package app
fun work(flag: Boolean): Unit {
    val original = Guard("original")
    val unrelated = Guard("unrelated")
    if (flag) { sink(original) } else { println("retain") }
    println("join")
    return
}
fun main(): Unit {
    work(false)
    work(true)
}
"#;
    project.write("src/app/Resource.ko", resource);
    project.write("src/app/Caller.ko", caller);
    let check = || {
        run([
            OsStr::new("check"),
            OsStr::new("--project"),
            manifest.as_os_str(),
        ])
    };
    let checked = check();
    assert_eq!(checked.status.code(), Some(0), "{checked:?}");
    assert!(
        checked.stdout.is_empty() && checked.stderr.is_empty(),
        "{checked:?}"
    );
    let exe = project.join("conditional-resource");
    let built = project_build(&manifest, "app.main", &exe, None);
    assert_eq!(built.status.code(), Some(0), "{built:?}");
    assert!(
        built.stdout.is_empty() && built.stderr.is_empty(),
        "{built:?}"
    );
    let output = Command::new(exe).output().unwrap();
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    assert_eq!(
        output.stdout,
        b"retain
join
unrelated
original
consume
original
join
unrelated
"
    );

    // Still two real user inputs and the same logic, but the ordinary project
    // retry is specifically bounded to the authenticated cross-file nominal.
    project.write(
        "src/app/Resource.ko",
        "package app
fun harmless(): Unit {}
",
    );
    project.write(
        "src/app/Caller.ko",
        &format!("{resource}{}", caller.replace("package app", "")),
    );
    let rejected = check();
    assert_eq!(rejected.status.code(), Some(2), "{rejected:?}");
    assert_eq!(
        rejected.stderr,
        b"error: check failed: ownership analysis contains deferred codegen facts
"
    );
    let forbidden = project.join("forbidden");
    let rejected = project_build(&manifest, "app.main", &forbidden, None);
    assert!(
        !rejected.status.success() && !forbidden.exists(),
        "{rejected:?}"
    );
}
