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

// SPEC-1461：发散调用不产生正常退出。保留之前已经离域和覆盖的清理。
#[test]
fn k02_diverging_call_lexical_cleanup() {
    let rows = compare_k02(
        r#"
class Handle(val id: Int) { deinit() {} }
fun halt(): Nothing = halt()
fun scoped(): Unit { block { val h = Handle(1); halt() } }
fun before(): Unit { block { val h = Handle(1) }; halt() }
fun active(flag: Boolean): Unit { if (flag) { val h = Handle(1); halt() } }
fun both(): Unit { block { val a = Handle(1) }; block { val b = Handle(2); halt() } }
fun replaced(): Unit { block { var h = Handle(1); h = Handle(2); halt() } }
fun oneExit(flag: Boolean): Unit { val h = Handle(1); if (flag) { halt() } }
"#,
    );
    for (name, count) in [
        ("scoped", 0),
        ("before", 1),
        ("active", 0),
        ("both", 1),
        ("replaced", 1),
        ("oneExit", 1),
    ] {
        assert_eq!(
            outcome_of(&rows, name),
            &K02Outcome::AgreeAcceptedAndCleanup {
                lexical_drops: count,
                immediate_releases: 0
            },
            "{name}"
        );
    }
}

// SPEC-1462：进入发散调用前可释放的纯内存根与仍被调用借用的根分别核对。
#[test]
fn k02_diverging_call_pure_cleanup() {
    let rows = compare_k02(
        r#"
class Pure(val id: Int)
class Handle(val id: Int) { deinit() {} }
fun halt(): Nothing = halt()
fun stop(borrow p: Pure): Nothing = halt()
fun read(borrow p: Pure): Unit {}
fun consume(own p: Pure): Unit {}
fun unused(): Unit { val p = Pure(1); halt() }
fun used(): Unit { val p = Pure(1); read(p); halt() }
fun held(): Unit { val p = Pure(1); stop(p) }
fun moved(): Unit { val p = Pure(1); consume(p); halt() }
fun mixed(): Unit { val p = Pure(1); val q = Handle(1); halt() }
fun split(flag: Boolean): Unit { val p = Pure(1); if (flag) { consume(p) }; halt() }
fun scopedHeld(): Unit { block { val p = Pure(1); stop(p) } }
fun scopedUnused(): Unit { block { val p = Pure(1); halt() } }
fun parameter(own p: Pure): Unit { halt() }
fun different(): Unit { val p = Pure(1); val q = Pure(2); stop(p) }
fun after(): Unit { val p = Pure(1); halt(); read(p) }
"#,
    );
    for (name, count) in [
        ("unused", 1),
        ("used", 1),
        ("held", 0),
        ("moved", 0),
        ("mixed", 1),
        ("split", 1),
        ("scopedHeld", 0),
        ("scopedUnused", 1),
        ("parameter", 1),
        ("different", 1),
        ("after", 1),
    ] {
        assert_eq!(
            outcome_of(&rows, name),
            &K02Outcome::AgreeAcceptedAndCleanup {
                lexical_drops: 0,
                immediate_releases: count
            },
            "{name}"
        );
    }
}

// 在嵌套实参内发散，前序共享和独占实参仍在调用期间。按值复制的字段没有借用根。
#[test]
fn k02_diverging_operands_preserve_pending_loans_and_completed_copies() {
    let rows = compare_k02(
        r#"
class Pure(val id: Int)
fun halt(): Nothing = halt()
fun hold(borrow p: Pure): Nothing = halt()
fun copy(own n: Int): Nothing = halt()
fun shared(borrow p: Pure, n: Int): Unit {}
fun exclusive(inout p: Pure, n: Int): Unit {}
fun ownPrefix(own p: Pure, n: Int): Unit {}
fun copied(own id: Int, n: Int): Unit {}
fun borrowed(borrow id: Int, n: Int): Unit {}
fun prefix(): Unit { val p = Pure(1); shared(p, halt()) }
fun inoutPrefix(): Unit { var p = Pure(1); exclusive(&p, halt()) }
fun twice(): Unit { val p = Pure(1); val q = Pure(2); shared(p, hold(q)) }
fun owned(): Unit { val p = Pure(1); ownPrefix(p, halt()) }
fun field(): Unit { val p = Pure(1); copy(p.id) }
fun copyPrefix(): Unit { val p = Pure(1); copied(p.id, halt()) }
fun borrowPrefix(): Unit { val p = Pure(1); borrowed(p.id, halt()) }
"#,
    );
    for (name, count) in [
        ("prefix", 0),
        ("inoutPrefix", 0),
        ("twice", 0),
        ("owned", 0),
        ("field", 1),
        ("copyPrefix", 1),
        ("borrowPrefix", 0),
    ] {
        assert_eq!(
            outcome_of(&rows, name),
            &K02Outcome::AgreeAcceptedAndCleanup {
                lexical_drops: 0,
                immediate_releases: count
            },
            "{name}"
        );
    }
}

