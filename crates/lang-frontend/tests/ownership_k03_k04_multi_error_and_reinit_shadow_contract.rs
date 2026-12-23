//! ADR-0050 K03+K04（跨分支多错误排序、冲突与先前移动标签、分支重初始化与覆盖清理）只读影子对照契约。
//!
//! 严格维持 ADR-0048 只读边界：验证 `kernel_verdicts` 与 `k02_shadow_compare` 在多局部交错移出、
//! 借用冲突与分支重初始化组合下的诊断条数、源码顺序、主区间、次级标签及清理事实完全一致。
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
    let source = sources.add_source("k03_k04_reinit.ko", text).unwrap();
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
fn k04_branch_reinit_both_arms_accepted_and_single_arm_reinit_rejected_match_frontend() {
    let accepted = r#"
class Handle(val id: Int) { deinit() {} }
fun eat(own h: Handle): Unit {}

fun reinitInBothArmsThenConsume(flag: Boolean): Unit {
    var h = Handle(1)
    if (flag) {
        eat(h)
        h = Handle(2)
    } else {
        eat(h)
        h = Handle(3)
    }
    eat(h)
}
"#;
    let (shadow, k02) = run_suite(accepted);
    assert_eq!(
        shadow_of(&shadow, "reinitInBothArmsThenConsume"),
        &ShadowOutcome::Agree { rejected: false }
    );
    let outcome = k02_of(&k02, "reinitInBothArmsThenConsume");
    assert!(!outcome.is_divergence(), "{outcome:?}");

    let rejected = r#"
class Handle(val id: Int) { deinit() {} }
fun eat(own h: Handle): Unit {}

fun reinitOnlyOneArmThenReuse(flag: Boolean): Unit {
    var h = Handle(1)
    if (flag) {
        eat(h)
        h = Handle(2)
    } else {
        eat(h)
    }
    eat(h)
}
"#;
    let (shadow, k02) = run_suite(rejected);
    assert_eq!(
        shadow_of(&shadow, "reinitOnlyOneArmThenReuse"),
        &ShadowOutcome::Agree { rejected: true }
    );
    assert_eq!(
        k02_of(&k02, "reinitOnlyOneArmThenReuse"),
        &K02Outcome::AgreeDiagnostics { rejected_count: 1 }
    );
}

#[test]
fn k03_k04_multi_local_branch_moves_preserve_diagnostic_order_and_labels() {
    let rejected = r#"
class Handle(val id: Int) { deinit() {} }
fun eat(own h: Handle): Unit {}
fun touchTwo(inout a: Handle, inout b: Handle): Unit {}

fun twoHandlesMovedInOppositeArmsThenReused(flag: Boolean): Unit {
    val a = Handle(1)
    val b = Handle(2)
    if (flag) {
        eat(a)
    } else {
        eat(b)
    }
    eat(a)
    eat(b)
}

fun branchMoveFollowedByExclusiveAliasConflict(flag: Boolean): Unit {
    var a = Handle(1)
    var b = Handle(2)
    if (flag) {
        eat(a)
    }
    eat(a)
    touchTwo(&b, &b)
}
"#;
    let (shadow, k02) = run_suite(rejected);
    for name in [
        "twoHandlesMovedInOppositeArmsThenReused",
        "branchMoveFollowedByExclusiveAliasConflict",
    ] {
        assert_eq!(
            shadow_of(&shadow, name),
            &ShadowOutcome::Agree { rejected: true },
            "shadow mismatch for {name}"
        );
        assert_eq!(
            k02_of(&k02, name),
            &K02Outcome::AgreeDiagnostics { rejected_count: 2 },
            "k02 mismatch for {name}"
        );
    }
}

#[test]
fn k04_when_reinit_and_overwrite_cleanup_match_frontend() {
    let accepted = r#"
class Pure(val id: Int)
class Handle(val id: Int) { deinit() {} }
fun eatHandle(own h: Handle): Unit {}

fun whenOverwriteThenKeep(tag: Int): Int {
    var h = Handle(1)
    var p = Pure(2)
    when (tag) {
        0 -> {
            h = Handle(10)
            p = Pure(20)
        }
        else -> {
            eatHandle(h)
            h = Handle(30)
        }
    }
    return h.id + p.id
}
"#;
    let (shadow, k02) = run_suite(accepted);
    assert_eq!(
        shadow_of(&shadow, "whenOverwriteThenKeep"),
        &ShadowOutcome::Agree { rejected: false }
    );
    let outcome = k02_of(&k02, "whenOverwriteThenKeep");
    assert!(!outcome.is_divergence(), "{outcome:?}");

    let rejected = r#"
class Handle(val id: Int) { deinit() {} }
fun eatHandle(own h: Handle): Unit {}

fun whenMoveTwoDistinctArmsThenReuseBoth(tag: Int): Unit {
    val first = Handle(1)
    val second = Handle(2)
    when (tag) {
        0 -> eatHandle(first)
        1 -> eatHandle(second)
        else -> {}
    }
    eatHandle(first)
    eatHandle(second)
}
"#;
    let (shadow, k02) = run_suite(rejected);
    assert_eq!(
        shadow_of(&shadow, "whenMoveTwoDistinctArmsThenReuseBoth"),
        &ShadowOutcome::Agree { rejected: true }
    );
    assert_eq!(
        k02_of(&k02, "whenMoveTwoDistinctArmsThenReuseBoth"),
        &K02Outcome::AgreeDiagnostics { rejected_count: 2 }
    );
}
