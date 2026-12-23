//! ADR-0050 K05（字段/分量/借用返回）、K06（循环回边与跨轮恢复）与 K07（闭包捕获与逃逸）只读影子对照契约。
//!
//! 严格维持 ADR-0048 只读边界：同时验证 `kernel_verdicts` 与 `k02_shadow_compare` 在 K05/K06/K07
//! 核心场景下与前端公开诊断及清理事实完全一致。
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
    let source = sources.add_source("k05_k06_k07.ko", text).unwrap();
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
fn k05_field_disjoint_borrows_partial_move_and_return_origin_match_frontend() {
    let accepted = r#"
class Item(val id: Int)
class Pair(var left: Item, var right: Item)
fun touchTwo(inout a: Item, inout b: Item): Unit {}
fun pickLeft(borrow p: Pair, borrow other: Item): borrow Item from p = p.left

fun disjointFieldInout(): Unit {
    var p = Pair(Item(1), Item(2))
    touchTwo(&p.left, &p.right)
}
"#;
    let (shadow, k02) = run_suite(accepted);
    for name in ["pickLeft", "disjointFieldInout"] {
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
class Item(val id: Int)
class Pair(var left: Item, var right: Item)
fun touchTwo(inout a: Item, inout b: Item): Unit {}
fun eat(own i: Item): Unit {}

fun sameFieldDoubleInout(): Unit {
    var p = Pair(Item(1), Item(2))
    touchTwo(&p.left, &p.left)
}

fun partialFieldMoveRejected(): Unit {
    val p = Pair(Item(1), Item(2))
    eat(p.left)
}

fun wrongOriginReturn(borrow a: Item, borrow b: Item): borrow Item from a = b
"#;
    let (shadow, k02) = run_suite(rejected);
    for name in [
        "sameFieldDoubleInout",
        "partialFieldMoveRejected",
        "wrongOriginReturn",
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
fn k06_while_loop_reinit_and_cross_iteration_move_match_frontend() {
    let accepted = r#"
class Handle(val id: Int) { deinit() {} }
fun eat(own h: Handle): Unit {}

fun loopMoveThenReinit(cond: Boolean): Unit {
    var h = Handle(1)
    while (cond) {
        eat(h)
        h = Handle(2)
    }
}
"#;
    let (shadow, k02) = run_suite(accepted);
    assert_eq!(
        shadow_of(&shadow, "loopMoveThenReinit"),
        &ShadowOutcome::Agree { rejected: false }
    );
    let outcome = k02_of(&k02, "loopMoveThenReinit");
    assert!(!outcome.is_divergence(), "{outcome:?}");

    let rejected = r#"
class Handle(val id: Int) { deinit() {} }
fun eat(own h: Handle): Unit {}

fun loopMoveWithoutReinit(cond: Boolean): Unit {
    val h = Handle(1)
    while (cond) {
        eat(h)
    }
}
"#;
    let (shadow, k02) = run_suite(rejected);
    assert_eq!(
        shadow_of(&shadow, "loopMoveWithoutReinit"),
        &ShadowOutcome::Agree { rejected: true }
    );
    assert_eq!(
        k02_of(&k02, "loopMoveWithoutReinit"),
        &K02Outcome::AgreeDiagnostics { rejected_count: 1 }
    );
}

#[test]
fn k07_closure_capture_escape_and_owned_capture_rules_match_frontend() {
    let rejected = r#"
class Handle(val id: Int) { deinit() {} }
fun eat(own h: Handle): Unit {}
fun runMove(own f: move () -> Int): Int = f()

fun escapingBorrowClosure(): () -> Int {
    val h = Handle(1)
    val f: () -> Int = { h.id }
    return f
}

fun illegalOwnedCaptureFromBorrow(borrow h: Handle): Int {
    return runMove(move { h.id })
}

fun moveRootAfterNonMoveClosureCapture(): Int {
    val h = Handle(2)
    val f: () -> Int = { h.id }
    eat(h)
    return f()
}
"#;
    let (shadow, k02) = run_suite(rejected);
    for name in [
        "escapingBorrowClosure",
        "illegalOwnedCaptureFromBorrow",
        "moveRootAfterNonMoveClosureCapture",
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
