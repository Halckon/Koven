//! Exact stored immutable field: return ownership is the concrete function
//! signature, not inferred from the source spelling of its type or field.
use super::*;

fn original() -> &'static str {
    let test =
        include_str!("../../../lang-codegen/src/ssa/unit_plan_tests/rcb08_direct_owned_field.rs");
    let marker = "const SOURCE: &str = r#\"";
    assert_eq!(test.matches(marker).count(), 1);
    let source = test
        .split_once(marker)
        .unwrap()
        .1
        .split_once("\"#;")
        .unwrap()
        .0;
    assert_eq!(source.len(), 238);
    source
}

const PRINT: &str = r#"    println("${holder.callback()}")"#;

#[test]
fn immutable_direct_callable_field_returns_copyable_and_repeats() {
    let source = original();
    assert_both_native_entries(source, b"7\ntail\ndrop 7\n");
    assert_eq!(source.matches(PRINT).count(), 1);
    let repeated = source.replace(PRINT, &format!("{PRINT}\n{PRINT}"));
    assert_both_native_entries(&repeated, b"7\n7\ntail\ndrop 7\n");
}

#[test]
fn immutable_direct_callable_field_returns_fresh_string() {
    let source = original()
        .replace("callback: move () -> Int", "callback: move () -> String")
        .replace("Stored(move { d.n })", r#"Stored(move { "fresh ${d.n}" })"#)
        .replace(
            PRINT,
            r#"    val text = holder.callback()
    println(text)"#,
        );
    assert_both_native_entries(&source, b"fresh 7\ntail\ndrop 7\n");
}

#[test]
fn immutable_direct_callable_field_returns_fresh_resource() {
    let source = original()
        .replace("callback: move () -> Int", "callback: move () -> Fresh")
        .replace("Stored(move { d.n })", "Stored(move { Fresh(d.n) })")
        .replace(
            PRINT,
            r#"    val result = holder.callback()
    println("${result.n}")"#,
        );
    let source = format!(
        "class Fresh(val n: Int) {{ deinit() {{ println(\"fresh drop ${{this.n}}\") }} }}\n{source}"
    );
    assert_both_native_entries(&source, b"7\ntail\nfresh drop 7\ndrop 7\n");
}

#[test]
fn immutable_direct_callable_field_copyable_long_and_float() {
    for (ty, literal, expected) in [
        ("Long", "7L", b"7\ntail\ndrop 7\n".as_slice()),
        ("Float", "7.25f", b"7.25\ntail\ndrop 7.25\n".as_slice()),
    ] {
        let source = original()
            .replace("Int", ty)
            .replace("D(7)", &format!("D({literal})"));
        assert_both_native_entries(&source, expected);
    }
}

#[test]
fn immutable_direct_callable_field_repeats_owned_results() {
    let source = original()
        .replace("callback: move () -> Int", "callback: move () -> String")
        .replace("Stored(move { d.n })", r#"Stored(move { "fresh ${d.n}" })"#)
        .replace(
            PRINT,
            r#"    val first = holder.callback()
    println(first)
    val second = holder.callback()
    println(second)"#,
        );
    assert_both_native_entries(&source, b"fresh 7\nfresh 7\ntail\ndrop 7\n");
    let source = original()
        .replace("callback: move () -> Int", "callback: move () -> Fresh")
        .replace("Stored(move { d.n })", "Stored(move { Fresh(d.n) })")
        .replace(
            PRINT,
            r#"    val first = holder.callback()
    println("${first.n}")
    val second = holder.callback()
    println("${second.n}")"#,
        );
    let source = format!(
        "class Fresh(val n: Int) {{ deinit() {{ println(\"fresh drop ${{this.n}}\") }} }}\n{source}"
    );
    assert_both_native_entries(&source, b"7\n7\ntail\nfresh drop 7\nfresh drop 7\ndrop 7\n");
}

#[test]
fn immutable_direct_callable_field_clones_captured_string() {
    let source = original()
        .replace("Int", "String")
        .replace("D(7)", r#"D("seven")"#)
        .replace("Stored(move { d.n })", "Stored(move { d.n.clone() })")
        .replace(
            PRINT,
            r#"    val text = holder.callback()
    println(text)"#,
        );
    assert_both_native_entries(&source, b"seven\ntail\ndrop seven\n");
}
