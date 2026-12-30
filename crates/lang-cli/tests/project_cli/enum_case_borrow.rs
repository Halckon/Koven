//! SPEC-0320: basic and constant project paths retain direct enum Borrow.
use super::{Command, OsStr, TestProject, fs, project_build, run};

#[path = "../support/enum_case_borrow.rs"]
mod support;
use support::{BuildRunCase, SOURCE, assert_successes, remaining_temporaries};

#[test]
fn project_direct_case_borrow_builds_and_runs() {
    let mut cases = Vec::new();
    for (context, prefix) in [
        ("project basic", ""),
        (
            "project constant",
            "const val ENUM_BORROW_MARKER: Int = 1\n",
        ),
    ] {
        let project = TestProject::create("enum-case-borrow");
        let manifest = project.manifest(&["src"]);
        let text = format!("{prefix}{SOURCE}");
        project.write("src/main.ko", &text);
        let source = project.join("src/main.ko");
        let executable = project.join("enum-borrow");
        let built = project_build(&manifest, "main", &executable, None);
        let executed = run([
            OsStr::new("run"),
            OsStr::new("--project"),
            manifest.as_os_str(),
            OsStr::new("--entry"),
            OsStr::new("main"),
        ]);
        let executable_exists = executable.is_file();
        let artifact = (built.status.success() && executable_exists).then(|| {
            Command::new(&executable)
                .output()
                .expect("ordinary built artifact starts")
        });
        cases.push(BuildRunCase {
            context,
            built,
            executed,
            artifact,
            executable_exists,
            source_unchanged: fs::read(&source).expect("read project source") == text.as_bytes(),
            remaining_temporaries: remaining_temporaries(project.path()),
        });
    }
    assert_successes(&cases);
}

#[test]
fn move_only_enum_field_stays_borrowed_when_read_from_the_active_case() {
    const TYPES: &str = "class Leaf(val marker: String, val number: Int)
\
                         enum class Message { Text(value: String), Number(value: Int), Nested(leaf: Leaf) }";
    const VISITOR: &str = r#"
fun inspect(message: Message): Unit = when (message) {
    is Message.Text -> println(message.value)
    is Message.Number -> println("number ${message.value}")
    is Message.Nested -> println("nested ${message.leaf.number}")
}
"#;
    const MAIN: &str = r#"
fun main(): Unit {
    val first: Message = Message.Text("payload")
    val second: Message = Message.Number(17)
    val third: Message = Message.Nested(Leaf("nested", 42))
    inspect(first)
    inspect(second)
    inspect(third)
    inspect(first)
}
"#;
    let project = TestProject::create("borrowed-enum-fields");
    let manifest = project.manifest(&["src"]);
    project.write("single.ko", &format!("{TYPES}\n{VISITOR}\n{MAIN}"));
    project.write("src/app/Types.ko", &format!("package app\n{TYPES}\n"));
    project.write("src/app/Inspect.ko", &format!("package app\n{VISITOR}"));
    project.write("src/app/Main.ko", &format!("package app\n{MAIN}"));
    let source = project.join("single.ko");
    for result in [
        run([OsStr::new("run"), source.as_os_str()]),
        run([
            OsStr::new("run"),
            OsStr::new("--project"),
            manifest.as_os_str(),
            OsStr::new("--entry"),
            OsStr::new("app.main"),
        ]),
    ] {
        assert_eq!(result.status.code(), Some(0), "{result:?}");
        assert_eq!(result.stdout, b"payload\nnumber 17\nnested 42\npayload\n");
        assert!(result.stderr.is_empty(), "{result:?}");
    }
}

