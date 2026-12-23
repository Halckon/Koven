//! ADR-0050 K05（值类解构、不相交/同字段重借用与 return-origin 借用链）只读影子契约。
//!
//! 严格维持 ADR-0048 只读边界：验证值类解构、字段重借用可写性与冲突规则、以及
//! `borrow ... from` 返回来源借用链在 `kernel_verdicts` 与 `k02_shadow_compare` 上与前端一致。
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
        .add_source("k05_destructure_return_origin.ko", text)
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
fn k05_value_class_destructuring_shadow_parity() {
    let text = r#"
class Handle(val id: Int) { deinit() {} }
value class Pair(val a: Handle, val b: Handle)
value class Tagged(val tag: Int, val res: Handle)

fun eat(own h: Handle): Unit {}

fun destructureConsumeOneKeepOtherAccepts(): Unit {
    val p = Pair(Handle(1), Handle(2))
    val (a, b) = p
    eat(a)
}

fun destructureDoubleMoveFieldRejects(): Unit {
    val p = Pair(Handle(1), Handle(2))
    val (a, b) = p
    eat(a)
    eat(a)
}

fun destructureMixedCopyableAndResourceAccepts(): Int {
    val t = Tagged(7, Handle(3))
    val (tag, res) = t
    eat(res)
    return tag + tag
}
"#;
    let (shadow, k02) = run_suite(text);
    for clean in [
        "destructureConsumeOneKeepOtherAccepts",
        "destructureMixedCopyableAndResourceAccepts",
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
        shadow_of(&shadow, "destructureDoubleMoveFieldRejects"),
        &ShadowOutcome::Agree { rejected: true }
    );
    assert_eq!(
        k02_of(&k02, "destructureDoubleMoveFieldRejects"),
        &K02Outcome::AgreeDiagnostics { rejected_count: 1 }
    );
}

#[test]
fn k05_field_reborrow_and_return_origin_shadow_parity() {
    let text = r#"
class Handle(val id: Int) { deinit() {} }
class Box(var left: Handle, var right: Handle)

fun touch(inout h: Handle): Unit {}
fun swapTwo(inout a: Handle, inout b: Handle): Unit {}
fun peek(borrow h: Handle): Int { return h.id }
fun eatBox(own b: Box): Unit {}
fun viewLeft(borrow b: Box): borrow Handle from b = b.left

fun disjointFieldInoutReborrowAccepts(): Unit {
    var b = Box(Handle(1), Handle(2))
    swapTwo(&b.left, &b.right)
}

fun sameFieldInoutReborrowConflicts(): Unit {
    var b = Box(Handle(1), Handle(2))
    swapTwo(&b.left, &b.left)
}

fun sharedParentFieldInoutRejected(borrow b: Box): Unit {
    touch(&b.left)
}

fun returnOriginBorrowThenConsumeAccepts(): Int {
    val b = Box(Handle(1), Handle(2))
    var n = 0
    block {
        borrow val v = viewLeft(b)
        n = peek(v)
    }
    eatBox(b)
    return n
}

fun returnOriginActiveBorrowBlocksMoveRejects(): Int {
    val b = Box(Handle(1), Handle(2))
    borrow val v = viewLeft(b)
    eatBox(b)
    return peek(v)
}
"#;
    let (shadow, k02) = run_suite(text);
    for clean in [
        "disjointFieldInoutReborrowAccepts",
        "returnOriginBorrowThenConsumeAccepts",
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
    for rejected in [
        "sameFieldInoutReborrowConflicts",
        "sharedParentFieldInoutRejected",
        "returnOriginActiveBorrowBlocksMoveRejects",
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
