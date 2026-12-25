//! SPEC-1332：只经 `receiver.name` 使用的扩展 import 不是未使用 import。
use super::*;
use lang_frontend::{
    lexer::lex,
    name_resolution::{SourceUnitInput, index_compilation_unit, resolve_compilation_unit_names},
    parser::parse_file,
    type_checking::standard_environments,
};

fn unused(consumer_text: &str) -> Vec<usize> {
    let mut sources = SourceMap::new();
    let provider = sources
        .add_source(
            "lib.ko",
            "package lib\nborrow fun String.trim(): String = this.clone()\n\
             borrow fun String.idle(): Int = 1\nfun plain(): Int = 1",
        )
        .unwrap();
    let consumer = sources.add_source("app.ko", consumer_text).unwrap();
    let parsed =
        [provider, consumer].map(|id| parse_file(&sources, &lex(&sources, id).unwrap()).unwrap());
    let inputs = [
        SourceUnitInput::new("root", "lib/api.ko", provider, &parsed[0]),
        SourceUnitInput::new("root", "app/use.ko", consumer, &parsed[1]),
    ];
    let index = index_compilation_unit(&sources, &inputs).unwrap();
    let names =
        resolve_compilation_unit_names(&sources, &inputs, &index, &standard_environments().0)
            .unwrap();
    let unit = names
        .index()
        .source_units()
        .iter()
        .find(|unit| unit.source_id() == consumer)
        .unwrap()
        .id();
    collect_unused_import_indices(&names, &parsed[1], &sources, unit, consumer, consumer_text)
        .into_iter()
        .collect()
}

#[test]
fn extension_member_uses_keep_their_exact_import() {
    let header = "package app\nimport lib.trim\nimport lib.trim as strip\nimport lib.idle\n";
    for (body, expected) in [
        ("fun f(a: String): String = a.trim()", vec![1, 2]),
        ("fun f(a: String): Unit { val b = a?.strip() }", vec![0, 2]),
        // 同名 local 不让 import 变成未使用。
        (
            "fun f(a: String): Unit { val trim = 1; val b = a.trim(); val idle = 2; val c = idle }",
            vec![1, 2],
        ),
        ("fun f(a: String): Unit {}", vec![0, 1, 2]),
    ] {
        assert_eq!(unused(&format!("{header}{body}")), expected, "{body}");
    }
    // 非扩展顶层函数不能经 receiver 使用。
    assert_eq!(
        unused("package app\nimport lib.plain\nfun f(a: String): Unit { val b = a.plain() }"),
        [0]
    );
}