// The active MoveOnly payload is borrowed anew in each round and after the loop;
// neither continue nor break may transfer the enclosing enum owner.
#[test]
fn borrowed_active_enum_payload_survives_while_jumps_and_post_loop_read() {
    const TYPES: &str = r#"
enum class Message { Text(text: String), Number(n: Int) }
"#;
    const VISITOR: &str = r#"
fun inspect(msg: Message, rounds: Int): Unit {
    var i = 0
    while (i < rounds) {
        i = i + 1
        when (msg) {
            is Message.Text -> {
                println(msg.text)
                if (i == 1) { continue }
                if (i == 3) { break }
                println("natural")
            }
            is Message.Number -> println("number ${msg.n}")
        }
        println("tail")
    }
    when (msg) {
        is Message.Text -> println("post ${msg.text}")
        is Message.Number -> println("post ${msg.n}")
    }
}
"#;
    const MAIN: &str = r#"
fun main(): Unit {
    val first: Message = Message.Text("payload")
    val second: Message = Message.Number(17)
    println("zero")
    inspect(first, 0)
    println("four")
    inspect(first, 4)
    println("two")
    inspect(second, 2)
    when (first) {
        is Message.Text -> println("owner ${first.text}")
        is Message.Number -> println("owner ${first.n}")
    }
    when (second) {
        is Message.Text -> println("owner ${second.text}")
        is Message.Number -> println("owner ${second.n}")
    }
}
"#;
    let project = TestProject::create("borrowed-enum-while-jumps");
    let manifest = project.manifest(&["src"]);
    project.write("single.ko", &format!("{TYPES}\n{VISITOR}\n{MAIN}"));
    project.write("src/app/Types.ko", &format!("package app\n{TYPES}\n"));
    project.write("src/app/Inspect.ko", &format!("package app\n{VISITOR}"));
    project.write("src/app/Main.ko", &format!("package app\n{MAIN}"));
    let source = project.join("single.ko");
    for result in [
        run([OsStr::new("run"), source.as_os_str()]),
        run([
            OsStr::new("run"),
            OsStr::new("--project"),
            manifest.as_os_str(),
            OsStr::new("--entry"),
            OsStr::new("app.main"),
        ]),
    ] {
        assert_eq!(result.status.code(), Some(0), "{result:?}");
        assert_eq!(
            result.stdout,
            b"zero\npost payload\nfour\npayload\npayload\nnatural\ntail\npayload\npost payload\ntwo\nnumber 17\ntail\nnumber 17\ntail\npost 17\nowner payload\nowner 17\n"
        );
        assert!(result.stderr.is_empty(), "{result:?}");
    }
}

#[test]
fn move_only_enum_display_borrows_implicit_payload_on_both_sides_of_concat() {
    const TYPES: &str = r#"
enum class Message : Display {
    Text(value: String), Prefix(value: String), Template(value: String), Number(value: Int);
    override fun toString(): String = when (this) {
        is Text -> "text: " + value
        is Prefix -> value + "!"
        is Template -> "template: ${value}"
        is Number -> "number ${value}"
    }
}
"#;
    const MAIN: &str = r#"
fun main(): Unit {
    val first: Message = Message.Text("payload")
    val second: Message = Message.Number(17)
    val third: Message = Message.Prefix("prefix")
    val template: Message = Message.Template("render")
    println("${first}")
    println("${second}")
    println("${third}")
    println("${template}")
    println("${first}")
}
"#;
    let project = TestProject::create("borrowed-enum-this-fields");
    let manifest = project.manifest(&["src"]);
    project.write("single.ko", &format!("{TYPES}\n{MAIN}"));
    project.write("src/app/Types.ko", &format!("package app\n{TYPES}"));
    project.write("src/app/Main.ko", &format!("package app\n{MAIN}"));
    let source = project.join("single.ko");
    for result in [
        run([OsStr::new("run"), source.as_os_str()]),
        run([
            OsStr::new("run"),
            OsStr::new("--project"),
            manifest.as_os_str(),
            OsStr::new("--entry"),
            OsStr::new("app.main"),
        ]),
    ] {
        assert_eq!(result.status.code(), Some(0), "{result:?}");
        assert_eq!(
            result.stdout,
            b"text: payload\nnumber 17\nprefix!\ntemplate: render\ntext: payload\n"
        );
        assert!(result.stderr.is_empty(), "{result:?}");
    }
}

