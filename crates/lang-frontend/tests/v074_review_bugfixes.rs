//! Regression tests for frontend and parser bugs surfaced during the Guide v0.74 review:
//! - BUG-1: `Receiver<U?>.receive()` flattens `Nullable(U)` instead of forming `Nullable(Nullable(U))`
//! - BUG-2: `Map` / `MutableMap` methods validate named arguments (`L0120`) and `&` markers (`L0122`)
//! - BUG-3: `swap` rejects temporary field receivers (`L0122`), matching `replace`
//! - BUG-4: `interface` rejects `private` / `internal companion` (`L0076`)

use lang_frontend::{
    lexer::lex,
    name_resolution::{SourceUnitInput, index_compilation_unit, resolve_compilation_unit_names},
    parser::{ParsedFile, parse_file},
    source::SourceMap,
    type_checking::{check_compilation_unit_types, standard_environments},
};

const CONCURRENT: &str = include_str!("../../lang-std/koven/concurrent/concurrent.ko");

fn parse_ok(sources: &mut SourceMap, path: &str, text: &str) -> ParsedFile {
    let source = sources.add_source(path, text).expect("source");
    let lexed = lex(sources, source).expect("lex");
    let file = parse_file(sources, &lexed).expect("parse");
    assert!(file.diagnostics().is_empty(), "{:?}", file.diagnostics());
    file
}

fn check_unit_codes(source_text: &str) -> Vec<String> {
    let mut sources = SourceMap::new();
    let parsed = parse_ok(&mut sources, "main.ko", source_text);
    let (names_env, types_env) = standard_environments();
    let inputs = [SourceUnitInput::new(
        "root",
        "main.ko",
        parsed.source_id(),
        &parsed,
    )];
    let index = index_compilation_unit(&sources, &inputs).expect("index");
    let resolved =
        resolve_compilation_unit_names(&sources, &inputs, &index, &names_env).expect("names");
    assert!(
        resolved.diagnostics().is_empty(),
        "{:?}",
        resolved.diagnostics()
    );
    let validated = resolved.validate().expect("valid names");
    let typed =
        check_compilation_unit_types(&sources, &inputs, &validated, &types_env).expect("types");
    typed
        .diagnostics()
        .iter()
        .map(|d| d.code().to_string())
        .collect()
}

fn check_concurrent_unit_codes(user: &str) -> Vec<String> {
    let mut sources = SourceMap::new();
    let parsed = [
        parse_ok(&mut sources, "main.ko", user),
        parse_ok(&mut sources, "koven/concurrent/concurrent.ko", CONCURRENT),
    ];
    let (mut names, mut types) = standard_environments();
    let concurrent = parsed[1].source_id();
    names
        .authorize_concurrent_source(&sources, concurrent)
        .expect("names authorization");
    types
        .authorize_concurrent_source(&sources, concurrent)
        .expect("types authorization");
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
    assert!(
        resolved.diagnostics().is_empty(),
        "{:?}",
        resolved.diagnostics()
    );
    let validated = resolved.validate().expect("valid names");
    let typed = check_compilation_unit_types(&sources, &inputs, &validated, &types).expect("types");
    typed
        .diagnostics()
        .iter()
        .map(|d| d.code().to_string())
        .collect()
}

#[test]
fn bug1_receiver_of_nullable_element_flattens_return_type() {
    let ok_program = r#"
import koven.concurrent.*

fun poll(): Int? {
    val (sender, receiver) = channel<Int?>()
    val sent = sender.send(null)
    val received: Int? = receiver.receive()
    return received
}
"#;
    assert_eq!(
        check_concurrent_unit_codes(ok_program),
        Vec::<String>::new()
    );

    let bad_program = r#"
import koven.concurrent.*

fun pollNonNull(): Int {
    val (sender, receiver) = channel<Int?>()
    val sent = sender.send(1)
    val received: Int = receiver.receive()
    return received
}
"#;
    assert_eq!(
        check_concurrent_unit_codes(bad_program),
        vec!["L0084".to_owned()]
    );
}

