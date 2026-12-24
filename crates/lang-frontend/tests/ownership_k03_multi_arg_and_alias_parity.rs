//! ADR-0050 K03（多实参共享/`inout` 混合、独立局部交错与别名拒绝）只读影子契约。
//!
//! 严格维持 ADR-0048 只读边界：验证多实参调用中共享借用与 `inout` 独立/别名组合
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
        .add_source("k03_multi_arg_and_alias.ko", text)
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
fn k03_multi_arg_and_alias_shadow_parity() {
    let text = r#"
class Handle(val id: Int) { deinit() {} }
fun eat(own h: Handle): Unit {}
fun peek(h: Handle): Int { return h.id }
fun combine(a: Handle, inout b: Handle): Int { return a.id }
fun consumeAndPeek(own a: Handle, b: Handle): Int { return b.id }
fun consumeBoth(own a: Handle, own b: Handle): Unit {}

fun sharedAndInoutDistinctAccepts(): Int {
    val a = Handle(1)
    var b = Handle(2)
    val id = combine(a, &b)
    eat(a)
    eat(b)
    return id
}

fun consumeOnePeekOtherDistinctAccepts(): Int {
    val a = Handle(1)
    val b = Handle(2)
    val id = consumeAndPeek(a, b)
    eat(b)
    return id
}

fun consumeDistinctPairAccepts(): Unit {
    val a = Handle(1)
    val b = Handle(2)
    consumeBoth(a, b)
}

fun sharedAndInoutSameLocalRejects(): Int {
    var h = Handle(1)
    val id = combine(h, &h)
    eat(h)
    return id
}

fun consumeAndPeekSameLocalRejects(): Int {
    val h = Handle(1)
    return consumeAndPeek(h, h)
}

fun consumeSameLocalTwiceInCallRejects(): Unit {
    val h = Handle(1)
    consumeBoth(h, h)
}
"#;
    let (shadow, k02) = run_suite(text);
    for clean in [
        "sharedAndInoutDistinctAccepts",
        "consumeOnePeekOtherDistinctAccepts",
        "consumeDistinctPairAccepts",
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
        "sharedAndInoutSameLocalRejects",
        "consumeAndPeekSameLocalRejects",
        "consumeSameLocalTwiceInCallRejects",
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
