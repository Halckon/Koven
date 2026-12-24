//! ADR-0050 K06（循环内早退返回、嵌套 `break` 与回边保护）只读影子契约。
//!
//! 严格维持 ADR-0048 只读边界：验证 `while` 循环内早退 `return` 与嵌套 `break` 下的资源生命周期
//! 在 `kernel_verdicts` 与 `k02_shadow_compare` 上与前端 100% 一致。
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
        .add_source("k06_loop_early_return_and_nested_break.ko", text)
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
fn k06_loop_early_return_and_nested_break_shadow_parity() {
    let text = r#"
class Handle(val id: Int) { deinit() {} }
fun eat(own h: Handle): Unit {}
fun peek(h: Handle): Int { return h.id }

fun whileEarlyReturnConsumesOuterAccepts(n: Int, hit: Boolean): Int {
    var i = 0
    val h = Handle(1)
    while (i < n) {
        if (hit) {
            val id = peek(h)
            eat(h)
            return id
        }
        i = i + 1
    }
    eat(h)
    return 0
}

fun whileEarlyReturnWithoutConsumeCleansUpAccepts(n: Int, hit: Boolean): Int {
    var i = 0
    val h = Handle(2)
    while (i < n) {
        if (hit) {
            return peek(h)
        }
        i = i + 1
    }
    eat(h)
    return 0
}

fun nestedWhileBreakLeavesOuterForReturnAccepts(n: Int, m: Int, stop: Boolean): Int {
    var i = 0
    val outer = Handle(3)
    while (i < n) {
        var j = 0
        while (j < m) {
            if (stop) {
                break
            }
            j = j + 1
        }
        i = i + 1
    }
    val id = peek(outer)
    eat(outer)
    return id
}

fun whileEarlyReturnDoubleConsumeRejects(n: Int, hit: Boolean): Int {
    var i = 0
    val h = Handle(4)
    while (i < n) {
        if (hit) {
            eat(h)
            eat(h)
            return 1
        }
        i = i + 1
    }
    eat(h)
    return 0
}

fun whileEarlyReturnAfterMoveThenReuseRejects(n: Int, hit: Boolean): Int {
    var i = 0
    val h = Handle(5)
    while (i < n) {
        if (hit) {
            eat(h)
            return peek(h)
        }
        i = i + 1
    }
    eat(h)
    return 0
}

fun nestedWhileInnerMoveOuterBreakPostLoopEatRejects(n: Int, m: Int, stop: Boolean): Unit {
    var i = 0
    val outer = Handle(6)
    while (i < n) {
        var j = 0
        while (j < m) {
            if (stop) {
                eat(outer)
                break
            }
            j = j + 1
        }
        i = i + 1
    }
    eat(outer)
}
"#;
    let (shadow, k02) = run_suite(text);
    for clean in [
        "whileEarlyReturnConsumesOuterAccepts",
        "whileEarlyReturnWithoutConsumeCleansUpAccepts",
        "nestedWhileBreakLeavesOuterForReturnAccepts",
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
    for rejected_one in [
        "whileEarlyReturnDoubleConsumeRejects",
        "whileEarlyReturnAfterMoveThenReuseRejects",
    ] {
        assert_eq!(
            shadow_of(&shadow, rejected_one),
            &ShadowOutcome::Agree { rejected: true },
            "shadow mismatch for {rejected_one}"
        );
        assert_eq!(
            k02_of(&k02, rejected_one),
            &K02Outcome::AgreeDiagnostics { rejected_count: 1 },
            "k02 mismatch for {rejected_one}"
        );
    }
    assert_eq!(
        shadow_of(&shadow, "nestedWhileInnerMoveOuterBreakPostLoopEatRejects"),
        &ShadowOutcome::Agree { rejected: true },
        "shadow mismatch for nestedWhileInnerMoveOuterBreakPostLoopEatRejects"
    );
    assert_eq!(
        k02_of(&k02, "nestedWhileInnerMoveOuterBreakPostLoopEatRejects"),
        &K02Outcome::AgreeDiagnostics { rejected_count: 2 },
        "k02 mismatch for nestedWhileInnerMoveOuterBreakPostLoopEatRejects"
    );
}
