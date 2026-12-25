//! Text extensions require host authority and preserve ordinary owned results.
use lang_frontend::{
    lexer::lex,
    name_resolution::{SourceUnitInput, index_compilation_unit, resolve_compilation_unit_names},
    parser::parse_file,
    source::{SourceId, SourceMap},
    type_checking::{
        CallableResultSource, CompilationUnitTypes, check_compilation_unit_types,
        standard_environments,
    },
};

fn checked(text: &str, authorized: bool) -> (SourceId, CompilationUnitTypes, CompilationUnitTypes) {
    let mut sources = SourceMap::new();
    let source = sources
        .add_source(
            "koven-std/koven/text/text.ko",
            format!("package koven.text\n{text}"),
        )
        .unwrap();
    let parsed = parse_file(&sources, &lex(&sources, source).unwrap()).unwrap();
    assert!(
        parsed.diagnostics().is_empty(),
        "{:?}",
        parsed.diagnostics()
    );
    let (environment, mut types) = standard_environments();
    if authorized {
        types.authorize_text_source(&sources, source).unwrap();
    }
    // Keep the exact source, parse and host authority; only the source-unit mode differs.
    let [memory, rooted] = [
        SourceUnitInput::memory_document(source, &parsed),
        SourceUnitInput::new("koven-std", "koven/text/text.ko", source, &parsed),
    ]
    .map(|input| {
        let inputs = [input];
        let index = index_compilation_unit(&sources, &inputs).unwrap();
        let names =
            resolve_compilation_unit_names(&sources, &inputs, &index, &environment).unwrap();
        assert!(names.diagnostics().is_empty(), "{:?}", names.diagnostics());
        let names = names.validate().unwrap();
        check_compilation_unit_types(&sources, &inputs, &names, &types).unwrap()
    });
    (source, memory, rooted)
}

#[test]
fn text_authority_belongs_to_the_exact_source_map_and_does_not_grant_range_access() {
    let mut sources = SourceMap::new();
    let trusted = sources.add_source("trusted.ko", "").unwrap();
    let forged = sources
        .add_source("koven-std/koven/text/text.ko", "")
        .unwrap();
    let mut foreign = SourceMap::new();
    let other = foreign.add_source("trusted.ko", "").unwrap();
    let (_, mut types) = standard_environments();
    assert!(types.authorize_text_source(&sources, other).is_err());
    types.authorize_text_source(&sources, trusted).unwrap();
    types.authorize_text_source(&sources, trusted).unwrap();
    assert!(types.is_authorized_text_source(trusted));
    assert!(!types.is_authorized_text_source(forged));
    assert!(!types.is_authorized_text_source(other));
    assert!(!types.is_authorized_range_source(trusted));
    assert!(!types.is_authorized_range_extension_source(trusted));
}

#[test]
fn trusted_text_receiver_uses_the_canonical_callable_and_owned_result() {
    let (source, memory, unit) = checked(
        "borrow fun String.byteLength(): Int = 0\nfun run(text: String): Int = text.byteLength()",
        true,
    );
    assert!(
        memory.diagnostics().is_empty(),
        "{:?}",
        memory.diagnostics()
    );
    assert!(unit.diagnostics().is_empty(), "{:?}", unit.diagnostics());
    let callable = memory
        .signatures()
        .declarations()
        .iter()
        .filter_map(|d| d.callable())
        .find(|c| c.trusted_extension().is_some())
        .unwrap();
    let binding = callable.trusted_extension().unwrap();
    assert_eq!(binding.source(), source);
    assert_eq!(binding.callable(), callable.target());
    assert_eq!(binding.receiver_type(), callable.receiver().unwrap().ty());
    assert_eq!(callable.result_source(), CallableResultSource::Owned);
    assert!(callable.range_extension().is_none());
    assert!(callable.extension_receiver_symbol().is_some());
    let callable = unit
        .signatures()
        .declarations()
        .iter()
        .filter_map(|d| d.callable())
        .find(|c| c.trusted_extension().is_some())
        .unwrap();
    let binding = callable.trusted_extension().unwrap();
    assert_eq!(binding.callable(), callable.target());
    assert_eq!(binding.source(), source);
    assert_eq!(binding.receiver_type(), callable.receiver().unwrap().ty());
    assert_eq!(callable.result_source(), CallableResultSource::Owned);
    assert!(callable.range_extension().is_none());
    assert!(callable.extension_receiver_symbol().is_some());
    assert!(memory.calls().iter().any(|c| c.receiver().is_some()));
    assert!(unit.calls().iter().any(|c| c.receiver().is_some()));
}

