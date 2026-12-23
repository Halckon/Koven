//! ADR-0050 K06（循环重初始化、混合 LexicalResource/PureMoveOnly 清理与循环内借用）只读影子契约。
//!
//! 严格维持 ADR-0048 只读边界：验证 `while`/`for`/`loop` 中跨分支条件重初始化、
//! `continue`/`break` 与重初始化交错、以及 `LexicalResource` + `PureMoveOnly` 混合资源
//! 在主判定（`kernel_verdicts`）与全诊断明细（`k02_shadow_compare`）上与前端 100% 对齐。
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
        .add_source("k06_reinit_mixed_cleanup.ko", text)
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
fn k06_loop_conditional_reinit_and_continue_parity() {
    let text = r#"
class Handle(val id: Int) { deinit() {} }
fun eat(own h: Handle): Unit {}

fun whileReinitEveryIterationAccepts(cond: Boolean): Unit {
    var h = Handle(1)
    while (cond) {
        eat(h)
        h = Handle(2)
    }
    eat(h)
}

fun whileConditionalReinitOneArmMissingRejects(cond: Boolean, flag: Boolean): Unit {
    var h = Handle(1)
    while (cond) {
        if (flag) {
            eat(h)
            h = Handle(2)
        } else {
            eat(h)
        }
    }
}

fun whileConditionalReinitBothArmsAccepts(cond: Boolean, flag: Boolean): Unit {
    var h = Handle(1)
    while (cond) {
        if (flag) {
            eat(h)
            h = Handle(2)
        } else {
            eat(h)
            h = Handle(3)
        }
    }
    eat(h)
}

fun forLoopContinueAfterReinitAccepts(flag: Boolean): Unit {
    var h = Handle(1)
    for (i in 0..<3) {
        if (flag) {
            eat(h)
            h = Handle(2)
            continue
        }
        eat(h)
        h = Handle(3)
    }
    eat(h)
}

fun forLoopContinueBeforeReinitRejects(flag: Boolean): Unit {
    var h = Handle(1)
    for (i in 0..<3) {
        if (flag) {
            eat(h)
            continue
        }
        h = Handle(2)
    }
}
"#;
    let (shadow, k02) = run_suite(text);
    for clean in [
        "whileReinitEveryIterationAccepts",
        "whileConditionalReinitBothArmsAccepts",
        "forLoopContinueAfterReinitAccepts",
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
    for rejected in [
        "whileConditionalReinitOneArmMissingRejects",
        "forLoopContinueBeforeReinitRejects",
    ] {
        assert_eq!(
            shadow_of(&shadow, rejected),
            &ShadowOutcome::Agree { rejected: true },
            "shadow mismatch for {rejected}"
        );
        assert_eq!(
            k02_of(&k02, rejected),
            &K02Outcome::AgreeDiagnostics { rejected_count: 1 },
            "k02 mismatch for {rejected}"
        );
    }
}

#[test]
fn k06_mixed_lexical_and_pure_move_cleanup_plus_loop_borrows_parity() {
    let text = r#"
class Handle(val id: Int) { deinit() {} }
class Token(val code: Int)
fun eatHandle(own h: Handle): Unit {}
fun eatToken(own t: Token): Unit {}
fun peekHandle(borrow h: Handle): Int { return h.id }
fun touchHandle(inout h: Handle): Unit {}

fun mixedLexicalReinitAndPureMoveLeakRejects(cond: Boolean): Unit {
    var h = Handle(1)
    val t = Token(7)
    while (cond) {
        eatHandle(h)
        h = Handle(2)
        eatToken(t)
    }
}

fun mixedLexicalAndPureMoveBothReinitAndBreakAccepts(flag: Boolean): Unit {
    var h = Handle(1)
    var t = Token(7)
    loop {
        if (flag) {
            eatHandle(h)
            eatToken(t)
            break
        }
        eatHandle(h)
        h = Handle(2)
        eatToken(t)
        t = Token(8)
    }
}

fun loopBreakAfterMoveAndPostLoopUseRejects(flag: Boolean): Unit {
    val h = Handle(1)
    loop {
        if (flag) {
            eatHandle(h)
            break
        }
    }
    eatHandle(h)
}

fun whileBorrowsAndPostLoopMoveAccepts(cond: Boolean): Unit {
    var h = Handle(1)
    while (cond) {
        peekHandle(h)
        touchHandle(&h)
    }
    eatHandle(h)
}
"#;
    let (shadow, k02) = run_suite(text);
    for clean in [
        "mixedLexicalAndPureMoveBothReinitAndBreakAccepts",
        "whileBorrowsAndPostLoopMoveAccepts",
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
    for rejected in [
        "mixedLexicalReinitAndPureMoveLeakRejects",
        "loopBreakAfterMoveAndPostLoopUseRejects",
    ] {
        assert_eq!(
            shadow_of(&shadow, rejected),
            &ShadowOutcome::Agree { rejected: true },
            "shadow mismatch for {rejected}"
        );
        assert_eq!(
            k02_of(&k02, rejected),
            &K02Outcome::AgreeDiagnostics { rejected_count: 1 },
            "k02 mismatch for {rejected}"
        );
    }
}
