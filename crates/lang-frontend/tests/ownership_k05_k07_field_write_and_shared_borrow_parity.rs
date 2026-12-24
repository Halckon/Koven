//! ADR-0050 K05/K07（`class` payload `var` 字段写、`value class` 内联字段写、`val` 字段写拒绝与
//! 借用作用域期间字段写阻塞/退出后恢复）只读影子契约。
//!
//! 严格维持 ADR-0048 只读边界：验证 `class` payload 字段可变性与 `value class` 内联字段可变性差异、
//! `val` 字段写拒绝以及 `block` 内 `borrow val` 期间字段写冲突与退出后恢复在 `kernel_verdicts` 与
//! `k02_shadow_compare` 上与前端 100% 一致。
use lang_frontend::{
    lexer::lex,
    name_resolution::{SourceUnitInput, index_compilation_unit, resolve_compilation_unit_names},
    ownership_checking::{
        check_compilation_unit_ownership,
        kernel_projection::shadow::{
            ShadowFunction, ShadowOutcome,
            k02::{K02Outcome, K02ShadowFunction, k02_shadow_compare},
            kernel_verdicts,
        },
    },
    parser::parse_file,
    source::SourceMap,
    type_checking::{check_compilation_unit_types, standard_environments},
};

fn run_suite(text: &str) -> (Vec<ShadowFunction>, Vec<K02ShadowFunction>) {
    let mut sources = SourceMap::new();
    let source = sources
        .add_source("k05_k07_field_write_shared_borrow.ko", text)
        .unwrap();
    let lexed = lex(&sources, source).unwrap();
    assert!(lexed.diagnostics().is_empty(), "{:?}", lexed.diagnostics());
    let file = parse_file(&sources, &lexed).unwrap();
    assert!(file.diagnostics().is_empty(), "{:?}", file.diagnostics());
    let (environment, types) = standard_environments();
    let inputs = [SourceUnitInput::memory_document(source, &file)];
    let index = index_compilation_unit(&sources, &inputs).unwrap();
    assert!(index.diagnostics().is_empty(), "{:?}", index.diagnostics());
    let names = resolve_compilation_unit_names(&sources, &inputs, &index, &environment).unwrap();
    assert!(names.diagnostics().is_empty(), "{:?}", names.diagnostics());
    let names = names.validate().unwrap();
    let typed = check_compilation_unit_types(&sources, &inputs, &names, &types).unwrap();
    assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
    let typed = typed.validate().unwrap();
    let verdicts = kernel_verdicts(&sources, &inputs, names.names(), typed.types(), &[source]);
    let owned =
        check_compilation_unit_ownership(&sources, &inputs, &names, &types, &typed).unwrap();
    let shadow = verdicts.compare(owned.diagnostics());
    let k02 = k02_shadow_compare(
        &sources,
        &inputs,
        names.names(),
        typed.types(),
        &[source],
        &owned,
    );
    (shadow, k02)
}

fn shadow_of<'a>(rows: &'a [ShadowFunction], name: &str) -> &'a ShadowOutcome {
    &rows
        .iter()
        .find(|row| row.name == name)
        .unwrap_or_else(|| panic!("missing shadow function {name} in {rows:?}"))
        .outcome
}

fn k02_of<'a>(rows: &'a [K02ShadowFunction], name: &str) -> &'a K02Outcome {
    &rows
        .iter()
        .find(|row| row.name == name)
        .unwrap_or_else(|| panic!("missing k02 function {name} in {rows:?}"))
        .outcome
}

#[test]
fn k05_k07_field_write_and_shared_borrow_shadow_parity() {
    let text = r#"
class Box(val id: Int, var x: Int) { deinit() {} }
value class Point(var x: Int, val y: Int)
fun peekBox(b: Box): Int { return b.x }

fun classValHandleVarFieldWriteAccepts(): Unit {
    val b = Box(1, 10)
    b.x = 20
}

fun valueClassVarBindingVarFieldWriteAccepts(): Unit {
    var p = Point(1, 2)
    p.x = 3
}

fun valueClassValBindingVarFieldWriteRejects(): Unit {
    val p = Point(1, 2)
    p.x = 3
}

fun classValFieldWriteRejects(): Unit {
    val b = Box(1, 10)
    b.id = 2
}

fun classFieldWriteBlockedDuringActiveBorrowRejects(): Unit {
    val b = Box(1, 10)
    block {
        borrow val r = b
        b.x = 20
        peekBox(r)
    }
}

fun classFieldWriteAllowedAfterBorrowBlockExitsAccepts(): Unit {
    val b = Box(1, 10)
    block {
        borrow val r = b
        peekBox(r)
    }
    b.x = 20
}
"#;
    let (shadow, k02) = run_suite(text);
    for clean in [
        "classValHandleVarFieldWriteAccepts",
        "valueClassVarBindingVarFieldWriteAccepts",
        "classFieldWriteAllowedAfterBorrowBlockExitsAccepts",
    ] {
        assert_eq!(
            shadow_of(&shadow, clean),
            &ShadowOutcome::Agree { rejected: false },
            "shadow mismatch for {clean}"
        );
        assert_eq!(
            k02_of(&k02, clean),
            &K02Outcome::AgreeAcceptedWithoutUnitDrops,
            "k02 mismatch for {clean}"
        );
    }
    for rejected_one in [
        "valueClassValBindingVarFieldWriteRejects",
        "classValFieldWriteRejects",
        "classFieldWriteBlockedDuringActiveBorrowRejects",
    ] {
        assert_eq!(
            shadow_of(&shadow, rejected_one),
            &ShadowOutcome::Agree { rejected: true },
            "shadow mismatch for {rejected_one}"
        );
        assert_eq!(
            k02_of(&k02, rejected_one),
            &K02Outcome::AgreeDiagnostics { rejected_count: 1 },
            "k02 mismatch for {rejected_one}"
        );
    }
}
