//! ADR-0050 K05（嵌套字段路径、多来源借用返回 `from a, b` 与方法接收器模式）只读影子对照契约。
//!
//! 严格维持 ADR-0048 只读边界：同时验证 `kernel_verdicts` 与 `k02_shadow_compare` 在嵌套字段
//! 不相交/重叠借用、多来源返回契约以及 `borrow`/`inout`/`own` 接收器调用上的判定与前端完全一致。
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

fn run_k05(text: &str) -> (Vec<ShadowFunction>, Vec<K02ShadowFunction>) {
    let mut sources = SourceMap::new();
    let source = sources.add_source("k05_ext.ko", text).unwrap();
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
fn k05_nested_field_disjoint_and_overlapping_borrows_match_frontend() {
    let accepted = r#"
class Leaf(val id: Int)
class Triple(var a: Leaf, var b: Leaf, var c: Leaf)
fun touchTwo(inout x: Leaf, inout y: Leaf): Unit {}
fun readLeaf(borrow x: Leaf): Int = x.id

fun disjointThreeFieldBorrows(): Int {
    var t = Triple(Leaf(1), Leaf(2), Leaf(3))
    touchTwo(&t.a, &t.b)
    touchTwo(&t.b, &t.c)
    return readLeaf(t.a) + readLeaf(t.c)
}
"#;
    let (shadow, k02) = run_k05(accepted);
    assert_eq!(
        shadow_of(&shadow, "disjointThreeFieldBorrows"),
        &ShadowOutcome::Agree { rejected: false }
    );
    let outcome = k02_of(&k02, "disjointThreeFieldBorrows");
    assert!(!outcome.is_divergence(), "{outcome:?}");

    let rejected = r#"
class Leaf(val id: Int)
class Triple(var a: Leaf, var b: Leaf, var c: Leaf)
fun touchWholeAndField(inout t: Triple, inout x: Leaf): Unit {}
fun eatLeaf(own l: Leaf): Unit {}

fun overlappingWholeStructAndField(): Unit {
    var t = Triple(Leaf(1), Leaf(2), Leaf(3))
    touchWholeAndField(&t, &t.a)
}

fun partialMoveFieldRejected(): Unit {
    val t = Triple(Leaf(1), Leaf(2), Leaf(3))
    eatLeaf(t.b)
}
"#;
    let (shadow, k02) = run_k05(rejected);
    for name in ["overlappingWholeStructAndField", "partialMoveFieldRejected"] {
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

    // 显式记录两层嵌套字段投影当前仍位于投影边界外（不得产生分歧）。
    let nested_boundary = r#"
class Leaf(val id: Int)
class Inner(var left: Leaf, var right: Leaf)
class Outer(var inner: Inner, var extra: Leaf)
fun touchTwo(inout a: Leaf, inout b: Leaf): Unit {}

fun twoLevelNestedFieldInoutBoundary(): Unit {
    var o = Outer(Inner(Leaf(1), Leaf(2)), Leaf(3))
    touchTwo(&o.inner.left, &o.inner.right)
}
"#;
    let (shadow, k02) = run_k05(nested_boundary);
    assert!(
        matches!(
            shadow_of(&shadow, "twoLevelNestedFieldInoutBoundary"),
            ShadowOutcome::OutOfScope { .. }
        ),
        "{:?}",
        shadow_of(&shadow, "twoLevelNestedFieldInoutBoundary")
    );
    assert!(!k02_of(&k02, "twoLevelNestedFieldInoutBoundary").is_divergence());
}

#[test]
fn k05_conditional_field_origin_return_and_unapproved_origin_match_frontend() {
    let accepted = r#"
class Leaf(val id: Int)
class Pair(val left: Leaf, val right: Leaf)

fun pickFieldFromSameRoot(flag: Boolean, borrow p: Pair): borrow Leaf from p {
    if (flag) {
        return p.left
    } else {
        return p.right
    }
}
"#;
    let (shadow, k02) = run_k05(accepted);
    assert_eq!(
        shadow_of(&shadow, "pickFieldFromSameRoot"),
        &ShadowOutcome::Agree { rejected: false }
    );
    let outcome = k02_of(&k02, "pickFieldFromSameRoot");
    assert!(!outcome.is_divergence(), "{outcome:?}");

    let rejected = r#"
class Leaf(val id: Int)
class Pair(val left: Leaf, val right: Leaf)

fun pickOtherBranchRejected(flag: Boolean, borrow p: Pair, borrow other: Leaf): borrow Leaf from p {
    if (flag) {
        return p.left
    } else {
        return other
    }
}
"#;
    let (shadow, k02) = run_k05(rejected);
    assert_eq!(
        shadow_of(&shadow, "pickOtherBranchRejected"),
        &ShadowOutcome::Agree { rejected: true }
    );
    assert_eq!(
        k02_of(&k02, "pickOtherBranchRejected"),
        &K02Outcome::AgreeDiagnostics { rejected_count: 1 }
    );
}

#[test]
fn k05_receiver_modes_and_two_phase_self_borrow_match_frontend() {
    let accepted = r#"
class Worker(var count: Int) {
    borrow fun read(): Int = this.count
    inout fun update(own value: Int): Unit { this.count = value }
    own fun finish(): Int = this.count
}

fun twoPhaseUpdateThenFinish(): Int {
    var w = Worker(1)
    w.update(w.read())
    return w.finish()
}
"#;
    let (shadow, k02) = run_k05(accepted);
    assert_eq!(
        shadow_of(&shadow, "twoPhaseUpdateThenFinish"),
        &ShadowOutcome::Agree { rejected: false }
    );
    let outcome = k02_of(&k02, "twoPhaseUpdateThenFinish");
    assert!(!outcome.is_divergence(), "{outcome:?}");

    let rejected = r#"
class Worker(var count: Int) {
    borrow fun read(): Int = this.count
    inout fun link(other: Worker): Unit {}
    own fun finish(): Int = this.count
}

fun receiverInoutSelfAliasRejected(): Unit {
    var w = Worker(1)
    w.link(w)
}

fun receiverUseAfterOwnFinishRejected(): Int {
    val w = Worker(1)
    val a = w.finish()
    return a + w.read()
}
"#;
    let (shadow, k02) = run_k05(rejected);
    for name in [
        "receiverInoutSelfAliasRejected",
        "receiverUseAfterOwnFinishRejected",
    ] {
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
