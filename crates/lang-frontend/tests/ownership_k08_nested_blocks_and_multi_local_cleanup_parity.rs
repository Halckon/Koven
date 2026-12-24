//! ADR-0050 K08（嵌套作用域多局部资源清理、早退路径隔离与合并冲突）只读影子契约。
//!
//! 严格维持 ADR-0048 只读边界：验证多局部资源在嵌套 `if` 块与早退路径上的清理与复用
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
        .add_source("k08_nested_blocks_multi_local_cleanup.ko", text)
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
fn k08_nested_blocks_and_multi_local_cleanup_shadow_parity() {
    let text = r#"
class Handle(val id: Int) { deinit() {} }
fun eat(own h: Handle): Unit {}
fun peek(h: Handle): Int { return h.id }
fun touch(inout h: Handle): Unit {}

fun twoLocalsBorrowedInNestedBlockAccepts(flag: Boolean): Int {
    val a = Handle(1)
    val b = Handle(2)
    var sum = 0
    if (flag) {
        sum = peek(a) + peek(b)
    }
    eat(a)
    eat(b)
    return sum
}

fun earlyReturnConsumesOnlyOneBranchAccepts(flag: Boolean): Int {
    val a = Handle(1)
    val b = Handle(2)
    if (flag) {
        eat(a)
        return 1
    }
    eat(a)
    eat(b)
    return 0
}

fun mixedOperationsAcrossNestedBlocksAccepts(aFlag: Boolean, bFlag: Boolean): Unit {
    val a = Handle(1)
    var b = Handle(2)
    val c = Handle(3)
    if (aFlag) {
        val _ = peek(a)
        if (bFlag) {
            touch(&b)
        }
    }
    eat(a)
    eat(b)
    eat(c)
}

fun branchMoveThenMergeEatRejects(flag: Boolean): Unit {
    val a = Handle(1)
    val b = Handle(2)
    if (flag) {
        eat(a)
    }
    eat(a)
    val _ = peek(b)
}

fun nestedIfDoubleConsumeRejects(outer: Boolean, inner: Boolean): Unit {
    val h = Handle(1)
    if (outer) {
        eat(h)
        if (inner) {
            eat(h)
        }
    }
}

fun earlyReturnAfterMoveThenReuseSamePathRejects(flag: Boolean): Int {
    val h = Handle(1)
    if (flag) {
        eat(h)
        val x = peek(h)
        return x
    }
    eat(h)
    return 0
}
"#;
    let (shadow, k02) = run_suite(text);
    for clean in [
        "twoLocalsBorrowedInNestedBlockAccepts",
        "earlyReturnConsumesOnlyOneBranchAccepts",
        "mixedOperationsAcrossNestedBlocksAccepts",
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
        "branchMoveThenMergeEatRejects",
        "nestedIfDoubleConsumeRejects",
        "earlyReturnAfterMoveThenReuseSamePathRejects",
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
