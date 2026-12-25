//! SPEC-1331：`else` 后紧跟 `->` 时归外层 `when`，不被前面的 `if` 取走（Guide 06）。

#[path = "support/parser_test_assertions.rs"]
mod parser_test_assertions;

use lang_frontend::{
    ast::{ExpressionId, StatementId},
    formatting::format_source,
    parser::{Expression, ParsedFile, Statement},
    source::SourceMap,
};
use parser_test_assertions::parse_file_twice;

/// 把函数体内的归属结构投影成文本，只保留 `if`/`when` 的分支关系与叶子源码。
struct Shape<'a> {
    sources: &'a SourceMap,
    parsed: &'a ParsedFile,
}

impl Shape<'_> {
    fn expression(&self, id: ExpressionId) -> String {
        let node = self.parsed.ast().expressions().get(id).unwrap();
        match node.payload() {
            Expression::If {
                then_branch,
                else_span,
                else_branch,
                ..
            } => {
                assert_eq!(else_span.is_some(), else_branch.is_some());
                let otherwise = else_branch.map_or("-".to_owned(), |branch| self.statement(branch));
                format!("if({}|{otherwise})", self.statement(*then_branch))
            }
            Expression::When { entries, .. } => {
                let entries: Vec<_> = entries
                    .iter()
                    .map(|entry| {
                        assert_eq!(entry.else_span.is_some(), entry.conditions.is_empty());
                        let head = if entry.else_span.is_some() {
                            "else"
                        } else {
                            "arm"
                        };
                        format!("{head}:{}", self.statement(entry.body))
                    })
                    .collect();
                format!("when[{}]", entries.join(","))
            }
            Expression::Return {
                value: Some(value), ..
            } => format!("return {}", self.expression(*value)),
            _ => self.sources.slice(node.span()).unwrap().to_owned(),
        }
    }

    fn statement(&self, id: StatementId) -> String {
        let node = self.parsed.ast().statements().get(id).unwrap();
        match node.payload() {
            Statement::Expression { expression } => self.expression(*expression),
            Statement::ControlBody { elements } | Statement::Block { elements } => {
                let elements: Vec<_> = elements.iter().map(|&id| self.statement(id)).collect();
                format!("{{{}}}", elements.join(";"))
            }
            Statement::Error => "error".to_owned(),
            _ => self.sources.slice(node.span()).unwrap().to_owned(),
        }
    }
}

fn wrap(body: &str) -> String {
    format!("fun probe(): Unit {{\n{body}\n}}\n")
}

/// 返回函数体的归属结构与诊断码；重复解析的确定性由共享 helper 断言。
fn shape(source: &str) -> (String, Vec<String>) {
    let mut sources = SourceMap::new();
    let id = sources.add_source("when_else.ko", source).unwrap();
    let parsed = parse_file_twice(&sources, id, source);
    let codes = parsed
        .diagnostics()
        .iter()
        .map(|diagnostic| diagnostic.code().to_string())
        .collect();
    let (root, _) = parsed
        .ast()
        .statements()
        .iter()
        .filter(|(_, node)| matches!(node.payload(), Statement::Block { .. }))
        .max_by_key(|(_, node)| node.span().len())
        .expect("function body");
    let shape = Shape {
        sources: &sources,
        parsed: &parsed,
    };
    (shape.statement(root), codes)
}

fn assert_codes(body: &str, expected: &[&str]) -> String {
    let (shape, codes) = shape(&wrap(body));
    assert_eq!(codes, expected, "{body:?}\n{shape}");
    shape
}

/// 合法源码：归属符合预期，且格式化后重新解析归属不变、再次格式化不再变化。
fn assert_ownership(body: &str, expected: &str) {
    assert_eq!(
        assert_codes(body, &[]),
        format!("{{{expected}}}"),
        "{body:?}"
    );
    let format = |text: &str| {
        let mut sources = SourceMap::new();
        let id = sources.add_source("format.ko", text).unwrap();
        format_source(&sources, id).unwrap()
    };
    let formatted = format(&wrap(body));
    assert_eq!(
        shape(&formatted),
        (format!("{{{expected}}}"), Vec::new()),
        "{formatted}"
    );
    assert_eq!(format(&formatted), formatted, "{body:?}");
}

#[test]
fn else_arrow_after_an_if_without_else_belongs_to_the_when() {
    let expected = "when[arm:if(x()|-),else:y()]";
    for gap in [
        "\n",
        "\r\n",
        "\n\n\n",
        "; ",
        ";\n",
        " // 注释\n",
        "\n// else ->\n",
        "\n/* a\n b */ ",
        " /* a\n b */ ",
    ] {
        assert_ownership(
            &format!("when {{ a -> if (c) x(){gap}else -> y() }}"),
            expected,
        );
        assert_ownership(
            &format!("when (a) {{ 1 -> if (c) x(){gap}else -> y() }}"),
            expected,
        );
    }
    // `else` 与 `->` 之间也允许换行、空行与注释。
    for gap in ["\n", "\r\n\r\n", " /* 注释 */ ", " // 注释\n"] {
        assert_ownership(
            &format!("when {{ a -> if (c) x()\nelse{gap}-> y() }}"),
            expected,
        );
    }
}

