//! ADR-0050 K05/K07（局部间所有权转移、链式转移、可变局部赋值替换与分支转移）只读影子契约。
//!
//! 严格维持 ADR-0048 只读边界：验证 `val b = a` 局部转移、`a -> b -> c` 链式转移、
//! `b = a` 替换旧值并消耗源以及条件分支内转移在 `kernel_verdicts` 与 `k02_shadow_compare`
//! 上与前端 100% 一致。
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
        .add_source("k05_k07_transfer_reassignment.ko", text)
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
fn k05_k07_transfer_and_reassignment_shadow_parity() {
    let text = r#"
class Handle(val id: Int) { deinit() {} }
fun eat(own h: Handle): Unit {}

fun localTransferThenConsumeTargetAccepts(): Unit {
    val a = Handle(1)
    val b = a
    eat(b)
}

fun localTransferThenUseSourceRejects(): Unit {
    val a = Handle(1)
    val b = a
    eat(a)
    eat(b)
}

fun chainTransferThreeLocalsAccepts(): Unit {
    val a = Handle(1)
    val b = a
    val c = b
    eat(c)
}

fun varReassignmentDropsOldAndMovesSourceAccepts(): Unit {
    var b = Handle(1)
    val a = Handle(2)
    b = a
    eat(b)
}

fun varReassignmentThenReuseSourceRejects(): Unit {
    var b = Handle(1)
    val a = Handle(2)
    b = a
    eat(a)
    eat(b)
}

fun branchTransferIntoVarThenConsumeAccepts(flag: Boolean): Unit {
    var b = Handle(1)
    val a = Handle(2)
    if (flag) {
        b = a
    }
    eat(b)
}
"#;
    let (shadow, k02) = run_suite(text);
    for clean in [
        "localTransferThenConsumeTargetAccepts",
        "chainTransferThreeLocalsAccepts",
        "varReassignmentDropsOldAndMovesSourceAccepts",
        "branchTransferIntoVarThenConsumeAccepts",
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
        "localTransferThenUseSourceRejects",
        "varReassignmentThenReuseSourceRejects",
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