// Every template operand borrows its actual active payload; a repeated field
// read and the following match must not consume the enclosing owner.
#[test]
fn owned_active_enum_interpolation_borrows_each_payload_and_retains_owner() {
    const TYPES: &str = r#"
enum class Msg { Pair2(a: String, b: String), Quit }
"#;
    const MAIN: &str = r#"
fun main(): Unit {
    val m: Msg = Msg.Pair2("left", "right")
    when (m) {
        is Msg.Pair2 -> println("${m.a}|${m.b}|${m.a}")
        is Msg.Quit -> error("wrong case")
    }
    when (m) {
        is Msg.Pair2 -> println(m.b)
        is Msg.Quit -> error("wrong case")
    }
}
"#;
    let project = TestProject::create("owned-enum-multi-string-interpolation");
    let manifest = project.manifest(&["src"]);
    project.write("single.ko", &format!("{TYPES}\n{MAIN}"));
    project.write("src/app/Types.ko", &format!("package app\n{TYPES}"));
    project.write("src/app/Main.ko", &format!("package app\n{MAIN}"));
    let source = project.join("single.ko");
    for result in [
        run([OsStr::new("run"), source.as_os_str()]),
        run([
            OsStr::new("run"),
            OsStr::new("--project"),
            manifest.as_os_str(),
            OsStr::new("--entry"),
            OsStr::new("app.main"),
        ]),
    ] {
        assert_eq!(result.status.code(), Some(0), "{result:?}");
        assert_eq!(result.stdout, b"left|right|left\nright\n");
        assert!(result.stderr.is_empty(), "{result:?}");
    }
}

// The same narrowed owner is delivered to a root-typed ordinary Borrow formal.
#[test]
fn retained_active_enum_case_can_be_passed_to_root_borrow_formal() {
    const TYPES: &str = r#"
enum class Msg { Pair2(a: String, b: String), Quit }
"#;
    const MAIN: &str = r#"
fun main(): Unit {
    val m: Msg = Msg.Pair2("left", "right")
    when (m) {
        is Msg.Pair2 -> println("${m.a}|${m.b}|${m.a}")
        is Msg.Quit -> error("wrong case")
    }
    report(m)
}
"#;
    const REPORT: &str = r#"fun report(m: Msg): Unit {
    when (m) {
        is Msg.Pair2 -> println(m.b)
        is Msg.Quit -> error("wrong case")
    }
}
"#;
    let project = TestProject::create("owned-enum-delegated-rematch");
    let manifest = project.manifest(&["src"]);
    project.write("single.ko", &format!("{TYPES}\n{MAIN}\n{REPORT}"));
    project.write("src/app/Types.ko", &format!("package app\n{TYPES}"));
    project.write("src/app/Main.ko", &format!("package app\n{MAIN}"));
    project.write("src/app/Report.ko", &format!("package app\n{REPORT}"));
    let source = project.join("single.ko");
    for result in [
        run([OsStr::new("run"), source.as_os_str()]),
        run([
            OsStr::new("run"),
            OsStr::new("--project"),
            manifest.as_os_str(),
            OsStr::new("--entry"),
            OsStr::new("app.main"),
        ]),
    ] {
        assert_eq!(result.status.code(), Some(0), "{result:?}");
        assert_eq!(result.stdout, b"left|right|left\nright\n");
        assert!(result.stderr.is_empty(), "{result:?}");
    }
}

