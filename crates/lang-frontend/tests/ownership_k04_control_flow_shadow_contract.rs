//! ADR-0050 K04（if/else、when、提前返回、短路控制流与条件清理）只读影子对照契约。
//!
//! 严格维持 ADR-0048 只读边界：同时验证 `kernel_verdicts` 与 `k02_shadow_compare` 在多块控制流、
//! 条件析构、提前返回与短路求值路径上与前端公开诊断及清理事实完全一致。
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

fn run_k04(text: &str) -> (Vec<ShadowFunction>, Vec<K02ShadowFunction>) {
    let mut sources = SourceMap::new();
    let source = sources.add_source("k04.ko", text).unwrap();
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
fn k04_if_else_symmetric_and_asymmetric_moves_and_cleanup_match_frontend() {
    let symmetric = r#"
class Handle(val id: Int) { deinit() {} }
fun eatHandle(own h: Handle): Unit {}

fun symmetricConsume(flag: Boolean): Unit {
    val h = Handle(1)
    if (flag) {
        eatHandle(h)
    } else {
        eatHandle(h)
    }
}
"#;
    let (shadow, k02) = run_k04(symmetric);
    assert_eq!(
        shadow_of(&shadow, "symmetricConsume"),
        &ShadowOutcome::Agree { rejected: false }
    );
    assert_eq!(
        k02_of(&k02, "symmetricConsume"),
        &K02Outcome::AgreeAcceptedAndCleanup {
            lexical_drops: 0,
            immediate_releases: 0,
        }
    );

    let asymmetric = r#"
class Pure(val id: Int)
class Handle(val id: Int) { deinit() {} }
fun eatPure(own p: Pure): Unit {}
fun eatHandle(own h: Handle): Unit {}

fun asymmetricConsume(flag: Boolean): Unit {
    val h = Handle(1)
    val p = Pure(2)
    if (flag) {
        eatHandle(h)
    } else {
        eatPure(p)
    }
}
"#;
    let (shadow, k02) = run_k04(asymmetric);
    assert_eq!(
        shadow_of(&shadow, "asymmetricConsume"),
        &ShadowOutcome::Agree { rejected: false }
    );
    let asym = k02_of(&k02, "asymmetricConsume");
    assert!(!asym.is_divergence(), "{asym:?}");

    let rejected = r#"
class Handle(val id: Int) { deinit() {} }
fun eatHandle(own h: Handle): Unit {}

fun moveInElseThenUseAfterJoin(flag: Boolean): Unit {
    val h = Handle(1)
    if (flag) {
        val _ = h.id
    } else {
        eatHandle(h)
    }
    eatHandle(h)
}
"#;
    let (shadow, k02) = run_k04(rejected);
    assert_eq!(
        shadow_of(&shadow, "moveInElseThenUseAfterJoin"),
        &ShadowOutcome::Agree { rejected: true }
    );
    assert_eq!(
        k02_of(&k02, "moveInElseThenUseAfterJoin"),
        &K02Outcome::AgreeDiagnostics { rejected_count: 1 }
    );
}

#[test]
fn k04_when_multi_arm_cleanup_and_partial_move_diagnostics_match_frontend() {
    let accepted = r#"
class Handle(val id: Int) { deinit() {} }
fun eat(own h: Handle): Unit {}

fun whenConsumeAllArms(tag: Int): Unit {
    val h = Handle(1)
    when (tag) {
        0 -> eat(h)
        1 -> eat(h)
        else -> eat(h)
    }
}

fun whenKeepAcrossArms(tag: Int): Int {
    val h = Handle(2)
    return when (tag) {
        0 -> h.id
        1 -> h.id + 1
        else -> h.id + 2
    }
}
"#;
    let (shadow, k02) = run_k04(accepted);
    assert_eq!(
        shadow_of(&shadow, "whenConsumeAllArms"),
        &ShadowOutcome::Agree { rejected: false }
    );
    assert_eq!(
        k02_of(&k02, "whenConsumeAllArms"),
        &K02Outcome::AgreeAcceptedAndCleanup {
            lexical_drops: 0,
            immediate_releases: 0,
        }
    );
    assert_eq!(
        shadow_of(&shadow, "whenKeepAcrossArms"),
        &ShadowOutcome::Agree { rejected: false }
    );
    assert_eq!(
        k02_of(&k02, "whenKeepAcrossArms"),
        &K02Outcome::AgreeAcceptedAndCleanup {
            lexical_drops: 1,
            immediate_releases: 0,
        }
    );

    let rejected = r#"
class Handle(val id: Int) { deinit() {} }
fun eat(own h: Handle): Unit {}

fun whenMoveOneArmThenReuse(tag: Int): Unit {
    val h = Handle(1)
    when (tag) {
        0 -> eat(h)
        else -> {}
    }
    eat(h)
}
"#;
    let (shadow, k02) = run_k04(rejected);
    assert_eq!(
        shadow_of(&shadow, "whenMoveOneArmThenReuse"),
        &ShadowOutcome::Agree { rejected: true }
    );
    assert_eq!(
        k02_of(&k02, "whenMoveOneArmThenReuse"),
        &K02Outcome::AgreeDiagnostics { rejected_count: 1 }
    );
}

#[test]
fn k04_early_return_and_short_circuit_paths_match_frontend() {
    let accepted = r#"
class Handle(val id: Int) { deinit() {} }
fun eat(own h: Handle): Unit {}
fun checkAndConsume(own h: Handle): Boolean {
    eat(h)
    return true
}

fun earlyReturnConsumesAndContinues(flag: Boolean): Int {
    val h = Handle(1)
    if (flag) {
        eat(h)
        return 1
    }
    val out = h.id
    eat(h)
    return out
}

fun shortCircuitAndConsumes(flag: Boolean): Boolean {
    val h = Handle(2)
    return flag && checkAndConsume(h)
}
"#;
    let (shadow, k02) = run_k04(accepted);
    for name in ["earlyReturnConsumesAndContinues", "shortCircuitAndConsumes"] {
        assert_eq!(
            shadow_of(&shadow, name),
            &ShadowOutcome::Agree { rejected: false },
            "shadow mismatch for {name}"
        );
        let outcome = k02_of(&k02, name);
        assert!(
            !outcome.is_divergence(),
            "k02 divergence for {name}: {outcome:?}"
        );
    }

    let rejected = r#"
class Handle(val id: Int) { deinit() {} }
fun eat(own h: Handle): Unit {}
fun checkAndConsume(own h: Handle): Boolean {
    eat(h)
    return true
}

fun shortCircuitOrThenReuse(flag: Boolean): Unit {
    val h = Handle(3)
    val _ = flag || checkAndConsume(h)
    eat(h)
}
"#;
    let (shadow, k02) = run_k04(rejected);
    assert_eq!(
        shadow_of(&shadow, "shortCircuitOrThenReuse"),
        &ShadowOutcome::Agree { rejected: true }
    );
    assert_eq!(
        k02_of(&k02, "shortCircuitOrThenReuse"),
        &K02Outcome::AgreeDiagnostics { rejected_count: 1 }
    );
}
