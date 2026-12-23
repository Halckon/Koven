//! ADR-0050 K05/K07（多路共享借用、可复制字段重复读取、移出后读字段拒绝与共享形参传递）
//! 只读影子契约。
//!
//! 严格维持 ADR-0048 只读边界：验证同资源多路 `borrow val`、move-only 宿主上 `Copyable` 字段的
//! 重复读取与后续整值消费、移出后字段读拒绝、以及共享形参继续共享传递 vs 误传 `own` 在
//! `kernel_verdicts` 与 `k02_shadow_compare` 上与前端 100% 一致。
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
        .add_source("k05_k07_shared_borrow_copyable_field.ko", text)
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
fn k05_k07_shared_borrow_and_copyable_field_shadow_parity() {
    let text = r#"
class Handle(val id: Int) { deinit() {} }
fun eat(own h: Handle): Unit {}
fun peek(h: Handle): Int { return h.id }

fun multipleSimultaneousSharedBorrowsAccepts(): Unit {
    val h = Handle(1)
    block {
        borrow val a = h
        borrow val b = h
        peek(a)
        peek(b)
    }
    eat(h)
}

fun copyableFieldReadRepeatedThenWholeMoveAccepts(): Unit {
    val h = Handle(1)
    val x = h.id
    val y = h.id
    eat(h)
}

fun copyableFieldReadAfterWholeMoveRejects(): Unit {
    val h = Handle(1)
    eat(h)
    val x = h.id
}

fun sharedBorrowAndCopyableFieldReadSimultaneousAccepts(): Unit {
    val h = Handle(1)
    block {
        borrow val a = h
        val x = h.id
        peek(a)
    }
    eat(h)
}

fun sharedParamPassedToSharedCalleeAccepts(h: Handle): Unit {
    peek(h)
    peek(h)
}

fun sharedParamPassedToOwnCalleeRejects(h: Handle): Unit {
    eat(h)
}
"#;
    let (shadow, k02) = run_suite(text);
    for clean in [
        "multipleSimultaneousSharedBorrowsAccepts",
        "copyableFieldReadRepeatedThenWholeMoveAccepts",
        "sharedBorrowAndCopyableFieldReadSimultaneousAccepts",
        "sharedParamPassedToSharedCalleeAccepts",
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
        "copyableFieldReadAfterWholeMoveRejects",
        "sharedParamPassedToOwnCalleeRejects",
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
