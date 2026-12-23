//! ADR-0050 K05/K07（`inout` 独占参数传递、多参无别名组合、同局部 `inout` 双重/混合冲突与
//! 分支内 `inout` 后消费）只读影子契约。
//!
//! 严格维持 ADR-0048 只读边界：验证 `inout` 调用实参 `&h` 的合法组合、同局部双 `&h` 别名冲突、
//! `&h` 与共享 `h` 混用冲突、移出后 `&h` 使用拒绝以及分支 `inout` 后消费在 `kernel_verdicts` 与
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
        .add_source("k05_k07_inout_multi_param.ko", text)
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
fn k05_k07_inout_and_multi_param_shadow_parity() {
    let text = r#"
class Handle(val id: Int) { deinit() {} }
fun eat(own h: Handle): Unit {}
fun touch(inout h: Handle): Unit {}
fun touchTwo(inout a: Handle, inout b: Handle): Unit {}
fun touchAndPeek(inout a: Handle, b: Handle): Unit {}

fun inoutTouchThenConsumeAccepts(): Unit {
    var h = Handle(1)
    touch(&h)
    eat(h)
}

fun inoutTwoDistinctLocalsAccepts(): Unit {
    var a = Handle(1)
    var b = Handle(2)
    touchTwo(&a, &b)
    eat(a)
    eat(b)
}

fun inoutSameLocalTwiceRejects(): Unit {
    var h = Handle(1)
    touchTwo(&h, &h)
    eat(h)
}

fun inoutAndSharedSameLocalRejects(): Unit {
    var h = Handle(1)
    touchAndPeek(&h, h)
    eat(h)
}

fun inoutAfterMoveRejects(): Unit {
    var h = Handle(1)
    eat(h)
    touch(&h)
}

fun inoutInBranchThenConsumeAccepts(flag: Boolean): Unit {
    var h = Handle(1)
    if (flag) {
        touch(&h)
    }
    eat(h)
}
"#;
    let (shadow, k02) = run_suite(text);
    for clean in [
        "inoutTouchThenConsumeAccepts",
        "inoutTwoDistinctLocalsAccepts",
        "inoutInBranchThenConsumeAccepts",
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
        "inoutSameLocalTwiceRejects",
        "inoutAndSharedSameLocalRejects",
        "inoutAfterMoveRejects",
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
