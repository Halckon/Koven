//! 通用投影在带标准源码的编译单元中（`host::standard`）：引用标准库的用户函数，以及标准源码自身的
//! 函数，与 CLI 一样和标准源码一起分析。期望值与同一单元上的前端 `analyze_basic_unit_ownership`
//! 对照，注释为前端诊断；偏移从 `fun f` 起算。
mod general_input;
#[allow(dead_code)]
mod host;
#[allow(dead_code)]
#[path = "host/output.rs"]
mod output_host;

use general_input::{project, project_with_standard};
use host::standard::SOURCES;
use lang_frontend_kernel::Failure;
use std::{fs, path::Path};

const PRE: &str = "import koven.io.Path\n\
class R(val id: Int)\n\
fun take(own r: R) {}\n";

const REPO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../..");

#[test]
fn the_standard_sources_match_the_cli_unit() {
    // 宿主复刻 CLI 的装配；CLI 增删或调整标准源码时，这里必须同步，否则对照的不是 CLI 的单元。
    let cli = fs::read_to_string(format!("{REPO}/crates/lang-cli/src/standard_sources.rs"))
        .expect("CLI 标准源码装配");
    // CLI 的实际登记次序：按 `register(.., X_PATH, ..)` 与 `append_builtin_display` 调用出现的顺序，
    // 常量名经 `const X_PATH: &str = "..."` 换成路径。
    let constants: Vec<(&str, &str)> = cli
        .lines()
        .filter_map(|line| line.strip_prefix("const ")?.split_once("_PATH: &str = \""))
        .map(|(name, rest)| (name, rest.trim_end_matches("\";")))
        .collect();
    // rustfmt 可以把 register 调用拆成多行；只识别真实装配函数内的 let 登记和 display 调用，
    // 不把注释、字符串或其他辅助函数中的同名片段计入。
    let append_body = cli
        .split_once("fn append_demanded_standard_sources(")
        .expect("CLI 标准源码装配函数")
        .1
        .split_once("\nfn ")
        .expect("标准源码装配函数之后的辅助函数")
        .0;
    let mut cli_order = Vec::new();
    let mut lines = append_body.lines().map(str::trim);
    while let Some(line) = lines.next() {
        if line.starts_with("append_builtin_display(") {
            cli_order.push("koven/core/display.ko");
        } else if let Some((binding, rest)) = line
            .strip_prefix("let ")
            .and_then(|line| line.split_once(" = register("))
        {
            assert!(
                binding
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_')
            );
            let mut call = rest.to_owned();
            while !call.ends_with(")?;") {
                call.push_str(lines.next().expect("完整登记调用"));
            }
            let compact: String = call.split_whitespace().collect();
            let rest = compact
                .strip_prefix("sources,descriptors.len(),")
                .expect("登记调用前两个实参");
            let (name, _) = rest.split_once("_PATH,").expect("登记的常量名");
            let (_, path) = constants
                .iter()
                .find(|(n, _)| *n == name)
                .expect("登记的常量");
            cli_order.push(path);
        }
    }
    // CLI 在生产登记序列之后追加测试模式断言。生产隔离由 project_cli 的真实入口验证。
    const TEST_ASSERTIONS: &str = "koven/test/assert.ko";
    assert_eq!(cli_order.pop(), Some(TEST_ASSERTIONS));
    // 宿主次序取自实际装配出的单元，display 的位置也由此核对。
    let unit = host::standard::standard_unit("fun g() {}\n", "g.ko").expect("标准单元");
    let host_order: Vec<&str> = unit.standard_order.iter().map(String::as_str).collect();
    assert_eq!(host_order, cli_order);
    let host_paths: Vec<&str> = SOURCES.iter().map(|(path, _)| *path).collect();
    // assert.ko 只在 Test 模式装配；磁盘清单仍须完整包含它。display 由前端追加，prelude 不进入编译单元。
    let mut on_disk = Vec::new();
    collect(
        Path::new(&format!("{REPO}/crates/lang-std/koven")),
        "koven",
        &mut on_disk,
    );
    on_disk.sort();
    let mut expected: Vec<String> = host_paths.iter().map(|p| p.to_string()).collect();
    expected.extend([
        "koven/core/display.ko".into(),
        "koven/prelude.ko".into(),
        TEST_ASSERTIONS.into(),
    ]);
    expected.sort();
    assert_eq!(on_disk, expected);
}

fn collect(dir: &Path, prefix: &str, out: &mut Vec<String>) {
    for entry in fs::read_dir(dir).expect("标准库目录") {
        let path = entry.expect("目录项").path();
        let name = path.file_name().and_then(|n| n.to_str()).expect("文件名");
        let logical = format!("{prefix}/{name}");
        if path.is_dir() {
            collect(&path, &logical, out);
        } else if name.ends_with(".ko") {
            out.push(logical);
        }
    }
}

/// 首个拒绝的码与相对 `fun f` 的偏移。
fn judged(function: &str) -> Option<(&'static str, usize)> {
    judged_after(PRE, function)
}