#[test]
fn owned_text_results_keep_receiver_identity_inside_the_body() {
    for (declaration, call) in [
        (
            "borrow fun String.toBytes(): Array<UByte> = Array<UByte>(0, { index -> 0u })",
            "fun run(text: String): Array<UByte> = text.toBytes()",
        ),
        (
            "borrow fun String.checkedPlus(other: String): String? = this + other",
            "fun run(text: String): String? = text.checkedPlus(text)",
        ),
    ] {
        let (_, memory, unit) = checked(&format!("{declaration}\n{call}"), true);
        assert!(
            memory.diagnostics().is_empty(),
            "{declaration}: {:?}",
            memory.diagnostics()
        );
        assert!(
            unit.diagnostics().is_empty(),
            "{declaration}: {:?}",
            unit.diagnostics()
        );
        let memory_callable = memory
            .signatures()
            .declarations()
            .iter()
            .filter_map(|d| d.callable())
            .find(|c| c.trusted_extension().is_some())
            .unwrap();
        assert!(memory_callable.trusted_extension().is_some());
        assert_eq!(memory_callable.result_source(), CallableResultSource::Owned);
        let unit_callable = unit
            .signatures()
            .declarations()
            .iter()
            .filter_map(|d| d.callable())
            .find(|c| c.trusted_extension().is_some())
            .unwrap();
        assert!(unit_callable.trusted_extension().is_some());
        assert_eq!(unit_callable.result_source(), CallableResultSource::Owned);
    }
}

#[test]
fn checked_plus_does_not_publish_a_call_for_a_string_receiver_with_errors() {
    use lang_frontend::type_checking::UnitCallTarget;

    for (condition, valid) in [("Boolean", true), ("Int", false)] {
        let (_, memory, rooted) = checked(
            &format!(
                r#"borrow fun String.checkedPlus(other: String): String? = this + other
fun run(condition: {condition}): String? = (if (condition) {{ "left" }} else {{ "right" }}).checkedPlus("tail")"#
            ),
            true,
        );
        for unit in [memory, rooted] {
            if valid {
                assert!(unit.diagnostics().is_empty(), "{:?}", unit.diagnostics());
            } else {
                assert!(
                    unit.diagnostics()
                        .iter()
                        .any(|d| d.code().to_string() == "L0084"),
                    "the non-Boolean condition must be rejected: {:?}",
                    unit.diagnostics()
                );
            }

            let checked_plus_calls = unit
                .calls()
                .iter()
                .filter(|call| {
                    let UnitCallTarget::Declaration(id) = call.target() else {
                        return false;
                    };
                    call.receiver().is_some()
                        && unit
                            .signatures()
                            .declaration(id)
                            .and_then(|declaration| declaration.callable())
                            .is_some_and(|callable| {
                                callable.trusted_extension().is_some()
                                    && callable.name() == "checkedPlus"
                            })
                })
                .count();
            assert_eq!(
                checked_plus_calls,
                usize::from(valid),
                "condition: {condition}"
            );
        }
    }
}

