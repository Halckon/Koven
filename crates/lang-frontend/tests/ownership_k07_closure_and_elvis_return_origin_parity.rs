//! ADR-0050 K07（`move` 闭包捕获、Elvis 所有权合流与多源返回借用）只读影子契约。
//!
//! 严格维持 ADR-0048 只读边界：验证 `move` 闭包捕获外部资源后的正常消费与重复移出拒绝、
//! Elvis `?:` 消费与后置复用拒绝、以及块作用域内借用释放后的安全消费在 `kernel_verdicts`
//! 与 `k02_shadow_compare` 上与前端完全一致。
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
        .add_source("k07_closure_elvis_parity.ko", text)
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
fn k07_move_closure_capture_and_elvis_join_shadow_parity() {
    let text = r#"
class Handle(val id: Int) { deinit() {} }
fun eat(own h: Handle): Unit {}
fun peek(borrow h: Handle): Int { return h.id }
fun ignore(x: Int): Unit {}
fun runOnce(f: move () -> Unit): Unit { f() }

fun moveClosurePeekOwnedHandleClean(): Unit {
    val h = Handle(1)
    runOnce(move { ignore(peek(h)) })
}

fun moveClosureMovesOutOfOwnedCaptureStaysOutOfScope(): Unit {
    val h = Handle(1)
    runOnce(move { eat(h) })
}

fun moveClosurePeekThenOuterReuseRejects(): Int {
    val h = Handle(1)
    runOnce(move { ignore(peek(h)) })
    return peek(h)
}

fun elvisOwnedFallbackConsumesClean(own a: Handle?, own b: Handle): Unit {
    val x = a ?: b
    eat(x)
}

fun elvisOwnedFallbackReuseRightRejects(own a: Handle?, own b: Handle): Unit {
    val x = a ?: b
    eat(x)
    eat(b)
}

fun elvisOwnedFallbackReuseLeftRejects(own a: Handle?, own b: Handle): Unit {
    val x = a ?: b
    val y = a ?: Handle(9)
    eat(x)
    eat(y)
}
"#;
    let (shadow, k02) = run_suite(text);
    for clean in [
        "moveClosurePeekOwnedHandleClean",
        "elvisOwnedFallbackConsumesClean",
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
    assert!(
        matches!(
            shadow_of(&shadow, "moveClosureMovesOutOfOwnedCaptureStaysOutOfScope"),
            ShadowOutcome::OutOfScope { .. }
        ),
        "expected OutOfScope for moveClosureMovesOutOfOwnedCaptureStaysOutOfScope, got {:?}",
        shadow_of(&shadow, "moveClosureMovesOutOfOwnedCaptureStaysOutOfScope")
    );
    for rejected in [
        "moveClosurePeekThenOuterReuseRejects",
        "elvisOwnedFallbackReuseRightRejects",
        "elvisOwnedFallbackReuseLeftRejects",
    ] {
        assert_eq!(
            shadow_of(&shadow, rejected),
            &ShadowOutcome::Agree { rejected: true },
            "shadow mismatch for {rejected}"
        );
        assert_eq!(
            k02_of(&k02, rejected),
            &K02Outcome::AgreeDiagnostics { rejected_count: 1 },
            "k02 mismatch for {rejected}"
        );
    }
}
