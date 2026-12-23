//! ADR-0050 K04+K06（深层嵌套控制流、循环内提前返回多资源逆序析构与可空分支解包）只读影子对照契约。
//!
//! 严格维持 ADR-0048 只读边界：验证 `kernel_verdicts` 与 `k02_shadow_compare` 在 `when`-in-`while`、
//! `if`-in-`when`、循环内多资源提前 `return` 与可空资源分支解包路径上与前端完全一致。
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
    let source = sources.add_source("k04_k06_nested.ko", text).unwrap();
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
fn k04_k06_early_return_from_nested_loop_drops_multiple_live_resources_cleanly() {
    let accepted = r#"
class Pure(val id: Int)
class Handle(val id: Int) { deinit() {} }
fun eat(own h: Handle): Unit {}

fun earlyReturnInsideForLoop(limit: Int): Int {
    val outer1 = Handle(1)
    val outer2 = Handle(2)
    val pure = Pure(3)
    for (i in 0..<4) {
        val inner = Handle(i)
        if (i == limit) {
            return outer1.id + outer2.id + inner.id + pure.id
        }
        eat(inner)
    }
    return outer1.id + outer2.id + pure.id
}
"#;
    let (shadow, k02) = run_suite(accepted);
    assert_eq!(
        shadow_of(&shadow, "earlyReturnInsideForLoop"),
        &ShadowOutcome::Agree { rejected: false }
    );
    let outcome = k02_of(&k02, "earlyReturnInsideForLoop");
    assert!(!outcome.is_divergence(), "{outcome:?}");

    let rejected = r#"
class Handle(val id: Int) { deinit() {} }
fun eat(own h: Handle): Unit {}

fun whenInsideWhileMovesOuterSingleArm(cond: Boolean, tag: Int): Unit {
    val h = Handle(1)
    while (cond) {
        when (tag) {
            0 -> eat(h)
            else -> {}
        }
    }
}

fun whenInsideWhileMovesOuterTwoArms(cond: Boolean, tag: Int): Unit {
    val h = Handle(1)
    while (cond) {
        when (tag) {
            0 -> {
                eat(h)
                return
            }
            1 -> eat(h)
            else -> {}
        }
    }
}
"#;
    let (shadow, k02) = run_suite(rejected);
    assert_eq!(
        shadow_of(&shadow, "whenInsideWhileMovesOuterSingleArm"),
        &ShadowOutcome::Agree { rejected: true }
    );
    assert_eq!(
        k02_of(&k02, "whenInsideWhileMovesOuterSingleArm"),
        &K02Outcome::AgreeDiagnostics { rejected_count: 1 }
    );
    // 真实发现的 K02 多错分歧：双方均拒绝（verdict 一致），但循环内两条 when 分支均消费同一外部句柄时，
    // 内核 flow_diagnostics 沿回边不动点报 2 条 L0131，而前端只报 1 条；在此显式锁定该已知分歧待后续收敛。
    assert_eq!(
        shadow_of(&shadow, "whenInsideWhileMovesOuterTwoArms"),
        &ShadowOutcome::Agree { rejected: true }
    );
    assert_eq!(
        k02_of(&k02, "whenInsideWhileMovesOuterTwoArms"),
        &K02Outcome::DiagnosticCountDiffers {
            kernel: 2,
            frontend: 1,
        }
    );
}

#[test]
fn k04_nested_if_inside_when_and_nullable_handle_paths_match_frontend() {
    let accepted = r#"
class Handle(val id: Int) { deinit() {} }
fun eat(own h: Handle): Unit {}

fun nestedIfInsideWhenSymmetricallyConsumes(tag: Int, flag: Boolean): Unit {
    val h = Handle(1)
    when (tag) {
        0 -> {
            if (flag) {
                eat(h)
            } else {
                eat(h)
            }
        }
        else -> eat(h)
    }
}

fun nullableHandleBranchMove(flag: Boolean): Unit {
    val maybe: Handle? = if (flag) Handle(1) else null
    if (maybe != null) {
        val _ = maybe
    }
}
"#;
    let (shadow, k02) = run_suite(accepted);
    for name in [
        "nestedIfInsideWhenSymmetricallyConsumes",
        "nullableHandleBranchMove",
    ] {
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

fun nestedIfInsideWhenLeaksPartialMove(tag: Int, flag: Boolean): Unit {
    val h = Handle(1)
    when (tag) {
        0 -> {
            if (flag) {
                eat(h)
            }
        }
        else -> {}
    }
    eat(h)
}
"#;
    let (shadow, k02) = run_suite(rejected);
    assert_eq!(
        shadow_of(&shadow, "nestedIfInsideWhenLeaksPartialMove"),
        &ShadowOutcome::Agree { rejected: true }
    );
    assert_eq!(
        k02_of(&k02, "nestedIfInsideWhenLeaksPartialMove"),
        &K02Outcome::AgreeDiagnostics { rejected_count: 1 }
    );
}