#[test]
fn bug2_map_methods_reject_named_arguments_and_inout_markers() {
    let cases = [
        (
            "fun f(): Int? { val m: MutableMap<String, Int> = mutableMapOf(); return m.get(key = \"a\") }",
            "L0120",
        ),
        (
            "fun f(): Int? { var k = \"a\"; val m: MutableMap<String, Int> = mutableMapOf(); return m.get(&k) }",
            "L0122",
        ),
        (
            "fun f(): Boolean { val m: MutableMap<String, Int> = mutableMapOf(); return m.contains(key = \"a\") }",
            "L0120",
        ),
        (
            "fun f(): Boolean { var k = \"a\"; val m: MutableMap<String, Int> = mutableMapOf(); return m.contains(&k) }",
            "L0122",
        ),
        (
            "fun f(): Unit { var m: MutableMap<String, Int> = mutableMapOf(); m.put(key = \"a\", value = 1) }",
            "L0120",
        ),
        (
            "fun f(): Unit { var k = \"a\"; var m: MutableMap<String, Int> = mutableMapOf(); m.put(&k, 1) }",
            "L0122",
        ),
        (
            "fun f(): Int? { var m: MutableMap<String, Int> = mutableMapOf(); return m.remove(key = \"a\") }",
            "L0120",
        ),
        (
            "fun f(): Int? { var k = \"a\"; var m: MutableMap<String, Int> = mutableMapOf(); return m.remove(&k) }",
            "L0122",
        ),
        (
            "fun f(): Int { val m: MutableMap<String, Int> = mutableMapOf(); return m.requireValue(key = \"a\") }",
            "L0120",
        ),
        (
            "fun f(): Int { var k = \"a\"; val m: MutableMap<String, Int> = mutableMapOf(); return m.requireValue(&k) }",
            "L0122",
        ),
        (
            "fun f(): Boolean { val m: MutableMap<String, Int> = mutableMapOf(); val act: (Int) -> Unit = { v -> }; return m.withValue(key = \"a\", action = act) }",
            "L0120",
        ),
        (
            "fun f(): Boolean { var k = \"a\"; val m: MutableMap<String, Int> = mutableMapOf(); val act: (Int) -> Unit = { v -> }; return m.withValue(&k, act) }",
            "L0122",
        ),
    ];

    for (source, expected) in cases {
        assert_eq!(
            check_unit_codes(source),
            vec![expected.to_owned()],
            "unit failed for: {source}"
        );
    }

    let valid_trailing_lambda = r#"
fun f(): Boolean {
    val m: MutableMap<String, Int> = mutableMapOf()
    return m.withValue("a") { v ->
        val x: Int = v
    }
}
"#;
    assert_eq!(
        check_unit_codes(valid_trailing_lambda),
        Vec::<String>::new()
    );
}

#[test]
fn bug3_swap_rejects_temporary_field_receiver() {
    let first_temp = r#"
class Cell(var value: Int)
fun makeCell(): Cell = Cell(1)
fun bad(): Unit {
    var x = 2
    swap(&makeCell().value, &x)
}
"#;
    let second_temp = r#"
class Cell(var value: Int)
fun makeCell(): Cell = Cell(1)
fun bad(): Unit {
    var x = 2
    swap(&x, &makeCell().value)
}
"#;
    let valid = r#"
class Cell(var value: Int)
fun ok(): Unit {
    val a = Cell(1)
    val b = Cell(2)
    swap(&a.value, &b.value)
}
"#;

    for source in [first_temp, second_temp] {
        assert_eq!(
            check_unit_codes(source),
            vec!["L0122".to_owned()],
            "unit: {source}"
        );
    }
    assert!(check_unit_codes(valid).is_empty());
}

#[test]
fn bug4_interface_rejects_private_and_internal_companion_visibility() {
    for bad in [
        "interface I { private companion { const val X: Int = 1 } }",
        "interface I { internal companion { const val X: Int = 1 } }",
    ] {
        let mut sources = SourceMap::new();
        let source = sources.add_source("main.ko", bad).expect("source");
        let lexed = lex(&sources, source).expect("lex");
        let parsed = parse_file(&sources, &lexed).expect("parse");
        let codes: Vec<_> = parsed
            .diagnostics()
            .iter()
            .map(|d| d.code().to_string())
            .collect();
        assert_eq!(codes, vec!["L0076".to_owned()], "source: {bad}");
    }

    for ok in [
        "interface I { companion { const val X: Int = 1 } }",
        "interface I { public companion { const val X: Int = 1 } }",
    ] {
        let mut sources = SourceMap::new();
        let _ = parse_ok(&mut sources, "main.ko", ok);
    }
}
