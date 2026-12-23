//! ADR-0050 阶段 A（K02 直线局部与整值移出）：多错误顺序、历史移动点次级标签与公开清理事实只读影子对照。
use lang_frontend::{
    lexer::lex,
    name_resolution::{SourceUnitInput, index_compilation_unit, resolve_compilation_unit_names},
    ownership_checking::{
        check_compilation_unit_ownership,
        kernel_projection::shadow::k02::{K02Outcome, K02ShadowFunction, k02_shadow_compare},
    },
    parser::parse_file,
    source::SourceMap,
    type_checking::{check_compilation_unit_types, standard_environments},
};

fn compare_k02(text: &str) -> Vec<K02ShadowFunction> {
    let mut sources = SourceMap::new();
    let source = sources.add_source("k02.ko", text).unwrap();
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
    let owned =
        check_compilation_unit_ownership(&sources, &inputs, &names, &types, &typed).unwrap();
    k02_shadow_compare(
        &sources,
        &inputs,
        names.names(),
        typed.types(),
        &[source],
        &owned,
    )
}

fn outcome_of<'a>(rows: &'a [K02ShadowFunction], name: &str) -> &'a K02Outcome {
    &rows
        .iter()
        .find(|row| row.name == name)
        .unwrap_or_else(|| panic!("missing function {name} in {rows:?}"))
        .outcome
}

#[test]
fn k02_multi_error_order_and_prior_move_labels_match_frontend() {
    let text = r#"
class Token(val id: Int)
fun take(own t: Token): Unit {}

fun doubleReuse(): Unit {
    val a = Token(1)
    take(a)
    take(a)
    take(a)
}

fun interleavedTwoLocals(): Unit {
    val first = Token(1)
    val second = Token(2)
    take(first)
    take(second)
    take(first)
    take(second)
}
"#;
    let rows = compare_k02(text);
    assert_eq!(
        outcome_of(&rows, "doubleReuse"),
        &K02Outcome::AgreeDiagnostics { rejected_count: 2 }
    );
    assert_eq!(
        outcome_of(&rows, "interleavedTwoLocals"),
        &K02Outcome::AgreeDiagnostics { rejected_count: 2 }
    );
}

#[test]
fn k02_accepted_lexical_and_pure_move_only_cleanup_matches_public_drop_facts() {
    let text = r#"
class Pure(val id: Int)
class Handle(val id: Int) {
    deinit() {}
}

fun consumePure(own p: Pure): Unit {}
fun consumeHandle(own h: Handle): Unit {}

fun retainTwoLexicalInReverseOrder(): Unit {
    val first = Handle(1)
    val second = Handle(2)
}

fun moveOneLexicalAndKeepOnePure(): Unit {
    val moved = Handle(1)
    val keptLex = Handle(2)
    val keptPure = Pure(3)
    consumeHandle(moved)
}

fun moveAllCleanly(): Unit {
    val h = Handle(1)
    val p = Pure(2)
    consumeHandle(h)
    consumePure(p)
}
"#;
    let rows = compare_k02(text);
    assert_eq!(
        outcome_of(&rows, "retainTwoLexicalInReverseOrder"),
        &K02Outcome::AgreeAcceptedAndCleanup {
            lexical_drops: 2,
            immediate_releases: 0,
        }
    );
    assert_eq!(
        outcome_of(&rows, "moveOneLexicalAndKeepOnePure"),
        &K02Outcome::AgreeAcceptedAndCleanup {
            lexical_drops: 1,
            immediate_releases: 1,
        }
    );
    assert_eq!(
        outcome_of(&rows, "moveAllCleanly"),
        &K02Outcome::AgreeAcceptedAndCleanup {
            lexical_drops: 0,
            immediate_releases: 0,
        }
    );
}

#[test]
fn k02_branching_accepted_agrees_on_cleanup_and_branching_rejected_agrees_on_diagnostics() {
    let accepted = r#"
class Token(val id: Int)
fun take(own t: Token): Unit {}

fun branched(flag: Boolean): Unit {
    val t = Token(1)
    if (flag) {
        take(t)
    }
}
"#;
    let rows = compare_k02(accepted);
    assert_eq!(
        outcome_of(&rows, "branched"),
        &K02Outcome::AgreeAcceptedAndCleanup {
            lexical_drops: 0,
            immediate_releases: 1,
        }
    );

    let rejected = r#"
class Token(val id: Int)
fun take(own t: Token): Unit {}

fun branchedRejected(flag: Boolean): Unit {
    val t = Token(1)
    if (flag) {
        take(t)
    }
    take(t)
}
"#;
    let rows = compare_k02(rejected);
    assert_eq!(
        outcome_of(&rows, "branchedRejected"),
        &K02Outcome::AgreeDiagnostics { rejected_count: 1 }
    );
}

#[test]
fn k02_nested_block_storage_ends_and_outer_returns_preserve_lexical_and_immediate_cleanup() {
    let text = r#"
class Pure(val id: Int)
class Handle(val id: Int) { deinit() {} }
fun takePure(own p: Pure): Unit {}
fun takeHandle(own h: Handle): Unit {}

fun nestedBlocks(): Unit {
    val outerLex = Handle(1)
    val outerPure = Pure(2)
    block {
        val innerLex1 = Handle(3)
        val innerLex2 = Handle(4)
        val innerPure = Pure(5)
    }
    block {
        val movedLex = Handle(6)
        val movedPure = Pure(7)
        takeHandle(movedLex)
        takePure(movedPure)
    }
}
"#;
    let rows = compare_k02(text);
    assert_eq!(
        outcome_of(&rows, "nestedBlocks"),
        &K02Outcome::AgreeAcceptedAndCleanup {
            lexical_drops: 3,
            immediate_releases: 2,
        }
    );
}

