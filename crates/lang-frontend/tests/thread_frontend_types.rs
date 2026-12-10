//! SPEC-0915：`koven.concurrent` 导出的 `Thread<T>` 的名称来源与资源归类。

use lang_frontend::{
    lexer::lex,
    name_resolution::{SourceUnitInput, index_compilation_unit, resolve_compilation_unit_names},
    parser::{ParsedFile, parse_file},
    source::SourceMap,
    type_checking::{CompilationUnitTypes, check_compilation_unit_types, standard_environments},
};

const CONCURRENT: &str = include_str!("../../lang-std/koven/concurrent/concurrent.ko");

const HOLDER: &str = "import koven.concurrent.*\n\
class Holder(val worker: Thread<Int>)\n\
fun main(): Unit {\n    val worker = thread(move { 1 })\n}\n";

fn parse(sources: &mut SourceMap, path: &str, text: &str) -> ParsedFile {
    let source = sources.add_source(path, text).expect("source");
    let lexed = lex(sources, source).expect("lex");
    let file = parse_file(sources, &lexed).expect("parse");
    assert!(file.diagnostics().is_empty(), "{:?}", file.diagnostics());
    file
}

/// 用户源与 concurrent 标准源组成一个 unit；`authorize` 决定宿主是否授权后者。
/// 诊断返回为 `code` 与（主 span 位于用户源时的）源码片段，以区分标准源自身的诊断。
fn unit(
    user: &str,
    authorize: bool,
) -> (Vec<(String, Option<String>)>, Option<CompilationUnitTypes>) {
    let mut sources = SourceMap::new();
    let parsed = [
        parse(&mut sources, "main.ko", user),
        parse(&mut sources, "koven/concurrent/concurrent.ko", CONCURRENT),
    ];
    let (mut names, mut types) = standard_environments();
    if authorize {
        let concurrent = parsed[1].source_id();
        names
            .authorize_concurrent_source(&sources, concurrent)
            .expect("names authorization");
        types
            .authorize_concurrent_source(&sources, concurrent)
            .expect("types authorization");
    }
    let inputs = [
        SourceUnitInput::new("root", "main.ko", parsed[0].source_id(), &parsed[0]),
        SourceUnitInput::new(
            "std",
            "koven/concurrent/concurrent.ko",
            parsed[1].source_id(),
            &parsed[1],
        ),
    ];
    let index = index_compilation_unit(&sources, &inputs).expect("index");
    let resolved =
        resolve_compilation_unit_names(&sources, &inputs, &index, &names).expect("names");
    let user = parsed[0].source_id();
    let describe = |diagnostic: &lang_frontend::diagnostic::Diagnostic| {
        let span = diagnostic.primary_span();
        let text =
            (span.source_id() == user).then(|| sources.slice(span).expect("span text").to_owned());
        (diagnostic.code().to_string(), text)
    };
    let codes = resolved
        .diagnostics()
        .iter()
        .map(describe)
        .collect::<Vec<_>>();
    if !codes.is_empty() {
        return (codes, None);
    }
    let names = resolved.validate().expect("valid names");
    let typed = check_compilation_unit_types(&sources, &inputs, &names, &types).expect("types");
    let codes = typed.diagnostics().iter().map(describe).collect();
    (codes, Some(typed))
}

/// 隐式 join 有可观察的阻塞效果：`Thread<T>` 与含它的 class 都是资源类型，按词法作用域析构。
#[test]
fn thread_and_its_holders_are_resource_types() {
    let (codes, typed) = unit(HOLDER, true);
    assert!(codes.is_empty(), "{codes:?}");
    let typed = typed.expect("typed unit");
    let holder = typed
        .signatures()
        .declarations()
        .iter()
        .find_map(|declaration| declaration.nominal().map(|nominal| (declaration, nominal)))
        .expect("Holder declaration");
    let field = holder.1.fields()[0].ty();
    assert_eq!(typed.is_resource_type(field), Some(true));
    assert_eq!(typed.is_resource_type(holder.0.ty()), Some(true));
}

/// 导出绑定宿主授权的实际源：同名 package 未获授权时，用户源里的 `Thread` 本身不可解析
/// （只看标准源中原语的 L0080 不够——那即便 `Thread` 泄漏也照样出现）。
#[test]
fn unauthorized_concurrent_package_exports_nothing() {
    let (codes, _) = unit(HOLDER, false);
    let unresolved_thread = ("L0080".to_owned(), Some("Thread".to_owned()));
    assert!(codes.contains(&unresolved_thread), "{codes:?}");
}