// 另一条路径仍可能交付根。发散臂不产生正常的分支退出，更不能凭末尾仍有槽就补一笔释放。
#[test]
fn k02_diverging_arm_does_not_release_an_owner_moved_on_the_sibling_path() {
    let rows = compare_k02(
        r#"
class Pure(val id: Int)
fun halt(): Nothing = halt()
fun hold(borrow p: Pure): Nothing = halt()
fun read(borrow p: Pure): Unit {}
fun take(own p: Pure): Unit {}
fun normal(flag: Boolean): Unit { val p = Pure(1); if (flag) { halt() }; take(p) }
fun opposite(flag: Boolean): Unit { val p = Pure(1); if (flag) { take(p) } else { halt() } }
fun twoExits(flag: Boolean): Unit { val p = Pure(1); if (flag) { hold(p) } else { halt() } }
fun lastRead(flag: Boolean): Unit { val p = Pure(1); if (flag) { read(p); halt() }; take(p) }
fun unused(flag: Boolean): Unit { val p = Pure(1); if (flag) { halt() } else { halt() } }
fun returned(flag: Boolean): Pure { val p = Pure(1); if (flag) { halt() }; return p }
fun rebuilt(flag: Boolean): Unit { var p = Pure(1); take(p); p = Pure(2); if (flag) { halt() } else { halt() } }
fun nested(flag: Boolean, inner: Boolean): Unit { val p = Pure(1); if (flag) { read(p); if (inner) { halt() } else { halt() } }; take(p) }
fun inLoop(flag: Boolean): Unit { val p = Pure(1); while (flag) { halt() }; take(p) }
fun unreachable(flag: Boolean): Unit { val p = Pure(1); if (flag) { halt(); halt() }; take(p) }
fun retired(flag: Boolean): Unit { val p = Pure(1); if (flag) { borrow val q = p; read(q); halt() }; take(p) }
fun live(flag: Boolean): Unit { val p = Pure(1); if (flag) { borrow val q = p; hold(q) }; take(p) }
fun retiredScoped(flag: Boolean): Unit { val p = Pure(1); if (flag) { block { borrow val q = p; read(q) }; halt() }; take(p) }
"#,
    );
    for (name, count) in [
        ("normal", 0),
        ("opposite", 0),
        ("twoExits", 0),
        ("lastRead", 1),
        ("unused", 1),
        ("returned", 0),
        ("rebuilt", 1),
        ("nested", 1),
        ("inLoop", 0),
        ("unreachable", 0),
        ("retired", 1),
        ("live", 0),
        ("retiredScoped", 1),
    ] {
        assert_eq!(
            outcome_of(&rows, name),
            &K02Outcome::AgreeAcceptedAndCleanup {
                lexical_drops: 0,
                immediate_releases: count
            },
            "{name}"
        );
    }
}

// 对字段写入不能直接推断整根释放。它之后完成的共享读取才提供新的释放点。
#[test]
fn k02_diverging_after_field_write_requires_a_separate_release_point() {
    let rows = compare_k02(
        r#"
class Pure(var id: Int)
fun halt(): Nothing = halt()
fun take(own p: Pure): Unit {}
fun read(borrow p: Pure): Unit {}
fun write(): Unit { var p = Pure(1); p.id = 42; halt() }
fun writeRead(): Unit { var p = Pure(1); p.id = 42; read(p); halt() }
fun readWrite(): Unit { var p = Pure(1); read(p); p.id = 42; halt() }
fun branch(flag: Boolean): Unit { var p = Pure(1); if (flag) { read(p); p.id = 42; halt() }; take(p) }
fun branchRead(flag: Boolean): Unit { var p = Pure(1); if (flag) { p.id = 42; read(p); halt() }; take(p) }
fun join(flag: Boolean): Unit { var p = Pure(1); if (flag) { p.id = 42 }; halt() }
fun scoped(): Unit { var p = Pure(1); block { p.id = 42 }; halt() }
fun replaced(): Unit { var p = Pure(1); p.id = 42; p = Pure(2); halt() }
fun writeBoth(flag: Boolean): Unit { var p = Pure(1); p.id = 42; if (flag) { halt() } else { halt() } }
fun unrelated(): Unit { var p = Pure(1); p.id = 42; val q = Pure(2); halt() }
"#,
    );
    for (name, count) in [
        ("write", 0),
        ("writeRead", 1),
        ("readWrite", 0),
        ("branch", 0),
        ("branchRead", 1),
        ("join", 1),
        ("scoped", 0),
        ("replaced", 1),
        ("writeBoth", 0),
        ("unrelated", 1),
    ] {
        assert_eq!(
            outcome_of(&rows, name),
            &K02Outcome::AgreeAcceptedAndCleanup {
                lexical_drops: 0,
                immediate_releases: count
            },
            "{name}"
        );
    }
}