#[test]
fn k02_reassignment_overwrites_and_prior_move_refresh_match_frontend() {
    let accepted = r#"
class Pure(val id: Int)
class Handle(val id: Int) { deinit() {} }

fun overwriteBoth(): Unit {
    var h = Handle(1)
    h = Handle(2)
    var p = Pure(1)
    p = Pure(2)
}
"#;
    let rows = compare_k02(accepted);
    let outcome = outcome_of(&rows, "overwriteBoth");
    assert!(!outcome.is_divergence(), "{outcome:?}");

    let rejected = r#"
class Token(val id: Int)
fun take(own t: Token): Unit {}

fun refreshThenDoubleReuse(): Unit {
    var t = Token(1)
    take(t)
    t = Token(2)
    take(t)
    take(t)
    take(t)
}
"#;
    let rows = compare_k02(rejected);
    assert_eq!(
        outcome_of(&rows, "refreshThenDoubleReuse"),
        &K02Outcome::AgreeDiagnostics { rejected_count: 2 }
    );
}

#[test]
fn k02_mixed_accepted_and_rejected_unit_reports_without_unit_drops_cleanly() {
    let text = r#"
class Handle(val id: Int) { deinit() {} }
fun take(own h: Handle): Unit {}

fun cleanHelper(): Unit {
    val kept = Handle(1)
}

fun brokenCaller(): Unit {
    val h = Handle(2)
    take(h)
    take(h)
}
"#;
    let rows = compare_k02(text);
    assert_eq!(
        outcome_of(&rows, "cleanHelper"),
        &K02Outcome::AgreeAcceptedWithoutUnitDrops
    );
    assert_eq!(
        outcome_of(&rows, "brokenCaller"),
        &K02Outcome::AgreeDiagnostics { rejected_count: 1 }
    );
}

#[test]
fn k02_own_parameter_consumed_vs_retained_matches_cleanup_facts() {
    let text = r#"
class Pure(val id: Int)
class Handle(val id: Int) { deinit() {} }
fun eatPure(own p: Pure): Unit {}
fun eatHandle(own h: Handle): Unit {}

fun retainParams(own h: Handle, own p: Pure): Unit {}

fun consumeParams(own h: Handle, own p: Pure): Unit {
    eatHandle(h)
    eatPure(p)
}
"#;
    let rows = compare_k02(text);
    assert_eq!(
        outcome_of(&rows, "retainParams"),
        &K02Outcome::AgreeAcceptedAndCleanup {
            lexical_drops: 1,
            immediate_releases: 1,
        }
    );
    assert_eq!(
        outcome_of(&rows, "consumeParams"),
        &K02Outcome::AgreeAcceptedAndCleanup {
            lexical_drops: 0,
            immediate_releases: 0,
        }
    );
}

#[test]
fn k02_value_class_destructuring_cleanup_and_reuse_match_frontend() {
    let accepted = r#"
class Pure(val id: Int)
class Handle(val id: Int) { deinit() {} }
value class Pair(val a: Pure, val b: Handle)
fun makePair(): Pair = Pair(Pure(1), Handle(2))

fun destructureClean(): Unit {
    block {
        val (a, b) = makePair()
    }
}
"#;
    let rows = compare_k02(accepted);
    assert_eq!(
        outcome_of(&rows, "destructureClean"),
        &K02Outcome::AgreeAcceptedAndCleanup {
            lexical_drops: 1,
            immediate_releases: 1,
        }
    );

    let rejected = r#"
class Pure(val id: Int)
value class Pair(val a: Pure, val b: Pure)
fun makePair(): Pair = Pair(Pure(1), Pure(2))
fun take(own p: Pure): Unit {}

fun destructureDoubleReuse(): Unit {
    val (a, b) = makePair()
    take(a)
    take(b)
    take(a)
    take(b)
}
"#;
    let rows = compare_k02(rejected);
    assert_eq!(
        outcome_of(&rows, "destructureDoubleReuse"),
        &K02Outcome::AgreeDiagnostics { rejected_count: 2 }
    );
}

#[test]
fn k02_accepted_move_closure_filters_owned_captures_and_tracks_lambda_body_locals() {
    let text = r#"
class Handle(val id: Int) { deinit() {} }
fun callOnce(own f: move () -> Int): Int = f()

fun withMoveClosure(): Int {
    val captured = Handle(1)
    val outerKept = Handle(2)
    return callOnce(move {
        val innerKept = Handle(3)
        captured.id + innerKept.id
    })
}
"#;
    let rows = compare_k02(text);
    // captured 被 move 闭包捕获（随闭包对象而非单次调用返回析构），outerKept 与 innerKept 各自词法析构。
    assert_eq!(
        outcome_of(&rows, "withMoveClosure"),
        &K02Outcome::AgreeAcceptedAndCleanup {
            lexical_drops: 2,
            immediate_releases: 0,
        }
    );
}

#[test]
fn k02_rejected_loop_lambda_and_return_origin_errors_match_frontend() {
    let text = r#"
class R(val v: Int)
fun eat(own r: R): Unit {}
fun run(f: () -> Unit): Unit { f() }

fun loopWithLambdaError(c: Boolean, own b: R, y: R): Unit {
    while (c) {
        eat(b)
        run({ eat(y) })
    }
}

fun badBorrowReturn(borrow a: R, borrow b: R): borrow R from a = b
"#;
    let rows = compare_k02(text);
    assert_eq!(
        outcome_of(&rows, "loopWithLambdaError"),
        &K02Outcome::AgreeDiagnostics { rejected_count: 1 }
    );
    assert_eq!(
        outcome_of(&rows, "badBorrowReturn"),
        &K02Outcome::AgreeDiagnostics { rejected_count: 1 }
    );
}