#[test]
fn trusted_lines_requires_an_owned_string_array_result() {
    let source = r#"borrow fun String.lines(): Array<String> = Array<String>(1, { _index -> this.clone() })
fun run(text: String): Array<String> = text.lines()"#;
    let (source_id, memory, unit) = checked(source, true);
    for checked in [memory, unit] {
        assert!(
            checked.diagnostics().is_empty(),
            "{:?}",
            checked.diagnostics()
        );
        let callable = checked
            .signatures()
            .declarations()
            .iter()
            .filter_map(|d| d.callable())
            .find(|c| c.name() == "lines")
            .unwrap();
        let binding = callable.trusted_extension().unwrap();
        assert_eq!(binding.source(), source_id);
        assert_eq!(binding.callable(), callable.target());
        assert_eq!(callable.result_source(), CallableResultSource::Owned);
        assert!(checked.calls().iter().any(|call| call.receiver().is_some()));
    }
}

#[test]
fn a_matching_package_and_path_cannot_authorize_text_extensions() {
    // 未授权的源即用户源码：SPEC-0966 起报 L0176。
    let (_, memory, unit) = checked("borrow fun String.byteLength(): Int = 0", false);
    assert!(
        memory
            .diagnostics()
            .iter()
            .any(|d| d.code().to_string() == "L0176")
    );
    assert!(
        unit.diagnostics()
            .iter()
            .any(|d| d.code().to_string() == "L0176")
    );
    assert!(
        memory
            .signatures()
            .declarations()
            .iter()
            .filter_map(|d| d.callable())
            .all(|c| c.trusted_extension().is_none())
    );
    assert!(
        unit.signatures()
            .declarations()
            .iter()
            .filter_map(|d| d.callable())
            .all(|c| c.trusted_extension().is_none())
    );
}

#[test]
fn trusted_text_authority_admits_any_name_and_signature_but_not_other_modes_or_borrow_results() {
    // SPEC-0966：名字、参数与 owned 结果类型不再登记；这些在 v0.89 前被白名单拒绝的形态现在可绑定。
    for declaration in [
        "borrow fun Int.byteLength(): Int = 0",
        "borrow fun String.arbitrary(): Int = 0",
        "borrow fun String.byteLength(value: Int): Int = value",
        "borrow fun String.byteLength(): Long = 0L",
        "borrow fun <T> String.byteLength(): Int = 0",
        "borrow fun String.toBytes(): Array<Int> = Array<Int>(0, { index -> 0 })",
        "borrow fun String.checkedPlus(own other: String): String? = null",
        "borrow fun String.checkedPlus(other: String): String = other.clone()",
        "borrow fun String.lines(): Array<UByte> = Array<UByte>(0, { _index -> 0u })",
        "borrow fun String.lines(separator: String): Array<String> = Array<String>(0, { _index -> separator.clone() })",
    ] {
        let (_, memory, unit) = checked(declaration, true);
        for checked in [memory, unit] {
            assert!(
                checked
                    .diagnostics()
                    .iter()
                    .all(|d| d.code().to_string() != "L0164"),
                "{declaration}: {:?}",
                checked.diagnostics()
            );
            assert!(
                checked
                    .signatures()
                    .declarations()
                    .iter()
                    .filter_map(|d| d.callable())
                    .any(|c| c.trusted_extension().is_some()),
                "{declaration}"
            );
        }
    }
    // receiver mode 与借用结果仍在集合外。
    for declaration in [
        "own fun String.byteLength(): Int = 0",
        "borrow fun String.byteLength(): borrow String from this = this",
    ] {
        let (_, memory, unit) = checked(declaration, true);
        assert!(
            memory
                .diagnostics()
                .iter()
                .any(|d| d.code().to_string() == "L0164"),
            "{declaration}: {:?}",
            memory.diagnostics()
        );
        assert!(
            unit.diagnostics()
                .iter()
                .any(|d| d.code().to_string() == "L0164"),
            "{declaration}: {:?}",
            unit.diagnostics()
        );
    }
}

