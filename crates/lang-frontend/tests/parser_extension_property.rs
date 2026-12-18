//! 扩展属性（Guide v0.94）Phase 1 解析与格式化回归矩阵。
use lang_frontend::{
    formatting::format_source,
    lexer::lex,
    parser::{Item, parse_file},
    source::SourceMap,
};

fn parse_codes(source_text: &str) -> (lang_frontend::parser::ParsedFile, Vec<String>) {
    let mut sources = SourceMap::new();
    let id = sources.add_source("ext_prop.ko", source_text).unwrap();
    let lexed = lex(&sources, id).unwrap();
    let parsed = parse_file(&sources, &lexed).unwrap();
    let codes = parsed
        .diagnostics()
        .iter()
        .map(|d| d.code().to_string())
        .collect();
    (parsed, codes)
}

#[test]
fn valid_extension_properties_parse_with_is_property_true() {
    let source = r#"package koven.ext
val Int.absoluteValue: Int get() = if (this < 0) -this else this
public val Long.seconds: Long get() = this
internal val Double.sign: Double get() = this
private val <T> List<T>.count: Int get() = this.size
val <K : Hashable, V> Map<K, V>.entryCount: Int get() = this.size
val Int.multiline: Int
    get() = this + 1
"#;
    let (parsed, codes) = parse_codes(source);
    assert!(codes.is_empty(), "unexpected diagnostics: {codes:?}");
    let decls: Vec<_> = parsed
        .ast()
        .items()
        .iter()
        .filter_map(|(_, node)| match node.payload() {
            Item::Function {
                extension_receiver,
                parameters,
                ..
            } => Some((extension_receiver, parameters)),
            _ => None,
        })
        .collect();
    assert_eq!(decls.len(), 6);
    for (extension_receiver, parameters) in decls {
        let ext = extension_receiver
            .as_ref()
            .expect("extension property must lower into extension_receiver");
        assert!(
            ext.is_property,
            "extension property must set is_property=true"
        );
        assert!(parameters.is_empty());
    }
}

#[test]
fn extension_property_rejects_block_getter_and_receiver_modes() {
    // 块体 getter 报 L0020
    let (_, block_codes) = parse_codes("package p\nval Int.x: Int get() { return this }\n");
    assert!(
        block_codes.contains(&"L0020".to_owned()),
        "block getter must report L0020: {block_codes:?}"
    );

    // 显式 receiver mode（borrow/own/inout）报 L0076
    for kw in ["borrow", "own", "inout"] {
        let (_, mode_codes) =
            parse_codes(&format!("package p\n{kw} val Int.x: Int get() = this\n"));
        assert!(
            mode_codes.contains(&"L0076".to_owned()),
            "{kw} val must report L0076: {mode_codes:?}"
        );
    }

    // 缺少显式返回类型注释必须报错
    let (_, missing_ty) = parse_codes("package p\nval Int.x get() = this\n");
    assert!(!missing_ty.is_empty(), "missing return type must fail");

    // 分号阻断 get()，不得解析为扩展属性
    let (_, semi_codes) = parse_codes("package p\nval Int.x: Int; get() = this\n");
    assert!(!semi_codes.is_empty(), "semicolon before get() must fail");

    // var 不支持扩展属性
    let (_, var_codes) = parse_codes("package p\nvar Int.x: Int get() = this\n");
    assert!(!var_codes.is_empty(), "var extension property must fail");
}

#[test]
fn non_top_level_and_baseline_val_forms_do_not_misparse_as_extension_property() {
    // 普通顶层 val 不受影响
    let (ordinary, codes) = parse_codes("package p\nval answer: Int = 42\n");
    assert!(codes.is_empty(), "{codes:?}");
    assert!(
        ordinary
            .ast()
            .items()
            .iter()
            .all(|(_, node)| !matches!(node.payload(), Item::Function { .. }))
    );

    // class / block 内不触发扩展属性语法，仍报告语法错误
    let (_, in_class) = parse_codes("package p\nclass C {\n    val Int.x: Int get() = this\n}\n");
    assert!(!in_class.is_empty());
    let (_, in_block) =
        parse_codes("package p\nfun f(): Unit {\n    val Int.x: Int get() = this\n}\n");
    assert!(!in_block.is_empty());

    // 历史错例基线仍保持报错而非静默通过
    let (_, lt_codes) = parse_codes("package p\nval x < 3\n");
    assert!(!lt_codes.is_empty());
    let (_, nullable_codes) = parse_codes("package p\nval Int?.x: Int get() = 1\n");
    assert!(!nullable_codes.is_empty());
}

#[test]
fn formatter_is_idempotent_on_extension_properties() {
    let source = "package koven.ext\n\nval Int.absoluteValue: Int get() = if (this < 0) -this else this\n\nval <T> List<T>.count: Int get() = this.size\n";
    let mut sources = SourceMap::new();
    let id = sources.add_source("fmt.ko", source).unwrap();
    let first = format_source(&sources, id).expect("first format succeeds");
    let id2 = sources.add_source("fmt2.ko", &first).unwrap();
    let second = format_source(&sources, id2).expect("second format succeeds");
    assert_eq!(first, second, "formatter must be idempotent");
    let (_, codes) = parse_codes(&first);
    assert!(
        codes.is_empty(),
        "formatted output must still parse cleanly: {codes:?}"
    );
}
