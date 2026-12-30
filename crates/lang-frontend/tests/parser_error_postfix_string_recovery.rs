//! 词法坏值后的后缀恢复必须整体消费字符串 owner（SPEC-1335 P1）。
//!
//! 恢复扫描从自己的起点开始配对 owner。前一步若只消费 `StringStart`，扫描便从字符串
//! 内部开始，遇到没有局部 owner 的 `StringEnd`，非法源码就会变成 parser 内部错误。

use lang_frontend::{
    lexer::lex,
    parser::{Expression, ForBinding, NameMarker, ParsedFile, Statement, parse_file},
    source::SourceMap,
};

/// 解析非法源码；内部错误直接使测试失败，并要求至少留下一个诊断。
fn parse_invalid(text: &str) -> (SourceMap, ParsedFile) {
    let mut sources = SourceMap::new();
    let id = sources.add_source("invalid.ko", text).unwrap();
    let lexed = lex(&sources, id).unwrap();
    let parsed = parse_file(&sources, &lexed)
        .unwrap_or_else(|error| panic!("internal parser error {error} for {text:?}"));
    assert!(
        !parsed.diagnostics().is_empty(),
        "missing diagnostic for {text:?}"
    );
    (sources, parsed)
}

fn codes(parsed: &ParsedFile) -> Vec<String> {
    parsed
        .diagnostics()
        .iter()
        .map(|diagnostic| diagnostic.code().to_string())
        .collect()
}

#[test]
fn poisoned_receiver_with_a_string_suffix_only_reports_the_lexical_error() {
    for text in [
        "fun main(): Unit {\n    println(#.\"x\")\n}\n",
        "fun main(): Unit {\n    println(“.\"x\")\n}\n",
        "fun main(): Unit {\n    f(\"a\", #.\"x\")\n}\n",
    ] {
        let (_, parsed) = parse_invalid(text);
        assert_eq!(codes(&parsed), ["L0001"], "{text:?}");
    }
}

#[test]
fn string_suffix_belongs_to_the_error_and_the_next_argument_survives() {
    let (sources, parsed) = parse_invalid("fun main(): Unit { f(#.\"a${g(\"b\")}c\", next) }\n");
    assert_eq!(codes(&parsed), ["L0001"]);
    let arguments = parsed
        .ast()
        .expressions()
        .iter()
        .find_map(|(_, node)| match node.payload() {
            Expression::Call { arguments, .. } => Some(arguments),
            _ => None,
        })
        .unwrap();
    let texts = arguments
        .iter()
        .map(|argument| sources.slice(argument.span).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(texts, ["#.\"a${g(\"b\")}c\"", "next"]);
}

#[test]
fn unterminated_interpolation_in_a_classifier_name_stops_before_eof() {
    for text in ["class \"${\n", "enum \"${ ", "interface \"${const \n"] {
        parse_invalid(text);
    }
}

#[test]
fn string_in_for_destructuring_is_one_rejected_binding() {
    let (sources, parsed) = parse_invalid("fun f(): Unit { for ((\"a${b}\", c) in xs) { c } }\n");
    assert_eq!(codes(&parsed), ["L0061"]);
    let names = parsed
        .ast()
        .statements()
        .iter()
        .find_map(|(_, node)| match node.payload() {
            Statement::For {
                binding: ForBinding::Destructuring { names, .. },
                ..
            } => Some(names),
            _ => None,
        })
        .unwrap();
    let [NameMarker::Error(string), NameMarker::Present(name)] = names.as_slice() else {
        panic!("expected a rejected and a present binding: {names:?}");
    };
    assert_eq!(sources.slice(*string), Ok("\"a${b}\""));
    assert_eq!(sources.slice(*name), Ok("c"));
}

/// 有界枚举同一类输入：坏值、后缀、字符串形态与所在位置的全部组合。
#[test]
fn every_poison_suffix_string_position_combination_returns_diagnostics() {
    const POISONS: &[&str] = &["#", "“", "async"];
    const SUFFIXES: &[&str] = &[".", "?.", "::", ".a."];
    // 空形态检查后缀直接面对外层 closer，尤其是插值结束标记。
    const STRINGS: &[&str] = &[
        "",
        "\"\"",
        "\"x\"",
        "\"${y}\"",
        "\"a${f(\"b${c}\")}d\"",
        "\"${#.\"z\"}\"",
        "\"bad\\q\"",
        "\"open",
        "\"open\\",
        "\"${y",
        "\"${\"open",
        "\"${\"open\n}\"",
        "\"${f(\"b${c",
    ];
    const POSITIONS: &[(&str, &str)] = &[
        ("", ""),
        ("f(", ")"),
        ("f(\"a\", ", ", b)"),
        ("f(k = ", ")"),
        ("xs[", "]"),
        ("xs[0, ", "]"),
        ("(", ")"),
        ("\"${", "}\""),
        ("\"p${f(", ")}q\""),
        ("{ ", " }"),
        ("when { ", " -> 1; else -> 2 }"),
        ("if (", ") 1 else 2"),
        ("for ((", ", b) in xs) { b }"),
        ("for ((a, ", ") in xs) { a }"),
    ];
    for poison in POISONS {
        for suffix in SUFFIXES {
            for string in STRINGS {
                for (before, after) in POSITIONS {
                    let value = format!("{before}{poison}{suffix}{string}{after}");
                    parse_invalid(&format!("fun main(): Unit {{\n    {value}\n}}\n"));
                    parse_invalid(&format!("val v = {value}\n"));
                }
            }
        }
    }
}
