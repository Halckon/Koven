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
fn k02_branching_functions_stay_out_of_k02_scope_without_false_divergence() {
    let text = r#"
class Token(val id: Int)
fun take(own t: Token): Unit {}

fun branched(flag: Boolean): Unit {
    val t = Token(1)
    if (flag) {
        take(t)
    }
}
"#;
    let rows = compare_k02(text);
    let outcome = outcome_of(&rows, "branched");
    assert!(
        matches!(outcome, K02Outcome::OutOfK02Scope { .. }),
        "{outcome:?}"
    );
    assert!(!outcome.is_divergence());
}
