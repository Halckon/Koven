//! ADR-0050 K03（共享借用、独占借用、inout、借用局部与两阶段接收者）只读影子对照契约。
//!
//! 严格维持 ADR-0048 只读边界：同时验证 `kernel_verdicts`（首错/接受一致）与
//! `k02_shadow_compare`（多错顺序、完整主区间、冲突来源/先前移动次级标签及公开清理事实一致）。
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

fn run_k03(text: &str) -> (Vec<ShadowFunction>, Vec<K02ShadowFunction>) {
    let mut sources = SourceMap::new();
    let source = sources.add_source("k03.ko", text).unwrap();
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
fn k03_shared_and_exclusive_call_borrows_and_conflicts_match_frontend() {
    let accepted = r#"
class Handle(val id: Int) { deinit() {} }
fun readTwo(borrow a: Handle, borrow b: Handle): Int = a.id + b.id
fun touch(inout h: Handle): Unit {}

fun sharedTwiceThenExclusive(): Int {
    var h = Handle(1)
    val sum = readTwo(h, h)
    touch(&h)
    return sum
}
"#;
    let (shadow, k02) = run_k03(accepted);
    assert_eq!(
        shadow_of(&shadow, "sharedTwiceThenExclusive"),
        &ShadowOutcome::Agree { rejected: false }
    );
    assert_eq!(
        k02_of(&k02, "sharedTwiceThenExclusive"),
        &K02Outcome::AgreeAcceptedAndCleanup {
            lexical_drops: 1,
            immediate_releases: 0,
        }
    );

    let rejected = r#"
class Handle(val id: Int) { deinit() {} }
fun mixSharedInout(borrow a: Handle, inout b: Handle): Unit {}
fun mixTwoInout(inout a: Handle, inout b: Handle): Unit {}
fun takeAndBorrow(own a: Handle, borrow b: Handle): Unit {}

fun conflictSharedInout(): Unit {
    var h = Handle(1)
    mixSharedInout(h, &h)
}

fun conflictDoubleInout(): Unit {
    var h = Handle(2)
    mixTwoInout(&h, &h)
}

fun conflictMoveThenBorrow(): Unit {
    val h = Handle(3)
    takeAndBorrow(h, h)
}
"#;
    let (shadow, k02) = run_k03(rejected);
    for name in [
        "conflictSharedInout",
        "conflictDoubleInout",
        "conflictMoveThenBorrow",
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
fn k03_immutable_inout_and_borrowed_root_moves_match_frontend() {
    let text = r#"
class Handle(val id: Int) { deinit() {} }
fun touch(inout h: Handle): Unit {}
fun eat(own h: Handle): Unit {}

fun immutableToInout(): Unit {
    val h = Handle(1)
    touch(&h)
}

fun moveFromBorrowParam(borrow h: Handle): Unit {
    eat(h)
}

fun moveFromInoutParam(inout h: Handle): Unit {
    eat(h)
}
"#;
    let (shadow, k02) = run_k03(text);
    for name in [
        "immutableToInout",
        "moveFromBorrowParam",
        "moveFromInoutParam",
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
fn k03_borrow_local_lifecycle_and_conflict_labels_match_frontend() {
    let accepted = r#"
class Handle(val id: Int) { deinit() {} }
fun eat(own h: Handle): Unit {}
fun inspect(borrow h: Handle): Int = h.id

fun borrowLocalReleasedBeforeMove(): Int {
    val h = Handle(1)
    var n = 0
    block {
        borrow val r = h
        n = inspect(r)
    }
    eat(h)
    return n
}
"#;
    let (shadow, k02) = run_k03(accepted);
    assert_eq!(
        shadow_of(&shadow, "borrowLocalReleasedBeforeMove"),
        &ShadowOutcome::Agree { rejected: false }
    );
    assert_eq!(
        k02_of(&k02, "borrowLocalReleasedBeforeMove"),
        &K02Outcome::AgreeAcceptedAndCleanup {
            lexical_drops: 0,
            immediate_releases: 0,
        }
    );

    let rejected = r#"
class Handle(val id: Int) { deinit() {} }
fun eat(own h: Handle): Unit {}
fun touch(inout h: Handle): Unit {}
fun inspect(borrow h: Handle): Int = h.id

fun moveWhileBorrowLocalLive(): Int {
    val h = Handle(1)
    borrow val r = h
    eat(h)
    return inspect(r)
}

fun inoutWhileBorrowLocalLive(): Int {
    var h = Handle(2)
    borrow val r = h
    touch(&h)
    return inspect(r)
}
"#;
    let (shadow, k02) = run_k03(rejected);
    for name in ["moveWhileBorrowLocalLive", "inoutWhileBorrowLocalLive"] {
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
fn k03_multi_error_borrow_and_use_after_move_sequence_matches_frontend() {
    let text = r#"
class Handle(val id: Int) { deinit() {} }
fun touch(inout h: Handle): Unit {}
fun inspect(borrow h: Handle): Int = h.id
fun eat(own h: Handle): Unit {}

fun moveThenBorrowAndInout(): Unit {
    var h = Handle(1)
    eat(h)
    val _ = inspect(h)
    touch(&h)
}
"#;
    let (shadow, k02) = run_k03(text);
    assert_eq!(
        shadow_of(&shadow, "moveThenBorrowAndInout"),
        &ShadowOutcome::Agree { rejected: true }
    );
    assert_eq!(
        k02_of(&k02, "moveThenBorrowAndInout"),
        &K02Outcome::AgreeDiagnostics { rejected_count: 2 }
    );
}
