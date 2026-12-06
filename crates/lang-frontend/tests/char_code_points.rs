//! SPEC-0883：Char 码点的两种专用拼写（Guide 04 v0.60）。
//! `c.code` 与 `Char(code)` 复用 CheckedConvert 身份，`code.toCharOrNull()` 复用 ConvertOrNull；
//! 成员调用 `c.toInt()`、`code.toChar()` 与安全访问不获得转换。
use lang_frontend::{
    lexer::lex,
    name_resolution::{SourceUnitInput, index_compilation_unit, resolve_compilation_unit_names},
    parser::parse_file,
    source::SourceMap,
    type_checking::{
        IntegerOperationKind, UnitTypeKind, check_compilation_unit_types,
        complete_compilation_unit_types, standard_environments,
    },
};

/// 一次检查的稳定观察：raw 诊断 `(code, 片段)`、能否完成定型，以及全部转换事实的
/// `(kind, receiver, result, 根片段, receiver 片段)`。
struct Checked {
    diagnostics: Vec<(String, String)>,
    complete: bool,
    operations: Vec<(IntegerOperationKind, String, String, String, String)>,
}

fn check(text: &str) -> Checked {
    let mut sources = SourceMap::new();
    let source = sources.add_source("char.ko", text).expect("source");
    let lexed = lex(&sources, source).expect("lex");
    let file = parse_file(&sources, &lexed).expect("parse");
    assert!(file.diagnostics().is_empty(), "{:?}", file.diagnostics());
    let (environment, types) = standard_environments();
    let inputs = [SourceUnitInput::memory_document(source, &file)];
    let index = index_compilation_unit(&sources, &inputs).expect("index");
    let names = resolve_compilation_unit_names(&sources, &inputs, &index, &environment)
        .expect("names")
        .validate()
        .expect("valid names");
    let unit = names.names().index().source_units()[0].id();
    let typed = check_compilation_unit_types(&sources, &inputs, &names, &types).expect("types");
    let name = |ty| match typed.types().get(ty) {
        Some(UnitTypeKind::Builtin(builtin)) => format!("{builtin:?}"),
        Some(UnitTypeKind::Nullable(inner)) => match typed.types().get(*inner) {
            Some(UnitTypeKind::Builtin(builtin)) => format!("{builtin:?}?"),
            other => format!("{other:?}?"),
        },
        other => format!("{other:?}"),
    };
    let slice = |id: lang_frontend::type_checking::UnitExpressionId| {
        let span = file
            .ast()
            .expressions()
            .get(id.expression())
            .unwrap()
            .span();
        sources.slice(span).unwrap().to_owned()
    };
    let operations = typed
        .integer_operations()
        .iter()
        .filter(|op| op.expression().source_unit() == unit)
        .map(|op| {
            (
                op.kind(),
                name(op.receiver_type()),
                name(op.result_type()),
                slice(op.expression()),
                slice(op.receiver()),
            )
        })
        .collect();
    Checked {
        diagnostics: typed
            .diagnostics()
            .iter()
            .map(|d| {
                (
                    d.code().to_string(),
                    sources.slice(d.primary_span()).unwrap().to_owned(),
                )
            })
            .collect(),
        complete: complete_compilation_unit_types(&sources, &inputs, &names, &types, &typed)
            .is_ok(),
        operations,
    }
}

fn op(
    kind: IntegerOperationKind,
    receiver: &str,
    result: &str,
    root: &str,
    operand: &str,
) -> (IntegerOperationKind, String, String, String, String) {
    (
        kind,
        receiver.into(),
        result.into(),
        root.into(),
        operand.into(),
    )
}

#[test]
fn code_point_spellings_publish_conversion_identities() {
    let checked = check(
        "fun f(c: Char, n: Int): Unit {\n    val a: Int = c.code\n    val b: Char = Char(n)\n    val d: Char? = n.toCharOrNull()\n}\n",
    );
    assert!(checked.diagnostics.is_empty(), "{:?}", checked.diagnostics);
    assert!(checked.complete);
    use IntegerOperationKind::{CheckedConvert, ConvertOrNull};
    assert_eq!(
        checked.operations,
        vec![
            op(CheckedConvert, "Char", "Int", "c.code", "c"),
            op(CheckedConvert, "Int", "Char", "Char(n)", "n"),
            op(ConvertOrNull, "Int", "Char?", "n.toCharOrNull()", "n"),
        ]
    );
    // 结果类型是 Int/Char，因此 `c.code + 1` 走普通整数算术。
    let arithmetic = check("fun g(c: Char): Int = c.code + 1\n");
    assert!(arithmetic.diagnostics.is_empty() && arithmetic.complete);
}

/// Guide 04 只开放上述三种拼写：Kotlin 已弃用的 `toInt()`/`toChar()`、非 Int 的 OrNull、
/// 错误实参与类型实参都不发布转换。
#[test]
fn code_point_surface_rejects_spellings_outside_the_guide_table() {
    for (text, code, fragment) in [
        ("fun f(c: Char): Int = c.toInt()", "L0080", "toInt"),
        ("fun f(n: Int): Char = n.toChar()", "L0080", "toChar"),
        (
            "fun f(n: Long): Char? = n.toCharOrNull()",
            "L0080",
            "toCharOrNull",
        ),
        (
            "fun f(c: Char): Int? = c.toIntOrNull()",
            "L0080",
            "toIntOrNull",
        ),
        ("fun f(n: Long): Char = Char(n)", "L0084", "n"),
        ("fun f(s: String): Char = Char(s)", "L0084", "s"),
        ("const val X = Char(65)", "L0156", "Char(65)"),
        ("const val X = 'A'.code", "L0156", "'A'.code"),
    ] {
        let checked = check(text);
        assert_eq!(
            checked.diagnostics.first(),
            Some(&(code.to_owned(), fragment.to_owned())),
            "{text}: {:?}",
            checked.diagnostics
        );
        assert!(!checked.complete, "{text}");
        assert!(checked.operations.is_empty(), "{text}");
    }
    let constructed = check("fun f(n: Int): Char = Char(n, n)");
    assert_eq!(
        constructed.diagnostics[0].0, "L0143",
        "{:?}",
        constructed.diagnostics
    );
    assert!(constructed.operations.is_empty());
}
