//! SPEC-0967（Guide v0.86）：唯一候选调用中 lambda 结果补解类型实参的两段式推导。
use super::*;

/// 按源码检查单文件编译单元，返回类型产物、名称产物、源码 ID 与解析结果。
fn checked(
    text: &str,
) -> (
    SourceMap,
    CompilationUnitTypes,
    ValidatedCompilationUnitNames,
    SourceId,
    ParsedFile,
) {
    let mut sources = SourceMap::new();
    let (source, file) = parsed(&mut sources, "uses.ko", text);
    let inputs = [SourceUnitInput::new("root", "p/uses.ko", source, &file)];
    let (name_environment, type_environment) = standard_environments();
    let names = validated_names(&sources, &inputs, &name_environment);
    let types = check_compilation_unit_types(&sources, &inputs, &names, &type_environment)
        .expect("lambda result inference stays inside the type product");
    (sources, types, names, source, file)
}

const DECLARATIONS: &str = "package p\n\
     value class Box<T>(val item: T)\n\
     fun <T, R> mp(items: List<T>, transform: (T) -> R): Box<R>\n\
     fun <A, R> fold(items: List<A>, own initial: R, step: (R, A) -> R): R\n\
     fun <T, R, S> chain(own input: T, first: (T) -> R, second: (R) -> S): S\n\
     fun <T, R> via(own input: T, body: (T) -> R): R\n\
     fun <R> pick(own input: Int, body: (Int) -> R): R\n\
     fun <R> pick(own input: Int, other: Int, body: (Int) -> R): R\n\
     fun <R> amb(own input: Int, body: (Int) -> R): R\n\
     fun <R> amb(own input: String, body: (String) -> R): R\n";

/// 第二段：参数类型已由 receiver/非 lambda 实参确定后，lambda 结果补出剩余类型参数；
/// 后一个 lambda 使用前一个补出的解；`return value` 与尾值按 join 定型；
/// 映射或非 lambda 实参过滤后恰剩一个候选也适用。
#[test]
fn lambda_results_complete_the_unique_candidate_instance() {
    let text = format!(
        "{DECLARATIONS}\
         fun use(items: List<Int>): Unit {{\n\
             val doubled = mp(items, {{ it * 2 }})\n\
             val labels = mp(items) {{ n -> \"x\" }}\n\
             val total = fold(items, 0, {{ acc, x -> acc + x }})\n\
             val chained = chain(1, {{ a -> \"s\" }}, {{ s -> true }})\n\
             val returned = via(1) {{ x -> if (x > 0) {{ return 5L }}\n 6L }}\n\
             val mapped = pick(1) {{ x -> \"m\" }}\n\
             val filtered = amb(\"k\") {{ s -> 2L }}\n\
         }}"
    );
    let (sources, types, names, source, file) = checked(&text);
    assert!(types.diagnostics().is_empty(), "{:?}", types.diagnostics());
    assert!(types.clone().validate().is_ok());
    let unit = source_unit(&names, source);
    let arguments = |call: &str| {
        let expression = expression_with_text(&sources, &file, call);
        types
            .call(UnitExpressionId::new(unit, expression))
            .expect("lambda result call descriptor")
            .instance()
            .type_arguments()
            .iter()
            .map(|&ty| types.types().get(ty).cloned())
            .collect::<Vec<_>>()
    };
    let builtin = |builtin| Some(UnitTypeKind::Builtin(builtin));
    assert_eq!(
        arguments("mp(items, { it * 2 })"),
        [builtin(BuiltinType::Int), builtin(BuiltinType::Int)]
    );
    assert_eq!(
        arguments("mp(items) { n -> \"x\" }"),
        [builtin(BuiltinType::Int), builtin(BuiltinType::String)]
    );
    assert_eq!(
        arguments("fold(items, 0, { acc, x -> acc + x })"),
        [builtin(BuiltinType::Int), builtin(BuiltinType::Int)]
    );
    assert_eq!(
        arguments("chain(1, { a -> \"s\" }, { s -> true })"),
        [
            builtin(BuiltinType::Int),
            builtin(BuiltinType::String),
            builtin(BuiltinType::Boolean)
        ]
    );
    assert_eq!(
        arguments("via(1) { x -> if (x > 0) { return 5L }\n 6L }"),
        [builtin(BuiltinType::Int), builtin(BuiltinType::Long)]
    );
    assert_eq!(
        arguments("pick(1) { x -> \"m\" }"),
        [builtin(BuiltinType::String)]
    );
    assert_eq!(
        arguments("amb(\"k\") { s -> 2L }"),
        [builtin(BuiltinType::Long)]
    );
}

/// 参数类型含未解变量、结果为 `Nothing`、多个候选同时适用时都不补解；
/// 已由前项确定的返回类型按普通 expected 检查；不从赋值的 expected 类型反推。
#[test]
fn lambda_results_do_not_guess_parameters_or_select_overloads() {
    let text = format!(
        "{DECLARATIONS}\
         fun <T, R> blind(transform: (T) -> R): R\n\
         fun <R> both(first: (Int) -> R, second: (Int) -> R): R\n\
         fun <R> stop(body: (Int) -> R): R\n\
         fun <R> twin(own input: Int, body: (Int) -> R): R\n\
         fun <R> twin(own input: Int, body: (Long) -> R): R\n\
         fun use(items: List<Int>): Unit {{\n\
             val unknown = blind {{ x -> 1 }}\n\
             val second = both({{ n -> 1 }}, {{ n -> \"s\" }})\n\
             val nothing = stop {{ n -> error(\"x\") }}\n\
             val widened: Box<Long> = mp(items) {{ it }}\n\
             val ambiguous = twin(1) {{ n -> n }}\n\
         }}"
    );
    let (sources, types, _, _, _) = checked(&text);
    let found = types
        .body_diagnostics()
        .iter()
        .map(|diagnostic| {
            (
                diagnostic.code().to_string(),
                sources
                    .slice(diagnostic.primary_span())
                    .expect("diagnostic span")
                    .to_owned(),
            )
        })
        .collect::<Vec<_>>();
    let codes = found
        .iter()
        .map(|(code, _)| code.as_str())
        .collect::<Vec<_>>();
    assert!(
        found
            .iter()
            .any(|(code, span)| code == "L0140" && span == "blind"),
        "{found:?}"
    );
    assert!(
        found
            .iter()
            .any(|(code, span)| code == "L0084" && span == "\"s\""),
        "{found:?}"
    );
    assert!(
        found
            .iter()
            .any(|(code, span)| code == "L0140" && span.contains("error")),
        "{found:?}"
    );
    assert!(
        codes.iter().filter(|&&code| code == "L0084").count() >= 2,
        "widened assignment is checked after inference: {found:?}"
    );
    assert!(
        found
            .iter()
            .any(|(code, span)| (code == "L0123" || code == "L0124") && span == "twin"),
        "{found:?}"
    );
}