fn checked_import(application: &str) -> CompilationUnitTypes {
    let mut sources = SourceMap::new();
    let standard = sources
        .add_source(
            "loaded.ko",
            "package koven.text\nborrow fun String.byteLength(): Int = 0",
        )
        .unwrap();
    let application = sources.add_source("app.ko", application).unwrap();
    let parsed = [standard, application]
        .map(|id| parse_file(&sources, &lex(&sources, id).unwrap()).unwrap());
    assert!(parsed.iter().all(|p| p.diagnostics().is_empty()));
    let (environment, mut types) = standard_environments();
    types.authorize_text_source(&sources, standard).unwrap();
    let inputs = [
        SourceUnitInput::new("std", "koven/text/text.ko", standard, &parsed[0]),
        SourceUnitInput::new("app", "app/Main.ko", application, &parsed[1]),
    ];
    let index = index_compilation_unit(&sources, &inputs).unwrap();
    let names = resolve_compilation_unit_names(&sources, &inputs, &index, &environment)
        .unwrap()
        .validate()
        .unwrap();
    check_compilation_unit_types(&sources, &inputs, &names, &types).unwrap()
}

#[test]
fn explicit_imports_select_the_same_text_declaration_including_aliases() {
    use lang_frontend::type_checking::{UnitCallTarget, UnitCallableTarget};
    for (import, spelling) in [
        ("import koven.text.byteLength", "byteLength"),
        ("import koven.text.byteLength as bytes", "bytes"),
        ("import koven.text.*", "byteLength"),
    ] {
        let unit = checked_import(&format!(
            "package app\n{import}\nfun run(text: String): Int = text.{spelling}()"
        ));
        assert!(
            unit.diagnostics().is_empty(),
            "{import}: {:?}",
            unit.diagnostics()
        );
        let call = unit
            .calls()
            .iter()
            .find(|c| c.receiver().is_some())
            .unwrap();
        let UnitCallTarget::Declaration(id) = call.target() else {
            panic!("expected canonical text declaration")
        };
        let callable = unit
            .signatures()
            .declaration(id)
            .unwrap()
            .callable()
            .unwrap();
        assert_eq!(callable.name(), "byteLength");
        assert_eq!(
            callable.trusted_extension().unwrap().callable(),
            UnitCallableTarget::Declaration(id)
        );
        assert_eq!(call.result_source(), CallableResultSource::Owned);
    }
}

#[test]
fn loading_text_does_not_bypass_import_and_locals_do_not_shadow() {
    for application in [
        "package app\nfun run(text: String): Int = text.byteLength()",
        "package app\nfun byteLength(): Int = 7\nfun run(text: String): Int = text.byteLength()",
    ] {
        let unit = checked_import(application);
        // No canonical receiver call may be published, even if recovery remains deferred.
        assert!(unit.calls().iter().all(|c| c.receiver().is_none()));
    }
    // Guide v0.100：同名 local 不遮蔽已 import 的扩展。
    let unit = checked_import(
        "package app\nimport koven.text.byteLength\nfun run(text: String): Int { val byteLength = 0; return text.byteLength() }",
    );
    assert!(unit.diagnostics().is_empty(), "{:?}", unit.diagnostics());
    assert!(unit.calls().iter().any(|c| c.receiver().is_some()));
}

