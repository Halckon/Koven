//! ADR-0050 K05/K07（多臂 `when` 重初始化、`own` 参数跨分支交接与共享参数嵌套读取）
//! 只读影子契约。
//!
//! 严格维持 ADR-0048 只读边界：验证 `when` 全臂重初始化 vs 单臂遗漏、`own` 形参全分支消费
//! vs 单分支消费后复用、双 `own` 形参交叉分支消费与共享参数深层读取在 `kernel_verdicts`
//! 与 `k02_shadow_compare` 上与前端 100% 一致。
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
        .add_source("k05_k07_multi_branch_reinit_param_handoff.ko", text)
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
fn k05_k07_multi_branch_reinit_and_param_handoff_shadow_parity() {
    let text = r#"
class Handle(val id: Int) { deinit() {} }
fun eat(own h: Handle): Unit {}
fun peek(h: Handle): Int { return h.id }

fun whenAllArmsReinitAllowsPostWhenConsumeAccepts(tag: Int): Unit {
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
        else -> {
            eat(h)
            h = Handle(4)
        }
    }
    eat(h)
}

fun whenOneArmMissesReinitRejectsPostWhenConsume(tag: Int): Unit {
    var h = Handle(1)
    when (tag) {
        0 -> {
            eat(h)
            h = Handle(2)
        }
        1 -> {
            eat(h)
        }
        else -> {
            eat(h)
            h = Handle(4)
        }
    }
    eat(h)
}

fun ownParamConsumedInAllBranchesAccepts(flag: Boolean, own h: Handle): Unit {
    if (flag) {
        eat(h)
    } else {
        eat(h)
    }
}

fun ownParamConsumedInOneBranchThenReusedRejects(flag: Boolean, own h: Handle): Unit {
    if (flag) {
        eat(h)
    }
    eat(h)
}

fun twoOwnParamsCrossBranchConsumeAccepts(flag: Boolean, own a: Handle, own b: Handle): Unit {
    if (flag) {
        eat(a)
        eat(b)
    } else {
        eat(b)
        eat(a)
    }
}

fun sharedParamReadAcrossNestedIfAccepts(a: Boolean, b: Boolean, h: Handle): Int {
    if (a) {
        if (b) {
            return peek(h)
        } else {
            return h.id
        }
    }
    return peek(h)
}
"#;
    let (shadow, k02) = run_suite(text);
    for clean in [
        "whenAllArmsReinitAllowsPostWhenConsumeAccepts",
        "ownParamConsumedInAllBranchesAccepts",
        "twoOwnParamsCrossBranchConsumeAccepts",
        "sharedParamReadAcrossNestedIfAccepts",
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
        "whenOneArmMissesReinitRejectsPostWhenConsume",
        "ownParamConsumedInOneBranchThenReusedRejects",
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
