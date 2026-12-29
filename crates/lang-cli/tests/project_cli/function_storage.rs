//! ADR-0034 延后的函数值存储（L0145）：失败落在字段声明时，只指向向该字段存入函数值的构造。
use super::*;

/// 更早的文件里有合法的函数值构造 `Ok(...)`，也有另一个字段的构造；诊断不得指向它们。
#[test]
fn unsupported_function_field_points_at_its_own_construction_across_files() {
    let project = TestProject::create("function-storage");
    let manifest = project.manifest(&["src"]);
    project.write(
        "src/app/Early.ko",
        "package app\nclass D(val n: Int)\n\
         fun make(own d: D): Result<(Int) -> Int, String> = Ok(move { k -> d.n + k })\n",
    );
    project.write(
        "src/lib/Cmd.ko",
        "package lib\nclass Cmd(val name: Int, val run: (Int) -> Int)\n",
    );
    project.write(
        "src/zoo/Main.ko",
        "package zoo\nimport app.D\nimport app.make\nimport lib.Cmd\n\
         fun inc(n: Int): Int = n + 1\n\
         fun start(): Unit {\n    val r = make(D(1))\n    val c = Cmd(1, ::inc)\n    println(\"${c.run(2)}\")\n}\n",
    );
    let output = project_build(&manifest, "zoo.start", &project.join("out"), None);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{stderr}");
    assert!(stderr.contains("error[L0145]"), "{stderr}");
    assert!(stderr.contains("src/zoo/Main.ko:8:13-8:26"), "{stderr}");
    assert!(!stderr.contains("Early.ko"), "{stderr}");
}