/// 同 `judged`，前置声明由调用方给出。
fn judged_after(pre: &str, function: &str) -> Option<(&'static str, usize)> {
    let source = format!("{pre}{function}\n");
    let base = source.rfind("fun f").expect("测试函数");
    // 单文件分析在名称阶段失败：这些例子只有带标准源码才可对照。
    assert!(project(&source, "f").is_err(), "{function}");
    let projection = project_with_standard(&source, "case.ko", "f")
        .unwrap_or_else(|e| panic!("{function}: {e}"));
    assert!(projection.tracked > 0, "{function}");
    match projection.check() {
        Ok(()) => None,
        Err(Failure::Reject { code, span, .. }) => Some((code, span.start - base)),
        Err(other) => panic!("{function}: {other:?}"),
    }
}

#[test]
fn user_functions_that_reference_the_standard_library_are_judged() {
    for (function, expected) in [
        (
            "fun f(own h: R) { val p = Pair(h, 1); println(\"${p.second}\") }",
            None,
        ),
        // `Path` 的名称只由 path 源码的授权发布。
        (
            "fun f(own h: R) { val j = Path.join(\"a\", \"b\"); take(h) }",
            None,
        ),
        // L0131 "h" @43：移入 Pair 构造之后不可再用。
        (
            "fun f(own h: R) { val p = Pair(h, 1); take(h) }",
            Some(("MOVE_UNAVAILABLE", 43)),
        ),
    ] {
        assert_eq!(judged(function), expected, "{function}");
    }
}

#[test]
fn standard_source_functions_are_projected_in_their_own_unit() {
    // 文件内容即某份标准源码时，单元中不重复登记它；`buildString` 有被跟踪的 owned 局部，前端接受。
    let (path, text) = SOURCES
        .iter()
        .find(|(path, _)| *path == "koven/text/text.ko")
        .expect("text 标准源码");
    let projection = project_with_standard(text, "text.ko", "buildString")
        .unwrap_or_else(|e| panic!("{path}: {e}"));
    assert!(projection.tracked > 0);
    assert_eq!(projection.check(), Ok(()));
    // display 由前端追加，不在清单中；它的内容同样只作为单元里的那一份分析。
    let unit =
        host::standard::standard_unit(host::standard::DISPLAY, "display.ko").expect("display 单元");
    let names = unit.snapshot.names();
    assert!(names.diagnostics().is_empty(), "{:?}", names.diagnostics());
    assert_eq!(
        unit.snapshot
            .parsed_files()
            .iter()
            .filter(|parsed| parsed.source_id() == unit.user)
            .count(),
        1
    );
    assert_eq!(unit.snapshot.parsed_files().len(), SOURCES.len() + 1);
}

#[test]
fn thread_join_consumes_its_receiver() {
    // Guide 13：`join()` 是 own receiver，消费 handle 并交付 body 结果；其后再用 handle 前端报 L0131。
    const CONCURRENT: &str = "import koven.concurrent.*\n\
class R(val id: Int)\n\
fun take(own r: R) {}\n\
class Ht(val t: Thread<Int>)\n";
    for (function, expected) in [
        (
            "fun f(own h: R) { val t: Thread<Int> = thread(move { return 2 }); val c = t.join(); take(h) }",
            None,
        ),
        // L0131 第二个 "t" @92。
        (
            "fun f(own h: R) { val t: Thread<Int> = thread(move { return 2 }); val c = t.join(); val d = t.join() }",
            Some(("MOVE_UNAVAILABLE", 92)),
        ),
        // 字段 receiver 的 join 是分量移出（前端 L0132 @29 "t"）。
        (
            "fun f(own h: Ht) { val c = h.t.join() }",
            Some(("MOVE_COMPONENT", 29)),
        ),
    ] {
        assert_eq!(judged_after(CONCURRENT, function), expected, "{function}");
    }
}

#[test]
fn thread_transfer_checks_only_actual_captures_at_the_delivery_span() {
    const PREAMBLE: &str = "import koven.concurrent.*\nfun keep(own g: move () -> Unit) {}\n";
    let source = |body: &str| {
        format!("fun f() {{ val shared = Rc(\"shared\"); val tag = \"tag\"; {body} }}")
    };
    // 捕获的 Rc 只禁止跨线程交付。主区间覆盖整个实参，透明分组也在其中。
    for argument in [
        "move { println(shared.value); return }",
        "((move { println(tag); println(shared.value); return }))",
    ] {
        let f = source(&format!(
            "val t: Thread<Unit> = thread({argument}); t.join()"
        ));
        assert_eq!(
            judged_after(PREAMBLE, &f),
            Some(("NON_TRANSFERABLE", f.find(argument).unwrap()))
        );
    }
    // 后续无关的闭包体有自己的移动错误，不应掩盖前一个实参的交付错误。
    let siblings = source(
        "val t: Thread<Unit> = thread(move { println(shared.value); return }); t.join(); \
         val callback: move () -> Unit = move { val x = \"v\"; val y = x; println(x); return }",
    );
    assert_eq!(
        judged_after(PREAMBLE, &siblings),
        Some(("NON_TRANSFERABLE", siblings.find("move {").unwrap()))
    );
    for body in [
        "keep(move { println(shared.value); return })",
        "val t: Thread<Unit> = thread(move { println(tag); val r = Rc(\"local\"); println(r.value); return }); t.join()",
    ] {
        assert_eq!(judged_after(PREAMBLE, &source(body)), None, "{body}");
    }
}
