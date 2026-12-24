//! ADR-0050 K03（共享借用重叠、借用后消费、移动后借用与 `inout` 独立实参）只读影子契约。
//!
//! 严格维持 ADR-0048 只读边界：验证基础借用生命周期与独占/共享规则
//! 在 `kernel_verdicts` 与 `k02_shadow_compare` 上与前端 100% 一致。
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
        .add_source("k03_borrow_overlap_and_field_read.ko", text)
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
fn k03_borrow_overlap_and_field_read_shadow_parity() {
    let text = r#"
class Handle(val id: Int) { deinit() {} }
fun eat(own h: Handle): Unit {}
fun peek(h: Handle): Int { return h.id }
fun peekTwo(a: Handle, b: Handle): Int { return a.id + b.id }
fun swapPair(inout a: Handle, inout b: Handle): Unit {}

fun sharedBorrowTwiceThenConsumeAccepts(): Int {
    val h = Handle(1)
    val x = peek(h)
    val y = peek(h)
    eat(h)
    return x + y
}

fun sharedAliasBothArgsAccepts(): Int {
    val h = Handle(2)
    val sum = peekTwo(h, h)
    eat(h)
    return sum
}

fun inoutDistinctLocalsAccepts(): Unit {
    var a = Handle(1)
    var b = Handle(2)
    swapPair(&a, &b)
    eat(a)
    eat(b)
}

fun moveThenSharedBorrowRejects(): Int {
    val h = Handle(3)
    eat(h)
    return peek(h)
}

fun moveThenSharedAliasPairRejects(): Int {
    val h = Handle(4)
    eat(h)
    return peekTwo(h, h)
}

fun inoutAliasedSameLocalRejects(): Unit {
    var h = Handle(5)
    swapPair(&h, &h)
    eat(h)
}
"#;
    let (shadow, k02) = run_suite(text);
    for clean in [
        "sharedBorrowTwiceThenConsumeAccepts",
        "sharedAliasBothArgsAccepts",
        "inoutDistinctLocalsAccepts",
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
        "moveThenSharedBorrowRejects",
        "inoutAliasedSameLocalRejects",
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
    assert_eq!(
        shadow_of(&shadow, "moveThenSharedAliasPairRejects"),
        &ShadowOutcome::Agree { rejected: true },
        "shadow mismatch for moveThenSharedAliasPairRejects"
    );
    assert_eq!(
        k02_of(&k02, "moveThenSharedAliasPairRejects"),
        &K02Outcome::AgreeDiagnostics { rejected_count: 2 },
        "k02 mismatch for moveThenSharedAliasPairRejects"
    );
}