#[test]
fn active_case_borrow_does_not_expose_inactive_or_owned_payloads() {
    const WRONG_CASE: &str = r#"
enum class Message { Text(text: String), Number(n: Int) }
fun inspect(message: Message): Unit {
    when (message) {
        is Message.Number -> println(message.text)
        is Message.Text -> {}
    }
}
fun main(): Unit { val message: Message = Message.Text("text"); inspect(message) }
"#;
    const MOVE_OUT: &str = r#"
enum class Message { Text(text: String), Number(n: Int) }
fun consume(own text: String): Unit { println(text) }
fun inspect(message: Message): Unit {
    when (message) {
        is Message.Text -> consume(message.text)
        is Message.Number -> {}
    }
}
fun main(): Unit { val message: Message = Message.Text("text"); inspect(message) }
"#;
    let project = TestProject::create("borrowed-enum-reject");
    for (fixture, text, code, fragment) in [
        ("wrong-case.ko", WRONG_CASE, "L0113", "text"),
        ("move-out.ko", MOVE_OUT, "L0133", "text"),
    ] {
        project.write(fixture, text);
        let source = project.join(fixture);
        let executable = project.join(&format!("{fixture}.bin"));
        let result = run([
            OsStr::new("--message-format=json"),
            OsStr::new("build"),
            source.as_os_str(),
            OsStr::new("-o"),
            executable.as_os_str(),
        ]);
        assert!(
            !result.status.success() && !executable.exists(),
            "{result:?}"
        );
        assert!(result.stdout.is_empty(), "{result:?}");
        let stderr = String::from_utf8(result.stderr).unwrap();
        let [line] = stderr.lines().collect::<Vec<_>>()[..] else {
            panic!("one structured diagnostic: {stderr}");
        };
        let diagnostic: serde_json::Value = serde_json::from_str(line).unwrap();
        assert_eq!(diagnostic["code"], code);
        let primary = &diagnostic["primary"];
        let start = primary["byte_start"].as_u64().unwrap() as usize;
        let end = primary["byte_end"].as_u64().unwrap() as usize;
        assert_eq!(&text[start..end], fragment);
        if code == "L0113" {
            assert_inactive_enum_payload(&diagnostic, source.to_str().unwrap(), text);
        }
    }

    // Keep the same source under a Project entry as well. The inactive case
    // must not produce an executable in either entry shape.
    let manifest = project.manifest(&["src"]);
    let text = format!("package app\n{WRONG_CASE}");
    project.write("src/app/Main.ko", &text);
    let executable = project.join("wrong-case-project.bin");
    let result = run([
        OsStr::new("--message-format=json"),
        OsStr::new("build"),
        OsStr::new("--project"),
        manifest.as_os_str(),
        OsStr::new("--entry"),
        OsStr::new("app.main"),
        OsStr::new("-o"),
        executable.as_os_str(),
    ]);
    assert_eq!(result.status.code(), Some(1), "{result:?}");
    assert!(
        result.stdout.is_empty() && !executable.exists(),
        "{result:?}"
    );
    let stderr = String::from_utf8(result.stderr).unwrap();
    let [line] = stderr.lines().collect::<Vec<_>>()[..] else {
        panic!("one structured diagnostic: {stderr}");
    };
    let diagnostic: serde_json::Value = serde_json::from_str(line).unwrap();
    assert_inactive_enum_payload(&diagnostic, "src/app/Main.ko", &text);
}

fn assert_inactive_enum_payload(diagnostic: &serde_json::Value, source: &str, text: &str) {
    assert_eq!(diagnostic["code"], "L0113");
    assert_eq!(diagnostic["severity"], "error");
    let start = text.find("message.text").unwrap() + "message.".len();
    let primary = &diagnostic["primary"];
    assert_eq!(primary["source"], source);
    assert_eq!(primary["byte_start"], start);
    assert_eq!(primary["byte_end"], start + "text".len());
    let [label] = diagnostic["details"].as_array().unwrap().as_slice() else {
        panic!("one declaring case label: {diagnostic}");
    };
    assert_eq!(label["kind"], "label");
    assert_eq!(label["message"], "payload is declared by this case");
    let case_start = text.find("Text(text: String)").unwrap();
    let location = &label["location"];
    assert_eq!(location["source"], source);
    assert_eq!(location["byte_start"], case_start);
    assert_eq!(location["byte_end"], case_start + "Text".len());
}

#[test]
fn enum_guard_payload_survives_a_second_test_in_both_entry_modes() {
    let types = "enum class Reply { Empty, Count(value: Int) }";
    let source = r#"
fun read(input: Reply): Int {
    val reply = input
    if (reply is Reply.Empty) return 0
    if (reply is Reply.Count) {}
    return reply.value
}
fun main(): Unit {
    println(read(Reply.Empty).toString())
    println(read(Reply.Count(42)).toString())
}
"#;
    let project = TestProject::create("guard-payload-retest");
    let manifest = project.manifest(&["src"]);
    project.write("single.ko", &format!("{types}\n{source}"));
    project.write("src/app/Reply.ko", &format!("package app\n{types}"));
    project.write("src/app/Main.ko", &format!("package app\n{source}"));
    for result in [
        run([OsStr::new("run"), project.join("single.ko").as_os_str()]),
        run([
            OsStr::new("run"),
            OsStr::new("--project"),
            manifest.as_os_str(),
            OsStr::new("--entry"),
            OsStr::new("app.main"),
        ]),
    ] {
        assert!(result.status.success(), "{result:?}");
        assert_eq!(result.stdout, b"0\n42\n");
        assert!(result.stderr.is_empty(), "{result:?}");
    }
}
