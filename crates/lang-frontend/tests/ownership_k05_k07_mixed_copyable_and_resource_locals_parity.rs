//! ADR-0050 K05/K07（Copyable 与词法资源局部变量混排、独立双资源槽与混合分支重初始化）
//! 只读影子契约。
//!
//! 严格维持 ADR-0048 只读边界：验证 `Copyable` 局部多次复用与资源局部消费互不干扰、
//! 双独立资源局部单槽违例与双槽洁净清理、混合分支重初始化与早退在 `kernel_verdicts`
//! 与 `k02_shadow_compare` 上与前端 100% 一致。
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
        .add_source("k05_k07_mixed_copyable_resource_locals.ko", text)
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
fn k05_k07_mixed_copyable_and_resource_locals_shadow_parity() {
    let text = r#"
class Handle(val id: Int) { deinit() {} }
fun eat(own h: Handle): Unit {}
fun add(x: Int, y: Int): Int { return x + y }

fun copyableLocalReusedAfterBranchMoveOfResourceAccepts(flag: Boolean): Int {
    val n = 42
    val h = Handle(n)
    if (flag) {
        eat(h)
    }
    return add(n, n)
}

fun resourceLocalMovedWhileCopyableFieldUsedAcrossBranchesAccepts(flag: Boolean): Int {
    val h = Handle(9)
    val k = h.id
    if (flag) {
        eat(h)
        return add(k, 1)
    } else {
        eat(h)
        return add(k, 2)
    }
}

fun twoResourcesOneMovedInBranchOtherCleanAccepts(flag: Boolean): Unit {
    val a = Handle(1)
    val b = Handle(2)
    if (flag) {
        eat(a)
    }
    eat(b)
}

fun twoResourcesFirstMovedTwiceSecondCleanRejects(): Unit {
    val a = Handle(1)
    val b = Handle(2)
    eat(a)
    eat(b)
    eat(a)
}

fun mixedCopyableAndResourceReinitInElseBranchAccepts(flag: Boolean): Int {
    var count = 1
    var h = Handle(count)
    if (flag) {
        count = 2
    } else {
        eat(h)
        count = 3
        h = Handle(count)
    }
    eat(h)
    return count
}

fun mixedCopyableAndResourceEarlyReturnLeavesOtherLiveAccepts(flag: Boolean): Int {
    val base = 10
    val a = Handle(base)
    val b = Handle(base + 1)
    if (flag) {
        eat(a)
        return base
    }
    eat(b)
    return base + 2
}
"#;
    let (shadow, k02) = run_suite(text);
    for clean in [
        "copyableLocalReusedAfterBranchMoveOfResourceAccepts",
        "resourceLocalMovedWhileCopyableFieldUsedAcrossBranchesAccepts",
        "twoResourcesOneMovedInBranchOtherCleanAccepts",
        "mixedCopyableAndResourceReinitInElseBranchAccepts",
        "mixedCopyableAndResourceEarlyReturnLeavesOtherLiveAccepts",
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
    assert_eq!(
        shadow_of(&shadow, "twoResourcesFirstMovedTwiceSecondCleanRejects"),
        &ShadowOutcome::Agree { rejected: true }
    );
    assert_eq!(
        k02_of(&k02, "twoResourcesFirstMovedTwiceSecondCleanRejects"),
        &K02Outcome::AgreeDiagnostics { rejected_count: 1 }
    );
}
