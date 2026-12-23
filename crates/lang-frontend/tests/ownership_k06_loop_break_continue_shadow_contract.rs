//! ADR-0050 K06（`loop`/`for`/`while`、`break`/`continue`、嵌套循环与循环回边独占捕获）只读影子对照契约。
//!
//! 严格维持 ADR-0048 只读边界：同时验证 `kernel_verdicts` 与 `k02_shadow_compare` 在复杂循环控制流、
//! 提前跳出与续行路径上的接受/拒绝判定、诊断顺序及清理计划与前端完全一致。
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

fn run_k06(text: &str) -> (Vec<ShadowFunction>, Vec<K02ShadowFunction>) {
    let mut sources = SourceMap::new();
    let source = sources.add_source("k06_ext.ko", text).unwrap();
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
fn k06_loop_break_and_continue_move_reinit_match_frontend() {
    let accepted = r#"
class Handle(val id: Int) { deinit() {} }
fun eat(own h: Handle): Unit {}

fun loopBreakConsumesOnce(): Unit {
    val h = Handle(1)
    loop {
        eat(h)
        break
    }
}

fun loopContinueReinitBeforeBackedge(flag: Boolean): Unit {
    var h = Handle(1)
    while (flag) {
        eat(h)
        h = Handle(2)
        if (flag) {
            continue
        }
        break
    }
}

fun forRangeReinitEachStep(): Unit {
    var h = Handle(1)
    for (i in 0..<3) {
        eat(h)
        h = Handle(i)
    }
}
"#;
    let (shadow, k02) = run_k06(accepted);
    for name in [
        "loopBreakConsumesOnce",
        "loopContinueReinitBeforeBackedge",
        "forRangeReinitEachStep",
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

fun continueWithoutReinit(flag: Boolean): Unit {
    var h = Handle(1)
    while (flag) {
        eat(h)
        if (flag) {
            continue
        }
        h = Handle(2)
    }
}

fun moveBeforeBreakThenUseAfterLoop(flag: Boolean): Unit {
    val h = Handle(1)
    loop {
        if (flag) {
            eat(h)
            break
        }
        break
    }
    eat(h)
}

fun forRangeMoveWithoutReinit(): Unit {
    val h = Handle(1)
    for (i in 0..<3) {
        eat(h)
    }
}
"#;
    let (shadow, k02) = run_k06(rejected);
    for name in [
        "continueWithoutReinit",
        "moveBeforeBreakThenUseAfterLoop",
        "forRangeMoveWithoutReinit",
    ] {
        assert_eq!(
            shadow_of(&shadow, name),
            &ShadowOutcome::Agree { rejected: true },
            "shadow mismatch for {name}"
        );
        assert_eq!(
            k02_of(&k02, name),
            &K02Outcome::AgreeDiagnostics { rejected_count: 1 },
            "k02 mismatch for {name}"
        );
    }
}

#[test]
fn k06_nested_loops_and_inner_scoped_handles_match_frontend() {
    let accepted = r#"
class Handle(val id: Int) { deinit() {} }
fun eat(own h: Handle): Unit {}

fun nestedLoopsReinitOuterAndDropInner(a: Boolean, b: Boolean): Unit {
    var outer = Handle(1)
    while (a) {
        val inner = Handle(2)
        while (b) {
            val _ = inner.id
            break
        }
        eat(outer)
        outer = Handle(3)
    }
}
"#;
    let (shadow, k02) = run_k06(accepted);
    assert_eq!(
        shadow_of(&shadow, "nestedLoopsReinitOuterAndDropInner"),
        &ShadowOutcome::Agree { rejected: false }
    );
    let outcome = k02_of(&k02, "nestedLoopsReinitOuterAndDropInner");
    assert!(!outcome.is_divergence(), "{outcome:?}");

    let rejected = r#"
class Handle(val id: Int) { deinit() {} }
fun eat(own h: Handle): Unit {}

fun nestedLoopConsumesOuterWithoutReinit(a: Boolean, b: Boolean): Unit {
    val outer = Handle(1)
    while (a) {
        while (b) {
            eat(outer)
        }
    }
}
"#;
    let (shadow, k02) = run_k06(rejected);
    assert_eq!(
        shadow_of(&shadow, "nestedLoopConsumesOuterWithoutReinit"),
        &ShadowOutcome::Agree { rejected: true }
    );
    assert_eq!(
        k02_of(&k02, "nestedLoopConsumesOuterWithoutReinit"),
        &K02Outcome::AgreeDiagnostics { rejected_count: 1 }
    );
}

#[test]
fn k06_loop_carried_exclusive_closure_and_exit_release_match_frontend() {
    let accepted = r#"
fun exclusiveCaptureEndsOnWhileExit(flag: Boolean): Int {
    var n = 1
    val f: () -> Unit = { n = 2 }
    while (flag) {
        f()
    }
    return n
}

fun exclusiveCaptureEndsOnForExit(): Int {
    var n = 1
    val f: () -> Unit = { n = 2 }
    for (i in 0..<2) {
        f()
    }
    return n
}

fun exclusiveCaptureEndsOnLoopBreak(flag: Boolean): Int {
    var n = 1
    val f: () -> Unit = { n = 2 }
    loop {
        f()
        if (flag) {
            break
        }
    }
    return n
}
"#;
    let (shadow, k02) = run_k06(accepted);
    for name in [
        "exclusiveCaptureEndsOnWhileExit",
        "exclusiveCaptureEndsOnForExit",
        "exclusiveCaptureEndsOnLoopBreak",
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

    // 循环体内声明的闭包局部当前显式落入投影边界外（不得产生分歧）。
    let loop_local_closure = r#"
fun localExclusiveCaptureInsideLoopBody(flag: Boolean): Int {
    var n = 1
    while (flag) {
        val f: () -> Unit = { n = 2 }
        f()
        val _ = n
    }
    return n
}
"#;
    let (shadow, k02) = run_k06(loop_local_closure);
    assert!(
        matches!(
            shadow_of(&shadow, "localExclusiveCaptureInsideLoopBody"),
            ShadowOutcome::OutOfScope { .. }
        ),
        "{:?}",
        shadow_of(&shadow, "localExclusiveCaptureInsideLoopBody")
    );
    assert!(!k02_of(&k02, "localExclusiveCaptureInsideLoopBody").is_divergence());

    // 跨循环重绑独占闭包属于前端 L0164 暂不支持（双方均归类为 FrontendUnsupported，零分歧）。
    let unsupported = r#"
fun read(n: Int): Unit {}

fun loopCarriedReboundExclusiveClosureUnsupported(flag: Boolean): Unit {
    var n = 1
    var f: () -> Unit = {}
    while (flag) {
        read(n)
        f()
        f = { n = 2 }
    }
}
"#;
    let (shadow, k02) = run_k06(unsupported);
    assert_eq!(
        shadow_of(&shadow, "loopCarriedReboundExclusiveClosureUnsupported"),
        &ShadowOutcome::FrontendUnsupported
    );
    assert_eq!(
        k02_of(&k02, "loopCarriedReboundExclusiveClosureUnsupported"),
        &K02Outcome::FrontendUnsupported
    );

    // 循环体内在独占闭包仍存活时直接读捕获源（闭包在循环后仍有调用），双方一致拒绝。
    let rejected = r#"
fun read(n: Int): Unit {}

fun liveExclusiveClosureConflictsWithReadInLoop(flag: Boolean): Unit {
    var n = 1
    val f: () -> Unit = { n = 2 }
    while (flag) {
        read(n)
    }
    f()
}
"#;
    let (shadow, k02) = run_k06(rejected);
    assert_eq!(
        shadow_of(&shadow, "liveExclusiveClosureConflictsWithReadInLoop"),
        &ShadowOutcome::Agree { rejected: true }
    );
    let outcome = k02_of(&k02, "liveExclusiveClosureConflictsWithReadInLoop");
    assert!(!outcome.is_divergence(), "{outcome:?}");
}