#[test]
/// SPEC-0966：结果类型不再参与准入；Result 与错误类型来自哪里都只按普通类型规则检查。
fn text_results_are_admitted_whatever_the_result_identity() {
    use lang_frontend::type_checking::UnitCallTarget;

    for (name, parameters, payload, body, arguments) in [
        (
            "sliceBytes",
            "start: Int, end: Int",
            "String",
            "this.clone()",
            "0, 0",
        ),
        (
            "split",
            "separator: String",
            "Array<String>",
            "Array<String>(1, { _index -> separator.clone() })",
            "\",\"",
        ),
    ] {
        for (builtin_authorized, foreign_error) in [(true, false), (false, false), (true, true)] {
            let mut sources = SourceMap::new();
            let result = sources
                .add_source(
                    "result.ko",
                    "package koven.core\nenum class Result<T, E> { Ok(success: T), Err(error: E) }",
                )
                .unwrap();
            let error_declaration = if foreign_error {
                "import foreign.TextError"
            } else {
                "enum class TextError { InvalidUtf8(offset: Int), InvalidRange, NotScalarBoundary, EmptySeparator }"
            };
            let text = sources.add_source("text.ko", format!("package koven.text\nimport koven.core.Result\n{error_declaration}\nborrow fun String.{name}({parameters}): Result<{payload}, TextError> = Result.Ok({body})")).unwrap();
            let foreign = sources
                .add_source(
                    "foreign.ko",
                    "package foreign\nenum class TextError { InvalidRange }",
                )
                .unwrap();
            let application = sources.add_source("app.ko", format!("package app\nimport koven.text.{name}\nfun run(text: String): Unit {{ val part = text.{name}({arguments}) }}")).unwrap();
            let parsed = [result, text, foreign, application]
                .map(|id| parse_file(&sources, &lex(&sources, id).unwrap()).unwrap());
            assert!(parsed.iter().all(|p| p.diagnostics().is_empty()));
            let (mut environment, mut types) = standard_environments();
            if builtin_authorized {
                environment
                    .authorize_builtin_source(&sources, result)
                    .unwrap();
            }
            types.authorize_text_source(&sources, text).unwrap();
            let inputs = [
                SourceUnitInput::new("std", "koven/core/result.ko", result, &parsed[0]),
                SourceUnitInput::new("std", "koven/text/text.ko", text, &parsed[1]),
                SourceUnitInput::new("user", "foreign/Error.ko", foreign, &parsed[2]),
                SourceUnitInput::new("user", "app/Main.ko", application, &parsed[3]),
            ];
            let index = index_compilation_unit(&sources, &inputs).unwrap();
            let names = resolve_compilation_unit_names(&sources, &inputs, &index, &environment)
                .unwrap()
                .validate()
                .unwrap();
            let unit = check_compilation_unit_types(&sources, &inputs, &names, &types).unwrap();
            let binding = unit
                .signatures()
                .declarations()
                .iter()
                .filter_map(|d| d.callable())
                .find(|c| c.name() == name)
                .unwrap()
                .trusted_extension();
            assert!(
                binding.is_some(),
                "{name}: builtin={builtin_authorized}, foreign={foreign_error}: {:?}",
                unit.diagnostics()
            );
            assert!(
                unit.diagnostics()
                    .iter()
                    .all(|d| d.code().to_string() != "L0164"),
                "{:?}",
                unit.diagnostics()
            );
            if builtin_authorized && !foreign_error {
                assert!(unit.diagnostics().is_empty(), "{:?}", unit.diagnostics());
                assert!(unit.calls().iter().any(|c| matches!(c.target(), UnitCallTarget::Declaration(id) if unit.signatures().declaration(id).and_then(|d| d.callable()).is_some_and(|c| c.name() == name))));
            }
        }
    }
}

