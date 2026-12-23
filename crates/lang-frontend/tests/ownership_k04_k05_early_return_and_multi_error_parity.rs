//! ADR-0050 K04/K05（早退分支清理、多局部多错误源码排序与 `when` 多臂条件重初始化）只读影子契约。
//!
//! 严格维持 ADR-0048 只读边界：验证早退分支析构/消费、多局部双移出诊断条数与顺序、
//! 分支后连续复用报错以及 `when` 三臂部分消费与全臂重初始化在 `kernel_verdicts` 与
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
        .add_source("k04_k05_early_return_multi_error.ko", text)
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
fn k04_k05_early_return_cleanup_and_when_reinit_shadow_parity() {
    let text = r#"
class Handle(val id: Int) { deinit() {} }
fun eat(own h: Handle): Unit {}

fun earlyReturnDropsOuterThenMainConsumesAccepts(flag: Boolean): Unit {
    val h = Handle(1)
    if (flag) {
        return
    }
    eat(h)
}

fun earlyReturnConsumesAndFallthroughConsumesAccepts(flag: Boolean): Unit {
    val h = Handle(1)
    if (flag) {
        eat(h)
        return
    }
    eat(h)
}

fun whenAllArmsReinitAllowsPostUseAccepts(tag: Int): Unit {
    var h = Handle(1)
    when (tag) {
        0 -> {
            eat(h)
            h = Handle(2)
        }
        1 -> {
            eat(h)
            h = Handle(3)
        }
        else -> {}
    }
    eat(h)
}

fun whenTwoArmsConsumeOneFallsThroughRejectsPostUse(tag: Int): Unit {
    val h = Handle(1)
    when (tag) {
        0 -> eat(h)
        1 -> eat(h)
        else -> {}
    }
    eat(h)
}

fun twoDistinctLocalsBothDoubleMovedReportsTwoParity(): Unit {
    val a = Handle(1)
    val b = Handle(2)
    eat(a)
    eat(a)
    eat(b)
    eat(b)
}

fun branchMoveThenTwoSubsequentUsesReportsBothParity(flag: Boolean): Unit {
    val h = Handle(1)
    if (flag) {
        eat(h)
    }
    eat(h)
    eat(h)
}
"#;
    let (shadow, k02) = run_suite(text);
    for clean in [
        "earlyReturnDropsOuterThenMainConsumesAccepts",
        "earlyReturnConsumesAndFallthroughConsumesAccepts",
        "whenAllArmsReinitAllowsPostUseAccepts",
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
        shadow_of(&shadow, "whenTwoArmsConsumeOneFallsThroughRejectsPostUse"),
        &ShadowOutcome::Agree { rejected: true }
    );
    assert_eq!(
        k02_of(&k02, "whenTwoArmsConsumeOneFallsThroughRejectsPostUse"),
        &K02Outcome::AgreeDiagnostics { rejected_count: 1 }
    );
    for two_errs in [
        "twoDistinctLocalsBothDoubleMovedReportsTwoParity",
        "branchMoveThenTwoSubsequentUsesReportsBothParity",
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
