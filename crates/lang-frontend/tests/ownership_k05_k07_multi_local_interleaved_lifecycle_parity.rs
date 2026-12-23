//! ADR-0050 K05/K07（多局部交错生命周期、临时变量交换与跨分支分槽消费）只读影子契约。
//!
//! 严格维持 ADR-0048 只读边界：验证三局部交错初始化/借用/移出/重初始化、临时变量交换两资源、
//! `if/else` 分别消费不同局部以及三局部中两局部双移出+一局部干净在 `kernel_verdicts` 与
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
        .add_source("k05_k07_multi_local_interleaved.ko", text)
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
fn k05_k07_multi_local_interleaved_lifecycle_shadow_parity() {
    let text = r#"
class Handle(val id: Int) { deinit() {} }
fun eat(own h: Handle): Unit {}
fun peek(h: Handle): Int { return h.id }

fun threeLocalsInterleavedBorrowMoveReinitAccepts(): Unit {
    var a = Handle(1)
    var b = Handle(2)
    val c = Handle(3)
    block {
        borrow val rb = b
        eat(a)
        peek(rb)
    }
    a = Handle(4)
    eat(b)
    b = Handle(5)
    eat(c)
    eat(a)
    eat(b)
}

fun swapTwoHandlesViaTempAccepts(): Unit {
    var a = Handle(1)
    var b = Handle(2)
    val tmp = a
    a = b
    b = tmp
    eat(a)
    eat(b)
}

fun ifElseConsumesDisjointLocalsThenDropsRestAccepts(flag: Boolean): Unit {
    val a = Handle(1)
    val b = Handle(2)
    if (flag) {
        eat(a)
    } else {
        eat(b)
    }
}

fun ifElseConsumesDisjointLocalsThenConsumesBothRejectsTwo(flag: Boolean): Unit {
    val a = Handle(1)
    val b = Handle(2)
    if (flag) {
        eat(a)
    } else {
        eat(b)
    }
    eat(a)
    eat(b)
}

fun threeLocalsTwoDoubleMovedOneCleanReportsTwo(): Unit {
    val a = Handle(1)
    val b = Handle(2)
    val c = Handle(3)
    eat(a)
    eat(a)
    eat(b)
    eat(c)
    eat(c)
}

fun reuseTempAfterSwapRejectsOne(): Unit {
    var a = Handle(1)
    var b = Handle(2)
    val tmp = a
    a = b
    b = tmp
    eat(tmp)
}
"#;
    let (shadow, k02) = run_suite(text);
    for clean in [
        "threeLocalsInterleavedBorrowMoveReinitAccepts",
        "swapTwoHandlesViaTempAccepts",
        "ifElseConsumesDisjointLocalsThenDropsRestAccepts",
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
    assert_eq!(
        shadow_of(&shadow, "reuseTempAfterSwapRejectsOne"),
        &ShadowOutcome::Agree { rejected: true }
    );
    assert_eq!(
        k02_of(&k02, "reuseTempAfterSwapRejectsOne"),
        &K02Outcome::AgreeDiagnostics { rejected_count: 1 }
    );
    for two_errs in [
        "ifElseConsumesDisjointLocalsThenConsumesBothRejectsTwo",
        "threeLocalsTwoDoubleMovedOneCleanReportsTwo",
    ] {
        assert_eq!(
            shadow_of(&shadow, two_errs),
            &ShadowOutcome::Agree { rejected: true },
            "shadow mismatch for {two_errs}"
        );
        assert_eq!(
            k02_of(&k02, two_errs),
            &K02Outcome::AgreeDiagnostics { rejected_count: 2 },
            "k02 mismatch for {two_errs}"
        );
    }
}