#[test]
fn nested_ifs_keep_their_own_else_and_release_the_arrow_one() {
    for (arm, expected) in [
        ("if (c) x() else z()", "if(x()|z())"),
        ("if (c) x()\nelse z()", "if(x()|z())"),
        ("if (c) x()\nelse { z() }", "if(x()|{z()})"),
        ("if (c) { x() }", "if({x()}|-)"),
        ("if (c) if (d) x()", "if(if(x()|-)|-)"),
        ("if (c) if (d) x() else z()", "if(if(x()|z())|-)"),
        ("if (c) x() else if (d) z()", "if(x()|if(z()|-))"),
        (
            "if (c) x()\nelse if (d) z()\nelse w()",
            "if(x()|if(z()|w()))",
        ),
        ("if (c) return", "if(return|-)"),
        ("if (c) v = 1", "if(v = 1|-)"),
        ("if (c) f {it}", "if(f {it}|-)"),
        ("{ if (c) x() }", "{if(x()|-)}"),
    ] {
        assert_ownership(
            &format!("when {{ a -> {arm}\nelse -> y() }}"),
            &format!("when[arm:{expected},else:y()]"),
        );
    }
}

#[test]
fn nested_whens_each_take_the_else_at_their_own_level() {
    assert_ownership(
        "when { a -> when { b -> if (c) x()\nelse -> y() }\nelse -> z() }",
        "when[arm:when[arm:if(x()|-),else:y()],else:z()]",
    );
    assert_ownership(
        "when { a -> if (c) when { b -> if (d) x()\nelse -> y() }\nelse -> z() }",
        "when[arm:if(when[arm:if(x()|-),else:y()]|-),else:z()]",
    );
    // 内层 `when` 没有 `else` 时，花括号外的 `else ->` 归外层。
    assert_ownership(
        "when { a -> if (c) when { b -> if (d) x() }\nelse -> z() }",
        "when[arm:if(when[arm:if(x()|-)]|-),else:z()]",
    );
    // `when` 作为 `if` 的分支体时，普通 `else` 仍归该 `if`。
    assert_ownership(
        "if (c) when { b -> if (d) x()\nelse -> y() } else z()",
        "if(when[arm:if(x()|-),else:y()]|z())",
    );
}

#[test]
fn value_position_if_still_requires_its_own_else() {
    for body in [
        "val v = when { a -> if (c) 1\nelse -> 2 }",
        "when { a -> return if (c) 1\nelse -> 2 }",
        "when { a -> v = if (c) 1\nelse -> 2 }",
        "when { a -> f(if (c) 1)\nelse -> 2 }",
    ] {
        assert_codes(body, &["L0057"]);
    }
    assert_eq!(
        assert_codes("when { a -> return if (c) 1\nelse -> 2 }", &["L0057"]),
        "{when[arm:return if(1|-),else:2]}"
    );
}

#[test]
fn else_arrow_outside_a_when_entry_keeps_reporting_a_syntax_error() {
    // 不在 entry 层级时没有可接收它的 `when`，沿用原来的缺分支体诊断。
    for body in [
        "if (c) x() else -> y()",
        "if (c) x()\nelse -> y()",
        "when { a -> { if (c) x()\nelse -> y() } }",
    ] {
        let (_, codes) = shape(&wrap(body));
        assert!(
            codes.iter().any(|code| code == "L0056"),
            "{body:?}: {codes:?}"
        );
    }
    for body in ["else -> y()", "when { a -> f(if (c) x()\nelse -> y()) }"] {
        let (_, codes) = shape(&wrap(body));
        assert!(!codes.is_empty(), "{body:?}");
    }
}

#[test]
fn malformed_arms_recover_at_the_released_else() {
    // 归属改变不放宽 entry 分隔规则。
    assert_eq!(
        assert_codes("when { a -> if (c) x() else -> y() }", &["L0065"]),
        "{when[arm:if(x()|-),else:y()]}"
    );
    assert_eq!(
        assert_codes("when { a -> if (c)\nelse -> y() }", &["L0056"]),
        "{when[arm:if(error|-),else:y()]}"
    );
    assert_eq!(
        assert_codes("when { a -> if (c) x() else\nelse -> y() }", &["L0056"]),
        "{when[arm:if(x()|error),else:y()]}"
    );
}
