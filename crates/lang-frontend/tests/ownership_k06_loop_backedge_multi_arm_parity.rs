//! ADR-0050 K06（循环回边多分支移出与提前返回/只读臂共存时的多错误一致收敛）只读影子契约。
//!
//! 严格维持 ADR-0048 只读边界：验证 `flow_diagnostics_with_quiet` 的循环回边去重逻辑在
//! `when`-in-`while` 双臂移出、只读早退臂+移出重复臂、双重复臂移出以及循环后复用场景下，
//! 与前端公开诊断的条数、主区间与次级标签完全一致。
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
    let source = sources.add_source("k06_backedge_parity.ko", text).unwrap();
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
fn k06_loop_backedge_multi_arm_moves_and_early_return_arms_match_frontend() {
    let text = r#"
class Handle(val id: Int) { deinit() {} }
fun eat(own h: Handle): Unit {}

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

fun whileReadReturnArmAndMoveRepeatingArm(cond: Boolean, flag: Boolean): Int {
    val h = Handle(1)
    while (cond) {
        if (flag) {
            return h.id
        } else {
            eat(h)
        }
    }
    return 0
}

fun whileTwoRepeatingArmsBothMove(cond: Boolean, flag: Boolean): Unit {
    val h = Handle(1)
    while (cond) {
        if (flag) {
            eat(h)
        } else {
            eat(h)
        }
    }
}

fun whileMoveAndPostLoopReuseBothReported(cond: Boolean): Unit {
    val h = Handle(1)
    while (cond) {
        eat(h)
    }
    eat(h)
}
"#;
    let (shadow, k02) = run_suite(text);
    for name in [
        "whenInsideWhileMovesOuterTwoArms",
        "whileReadReturnArmAndMoveRepeatingArm",
        "whileTwoRepeatingArmsBothMove",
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
    assert_eq!(
        shadow_of(&shadow, "whileMoveAndPostLoopReuseBothReported"),
        &ShadowOutcome::Agree { rejected: true }
    );
    assert_eq!(
        k02_of(&k02, "whileMoveAndPostLoopReuseBothReported"),
        &K02Outcome::AgreeDiagnostics { rejected_count: 2 }
    );
}

#[test]
fn k06_loop_backedge_two_locals_for_loop_continue_and_nested_loops_match_frontend() {
    let text = r#"
class Handle(val id: Int) { deinit() {} }
fun eat(own h: Handle): Unit {}

fun whileTwoDistinctLocalsMovedInMultiArms(cond: Boolean, tag: Int): Unit {
    val a = Handle(1)
    val b = Handle(2)
    while (cond) {
        when (tag) {
            0 -> {
                eat(a)
                return
            }
            1 -> eat(a)
            2 -> {
                eat(b)
                return
            }
            else -> eat(b)
        }
    }
}

fun forLoopTwoArmsMoveSameHandle(flag: Boolean): Unit {
    val h = Handle(1)
    for (i in 0..<3) {
        if (flag) {
            eat(h)
        } else {
            eat(h)
        }
    }
}

fun loopContinueAndEarlyReturnArmsMoveSameHandle(flag: Boolean, stop: Boolean): Unit {
    val h = Handle(1)
    loop {
        if (stop) {
            eat(h)
            return
        }
        if (flag) {
            eat(h)
            continue
        }
        break
    }
}

fun forwardDoubleMoveInsideWhilePreservesFirstPassError(cond: Boolean): Unit {
    val h = Handle(1)
    while (cond) {
        eat(h)
        eat(h)
    }
}

fun nestedWhileInnerMultiArmMovesOuterHandle(a: Boolean, b: Boolean, tag: Int): Unit {
    val h = Handle(1)
    while (a) {
        while (b) {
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
}
"#;
    let (shadow, k02) = run_suite(text);
    assert_eq!(
        shadow_of(&shadow, "whileTwoDistinctLocalsMovedInMultiArms"),
        &ShadowOutcome::Agree { rejected: true }
    );
    assert_eq!(
        k02_of(&k02, "whileTwoDistinctLocalsMovedInMultiArms"),
        &K02Outcome::AgreeDiagnostics { rejected_count: 2 }
    );
    for name in [
        "forLoopTwoArmsMoveSameHandle",
        "loopContinueAndEarlyReturnArmsMoveSameHandle",
        "nestedWhileInnerMultiArmMovesOuterHandle",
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
    assert_eq!(
        shadow_of(
            &shadow,
            "forwardDoubleMoveInsideWhilePreservesFirstPassError"
        ),
        &ShadowOutcome::Agree { rejected: true }
    );
    assert_eq!(
        k02_of(&k02, "forwardDoubleMoveInsideWhilePreservesFirstPassError"),
        &K02Outcome::AgreeDiagnostics { rejected_count: 1 }
    );
}
