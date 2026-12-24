//! ADR-0050 K06（循环 `inout` 借用、双资源外层局部、顺序循环局部清理与条件消费回边）
//! 只读影子契约。
//!
//! 严格维持 ADR-0048 只读边界：验证 `while` 循环内 `inout` 可变借用与循环后消费、
//! 外层双资源一重初始化一共享借用、顺序双循环独立局部资源、`Copyable` 累加器混排
//! 与单臂未重初始化回边拒绝在 `kernel_verdicts` 与 `k02_shadow_compare` 上与前端 100% 一致。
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
        .add_source("k06_loop_inout_multi_local.ko", text)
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
fn k06_loop_inout_and_multi_local_shadow_parity() {
    let text = r#"
class Handle(val id: Int) { deinit() {} }
fun eat(own h: Handle): Unit {}
fun peek(h: Handle): Int { return h.id }
fun touch(inout h: Handle): Unit {}

fun whileInoutTouchThenPostLoopConsumeAccepts(n: Int): Unit {
    var i = 0
    var h = Handle(1)
    while (i < n) {
        touch(&h)
        i = i + 1
    }
    eat(h)
}

fun whileReinitFirstAndBorrowSecondThenConsumeBothAccepts(n: Int): Unit {
    var i = 0
    var a = Handle(1)
    val b = Handle(2)
    while (i < n) {
        val _ = peek(b)
        eat(a)
        a = Handle(i + 3)
        i = i + 1
    }
    eat(a)
    eat(b)
}

fun sequentialWhileLoopsDropInnerResourcesCleanAccepts(n: Int): Unit {
    var i = 0
    while (i < n) {
        val a = Handle(i)
        eat(a)
        i = i + 1
    }
    var j = 0
    while (j < n) {
        val b = Handle(j)
        eat(b)
        j = j + 1
    }
}

fun whileCopyableAccumulatorAndPostLoopResourceConsumeAccepts(n: Int): Int {
    var i = 0
    var sum = 0
    val h = Handle(5)
    while (i < n) {
        sum = sum + h.id
        i = i + 1
    }
    eat(h)
    return sum
}

fun whileMoveFirstKeepSecondRejectsBackedge(n: Int): Unit {
    var i = 0
    val a = Handle(1)
    val b = Handle(2)
    while (i < n) {
        eat(a)
        val _ = peek(b)
        i = i + 1
    }
    eat(b)
}

fun whileConditionalMoveWithoutReinitRejectsBackedge(n: Int, flag: Boolean): Unit {
    var i = 0
    val h = Handle(1)
    while (i < n) {
        if (flag) {
            eat(h)
        }
        i = i + 1
    }
}
"#;
    let (shadow, k02) = run_suite(text);
    for clean in [
        "whileInoutTouchThenPostLoopConsumeAccepts",
        "whileReinitFirstAndBorrowSecondThenConsumeBothAccepts",
        "sequentialWhileLoopsDropInnerResourcesCleanAccepts",
        "whileCopyableAccumulatorAndPostLoopResourceConsumeAccepts",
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
        "whileMoveFirstKeepSecondRejectsBackedge",
        "whileConditionalMoveWithoutReinitRejectsBackedge",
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
}
