//! ADR-0050 K07（`move` 快照闭包、独占/共享捕获冲突、同步结束释放与显式投影边界）只读影子对照契约。
//!
//! 严格维持 ADR-0048 只读边界：同时验证 `kernel_verdicts` 与 `k02_shadow_compare` 在 K07 闭包与
//! 捕获生命周期场景下与前端公开诊断及清理事实完全一致，并锁定已知投影边界不产生分歧。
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

fn run_k07(text: &str) -> (Vec<ShadowFunction>, Vec<K02ShadowFunction>) {
    let mut sources = SourceMap::new();
    let source = sources.add_source("k07_ext.ko", text).unwrap();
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
fn k07_move_snapshot_accepted_and_consumed_root_rejection_match_frontend() {
    let accepted = r#"
class Handle(val id: Int) { deinit() {} }
fun read(x: Int): Unit {}

fun readonlyMoveSnapshotInvokedTwice(): Unit {
    val h = Handle(7)
    val f: move () -> Unit = move { read(h.id) }
    f()
    f()
}

fun moveSnapshotReturnedAsOwned(): move () -> Int {
    val h = Handle(9)
    return move { h.id }
}
"#;
    let (shadow, k02) = run_k07(accepted);
    for name in [
        "readonlyMoveSnapshotInvokedTwice",
        "moveSnapshotReturnedAsOwned",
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
fun keep(own f: move () -> Unit): Unit {}
fun eat(own h: Handle): Unit {}

fun moveRootAfterMoveSnapshotConsumedIt(): Unit {
    val h = Handle(2)
    keep(move { val _ = h.id })
    eat(h)
}
"#;
    let (shadow, k02) = run_k07(rejected);
    assert_eq!(
        shadow_of(&shadow, "moveRootAfterMoveSnapshotConsumedIt"),
        &ShadowOutcome::Agree { rejected: true }
    );
    assert_eq!(
        k02_of(&k02, "moveRootAfterMoveSnapshotConsumedIt"),
        &K02Outcome::AgreeDiagnostics { rejected_count: 1 }
    );
}

#[test]
fn k07_exclusive_and_shared_capture_lifecycle_and_conflicts_match_frontend() {
    let accepted = r#"
fun invoke(action: () -> Unit): Unit { action() }

fun exclusiveCaptureEndsAfterDirectCall(): Int {
    var n = 1
    val update: () -> Unit = { n = n + 1 }
    update()
    return n
}

fun exclusiveCaptureEndsAfterSyncCall(): Int {
    var n = 1
    invoke({ n = n + 1 })
    return n
}

fun exclusiveCaptureEndsOnIfWithoutFutureUse(flag: Boolean): Int {
    var n = 1
    val f: () -> Unit = { n = 2 }
    if (flag) {
        f()
    }
    return n
}
"#;
    let (shadow, k02) = run_k07(accepted);
    for name in [
        "exclusiveCaptureEndsAfterDirectCall",
        "exclusiveCaptureEndsAfterSyncCall",
        "exclusiveCaptureEndsOnIfWithoutFutureUse",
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
fun sharedThenExclusiveCaptureConflict(): Int {
    var n = 1
    val read: () -> Int = { n }
    val write: () -> Unit = { n = 2 }
    return read()
}

fun liveExclusiveCaptureBlocksOuterRead(): Int {
    var n = 1
    val update: () -> Unit = { n = 2 }
    val seen = n
    update()
    return seen
}

fun liveExclusiveCaptureBlocksOuterWrite(): Unit {
    var n = 1
    val update: () -> Unit = { n = 2 }
    n = 3
    update()
}
"#;
    let (shadow, k02) = run_k07(rejected);
    for name in [
        "sharedThenExclusiveCaptureConflict",
        "liveExclusiveCaptureBlocksOuterRead",
        "liveExclusiveCaptureBlocksOuterWrite",
    ] {
        assert_eq!(
            shadow_of(&shadow, name),
            &ShadowOutcome::Agree { rejected: true },
            "shadow mismatch for {name}"
        );
        let outcome = k02_of(&k02, name);
        assert!(
            !outcome.is_divergence(),
            "k02 divergence for {name}: {outcome:?}"
        );
    }
}

#[test]
fn k07_explicit_projection_boundaries_stay_out_of_scope_without_divergence() {
    let boundary = r#"
class Handle(val id: Int) { deinit() {} }
fun keep(own f: move () -> Unit): Unit {}
fun bump(inout h: Handle): Unit {}

fun moveSnapshotRejectsMutatingCapturedVar(): Unit {
    var h = Handle(1)
    keep(move {
        val _ = h.id
        bump(&h)
    })
}

fun nestedForwardingEscapesExclusiveCapture(): () -> Unit {
    var n = 1
    val update: () -> Unit = { n = 2 }
    val forward: () -> () -> Unit = { update }
    return forward()
}

fun branchEntryReleasesExclusiveEnv(flag: Boolean): Int {
    var n = 1
    val edit: () -> Unit = { n = 2 }
    if (flag) {
        edit()
    } else {
        return n
    }
    return n
}
"#;
    let (shadow, k02) = run_k07(boundary);
    for name in [
        "moveSnapshotRejectsMutatingCapturedVar",
        "nestedForwardingEscapesExclusiveCapture",
        "branchEntryReleasesExclusiveEnv",
    ] {
        assert!(
            matches!(shadow_of(&shadow, name), ShadowOutcome::OutOfScope { .. }),
            "expected OutOfScope boundary for {name}, got {:?}",
            shadow_of(&shadow, name)
        );
        assert!(
            !k02_of(&k02, name).is_divergence(),
            "unexpected k02 divergence for {name}: {:?}",
            k02_of(&k02, name)
        );
    }
}
