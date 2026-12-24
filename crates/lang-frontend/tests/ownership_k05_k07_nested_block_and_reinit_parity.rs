//! ADR-0050 K05/K07（嵌套块作用域消耗、重初始化恢复、部分分支重初始化与 `block` 借用释放）
//! 只读影子契约。
//!
//! 严格维持 ADR-0048 只读边界：验证嵌套 `block` 内移动与重初始化、`if/else` 部分重初始化、
//! 以及 `block` 内 `borrow val` 作用域退出后的所有权恢复在 `kernel_verdicts` 与
//! `k02_shadow_compare` 上与前端 100% 一致。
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
        .add_source("k05_k07_nested_block_reinit.ko", text)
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
fn k05_k07_nested_block_reinit_and_borrow_scope_shadow_parity() {
    let text = r#"
class Handle(val id: Int) { deinit() {} }
fun eat(own h: Handle): Unit {}
fun peek(h: Handle): Int { return h.id }

fun nestedBlockMoveThenOuterUseRejects(): Unit {
    val h = Handle(1)
    block {
        eat(h)
    }
    eat(h)
}

fun nestedBlockReinitAllowsOuterUseAccepts(): Unit {
    var h = Handle(1)
    block {
        eat(h)
        h = Handle(2)
    }
    eat(h)
}

fun nestedBlockBranchMoveThenOuterReinitAccepts(flag: Boolean): Unit {
    var h = Handle(1)
    if (flag) {
        block {
            eat(h)
        }
    }
    h = Handle(2)
    eat(h)
}

fun ifElsePartialReinitRejectsOuterUse(flag: Boolean): Unit {
    var h = Handle(1)
    if (flag) {
        eat(h)
        h = Handle(2)
    } else {
        eat(h)
    }
    eat(h)
}

fun nestedBlockInnerBorrowReleasesBeforeOuterMoveAccepts(): Unit {
    val h = Handle(1)
    block {
        borrow val b = h
        peek(b)
    }
    eat(h)
}

fun nestedBlockSequentialConsumeAndReinitTwiceAccepts(): Unit {
    var h = Handle(1)
    block {
        eat(h)
        h = Handle(2)
    }
    block {
        eat(h)
        h = Handle(3)
    }
    eat(h)
}
"#;
    let (shadow, k02) = run_suite(text);
    for clean in [
        "nestedBlockReinitAllowsOuterUseAccepts",
        "nestedBlockBranchMoveThenOuterReinitAccepts",
        "nestedBlockInnerBorrowReleasesBeforeOuterMoveAccepts",
        "nestedBlockSequentialConsumeAndReinitTwiceAccepts",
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
        "nestedBlockMoveThenOuterUseRejects",
        "ifElsePartialReinitRejectsOuterUse",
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
