//! ADR-0050 K05（接口与具体类接收器模式、`MutableList` 容器两阶段借用与不可变接收器拒绝）只读影子对照契约。
//!
//! 严格维持 ADR-0048 只读边界：验证 `kernel_verdicts` 与 `k02_shadow_compare` 在接口分发、
//! 容器 `inout` 接收器与两阶段借用场景下与前端公开诊断及清理事实完全一致。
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
    let source = sources.add_source("k05_iface_container.ko", text).unwrap();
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
fn k05_mutable_list_two_phase_borrow_and_immutable_receiver_rejection_match_frontend() {
    let accepted = r#"
fun listTwoPhaseAppendOwnSize(): Int {
    var xs = MutableList<Int>()
    xs.add(1)
    xs.add(xs.size)
    return xs.size
}
"#;
    let (shadow, k02) = run_suite(accepted);
    assert_eq!(
        shadow_of(&shadow, "listTwoPhaseAppendOwnSize"),
        &ShadowOutcome::Agree { rejected: false }
    );
    let outcome = k02_of(&k02, "listTwoPhaseAppendOwnSize");
    assert!(!outcome.is_divergence(), "{outcome:?}");

    let rejected = r#"
fun takeList(own xs: MutableList<Int>): Unit {}

fun immutableListInoutAddRejected(): Unit {
    val xs = MutableList<Int>()
    xs.add(1)
}

fun listUseAfterMoveRejected(): Int {
    var xs = MutableList<Int>()
    xs.add(1)
    takeList(xs)
    return xs.size
}
"#;
    let (shadow, k02) = run_suite(rejected);
    for name in ["immutableListInoutAddRejected", "listUseAfterMoveRejected"] {
        assert_eq!(
            shadow_of(&shadow, name),
            &ShadowOutcome::Agree { rejected: true },
            "shadow mismatch for {name}"
        );
        assert_eq!(
            k02_of(&k02, name),
            &K02Outcome::AgreeDiagnostics { rejected_count: 1 },
            "k02 mismatch for {name}"
        );
    }
}

#[test]
fn k05_interface_receiver_modes_and_immutable_inout_rejection_match_frontend() {
    let accepted = r#"
interface Counter {
    borrow fun value(): Int
    inout fun step(): Unit
    own fun close(): Int
}

class BoxCounter(var n: Int) : Counter {
    override borrow fun value(): Int = this.n
    override inout fun step(): Unit { this.n = this.n + 1 }
    override own fun close(): Int = this.n
}

fun driveBoxCounter(): Int {
    var c = BoxCounter(1)
    c.step()
    val v = c.value()
    return v + c.close()
}
"#;
    let (shadow, k02) = run_suite(accepted);
    assert_eq!(
        shadow_of(&shadow, "driveBoxCounter"),
        &ShadowOutcome::Agree { rejected: false }
    );
    let outcome = k02_of(&k02, "driveBoxCounter");
    assert!(!outcome.is_divergence(), "{outcome:?}");

    let rejected = r#"
interface Counter {
    borrow fun value(): Int
    inout fun step(): Unit
    own fun close(): Int
}

class BoxCounter(var n: Int) : Counter {
    override borrow fun value(): Int = this.n
    override inout fun step(): Unit { this.n = this.n + 1 }
    override own fun close(): Int = this.n
}

fun immutableCounterStepRejected(borrow c: BoxCounter): Unit {
    c.step()
}

fun doubleCloseCounterRejected(): Int {
    val c = BoxCounter(1)
    val a = c.close()
    return a + c.close()
}
"#;
    let (shadow, k02) = run_suite(rejected);
    for name in ["immutableCounterStepRejected", "doubleCloseCounterRejected"] {
        assert_eq!(
            shadow_of(&shadow, name),
            &ShadowOutcome::Agree { rejected: true },
            "shadow mismatch for {name}"
        );
        assert_eq!(
            k02_of(&k02, name),
            &K02Outcome::AgreeDiagnostics { rejected_count: 1 },
            "k02 mismatch for {name}"
        );
    }
}