#[test]
fn storage_primitives_require_the_host_source_and_exact_borrow_shapes() {
    use lang_frontend::type_checking::{ParameterMode, StandardPrimitiveKind};
    for (source, kind) in [
        (
            "fun run(text: String): Int = textByteLength(text)",
            StandardPrimitiveKind::ByteLength,
        ),
        (
            "fun run(text: String, index: Int): UByte = textByteAt(text, index)",
            StandardPrimitiveKind::ByteAt,
        ),
        (
            "fun run(bytes: Array<UByte>): Int = textUtf8ErrorOffset(bytes)",
            StandardPrimitiveKind::Utf8ErrorOffset,
        ),
        (
            "fun run(bytes: Array<UByte>): String = textCopyBytes(bytes)",
            StandardPrimitiveKind::CopyBytes,
        ),
        (
            "fun run(text: String, start: Int, end: Int): String = textCopySlice(text, start, end)",
            StandardPrimitiveKind::CopySlice,
        ),
    ] {
        for authorized in [false, true] {
            let (_, memory, unit) = checked(source, authorized);
            if authorized {
                assert!(
                    memory.diagnostics().is_empty(),
                    "{source}: {:?}",
                    memory.diagnostics()
                );
                assert!(
                    unit.diagnostics().is_empty(),
                    "{source}: {:?}",
                    unit.diagnostics()
                );
                let call = memory
                    .calls()
                    .iter()
                    .find(|c| c.text_primitive().is_some())
                    .unwrap();
                assert_eq!(call.text_primitive(), Some(kind));
                assert!(
                    call.arguments()
                        .iter()
                        .all(|a| a.mode() == ParameterMode::Borrow)
                );
                let call = unit
                    .calls()
                    .iter()
                    .find(|c| c.text_primitive().is_some())
                    .unwrap();
                assert_eq!(call.text_primitive(), Some(kind));
                assert!(
                    call.arguments()
                        .iter()
                        .all(|a| a.mode() == ParameterMode::Borrow)
                );
            } else {
                assert!(!memory.diagnostics().is_empty());
                assert!(!unit.diagnostics().is_empty());
                assert!(memory.calls().iter().all(|c| c.text_primitive().is_none()));
                assert!(unit.calls().iter().all(|c| c.text_primitive().is_none()));
            }
        }
    }
}

#[test]
fn text_storage_rejects_bad_operands_and_does_not_hijack_source_names() {
    for source in [
        "fun run(): Int = textByteLength(1)",
        "fun run(bytes: Array<Int>): String = textCopyBytes(bytes)",
        "fun run(text: String): UByte = textByteAt(text)",
        "fun run(text: String): Int = textByteLength(&text)",
        "fun run(text: String): Int = textByteLength<Int>(text)",
        "fun run(text: String): Int = textByteLength(value = text)",
    ] {
        let (_, memory, unit) = checked(source, true);
        assert!(!memory.diagnostics().is_empty(), "{source}");
        assert!(!unit.diagnostics().is_empty(), "{source}");
        assert!(memory.calls().iter().all(|c| c.text_primitive().is_none()));
        assert!(unit.calls().iter().all(|c| c.text_primitive().is_none()));
    }
    let (_, memory, unit) = checked(
        "fun textByteLength(value: Int): Int = value\nfun run(): Int = textByteLength(7)",
        false,
    );
    assert!(
        memory.diagnostics().is_empty(),
        "{:?}",
        memory.diagnostics()
    );
    assert!(unit.diagnostics().is_empty(), "{:?}", unit.diagnostics());
    assert!(memory.calls().iter().all(|c| c.text_primitive().is_none()));
    assert!(unit.calls().iter().all(|c| c.text_primitive().is_none()));
}

#[test]
fn text_primitive_recovery_isolates_dead_breaks_and_propagates_completion() {
    let dead = "fun deadBreakArity(): Int {
                    loop { val n = textByteLength(return 1, break) }
                }
                fun deadBreakTypeArgs(): Int {
                    loop { val n = textByteLength<Int>(return 2) }
                }";
    let (_, memory, unit) = checked(dead, true);
    for typed in [&memory, &unit] {
        let codes: Vec<_> = typed
            .diagnostics()
            .iter()
            .map(|d| d.code().to_string())
            .collect();
        assert_eq!(codes, ["L0121", "L0091"]);
    }

    let reachable = "fun reachableBreakArity(): Int {
                         loop { val n = textByteLength(\"ok\", break) }
                     }";
    let (_, memory, unit) = checked(reachable, true);
    for typed in [&memory, &unit] {
        let codes: Vec<_> = typed
            .diagnostics()
            .iter()
            .map(|d| d.code().to_string())
            .collect();
        assert_eq!(codes, ["L0121", "L0088"]);
    }
}
