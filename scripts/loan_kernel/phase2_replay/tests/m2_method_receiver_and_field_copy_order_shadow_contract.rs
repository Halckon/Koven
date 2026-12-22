//! P1 / M2 成员方法接收者读取、同调用字段复制顺序与值类方法组合影子契约测试。
//!
//! 严格位于 ADR-0048 离线只读影子边界内：核对 MoveOnly 类非拥有成员方法读取、
//! 同调用 Copyable 字段 `own` 复制与共享借用冲突（`L0135`）/移出后读取（`L0131`）顺序敏感性，
//! 以及 `value class` 方法搭配 MoveOnly 根的影子一致。

use lang_frontend::{
    analysis::{UnitSourceDescriptor, analyze_basic_unit_ownership, analyze_unit_names},
    ownership_checking::{
        CompilationUnitOwnership,
        kernel_projection::shadow::{ShadowOutcome, kernel_verdicts},
    },
    source::SourceMap,
    type_checking::{check_compilation_unit_types, standard_environments},
};

const PRE: &str = r#"
class Res(val id: Int) {
    fun peek(): Int = this.id
}
value class Scale(val factor: Int) {
    fun apply(n: Int): Int = this.factor * n
}
fun eat(own r: Res): Unit {}
fun useInt(n: Int): Unit {}
fun pair(n: Int, own r: Res): Unit {}
fun pairOwn(own n: Int, own r: Res): Unit {}
fun pairRev(own r: Res, n: Int): Unit {}
"#;

fn run_shadow(source: &str, name: &str, expected: ShadowOutcome) -> CompilationUnitOwnership {
    let mut sources = SourceMap::new();
    let id = sources.add_source("m2_receiver_field_order.ko", source).unwrap();
    let (names_env, types_env) = standard_environments();
    let snapshot = analyze_unit_names(
        sources,
        vec![UnitSourceDescriptor::memory_document(id)],
        names_env,
    )
    .unwrap();
    assert!(
        snapshot.parsed_files()[0].diagnostics().is_empty(),
        "parse failed:\n{source}"
    );
    let names = snapshot.validated_names().unwrap();
    let inputs = snapshot.inputs();
    let typed =
        check_compilation_unit_types(snapshot.sources(), &inputs, names, &types_env).unwrap();
    assert!(
        typed.diagnostics().is_empty(),
        "typecheck failed:\n{source}\n{:?}",
        typed.diagnostics()
    );
    let verdicts = kernel_verdicts(snapshot.sources(), &inputs, snapshot.names(), &typed, &[id]);
    let (_, owned) =
        analyze_basic_unit_ownership(snapshot.sources(), &inputs, names, &types_env, typed)
            .unwrap()
            .into_result()
            .unwrap();
    let diagnostics = owned.diagnostics();
    let row = verdicts
        .compare(diagnostics)
        .into_iter()
        .find(|r| r.name == name)
        .expect("missing shadow row");
    assert_eq!(row.outcome, expected, "source:\n{source}\n{diagnostics:?}");
    owned
}

#[test]
fn m2_method_read_on_move_only_class_preserves_root_for_subsequent_consume_shadow_contract() {
    // 合法：多次调用非拥有成员方法 r.peek() 不消费 r，后续 eat(r) 合法。
    let valid = format!(
        "{PRE}\nfun f(own r: Res) {{ val a = r.peek(); val b = r.peek(); useInt(a + b); eat(r) }}\n"
    );
    run_shadow(&valid, "f", ShadowOutcome::Agree { rejected: false });

    // 拒绝：消费 r 后再调用 r.peek() -> L0131，影子一致。
    let bad = format!(
        "{PRE}\nfun f(own r: Res) {{ eat(r); useInt(r.peek()) }}\n"
    );
    let owned = run_shadow(&bad, "f", ShadowOutcome::Agree { rejected: true });
    assert_eq!(owned.diagnostics()[0].code().to_string(), "L0131");
}

#[test]
fn m2_copyable_field_read_alongside_whole_root_consume_order_shadow_contract() {
    // 合法：own Copyable 形参先复制 r.id，再按值消费整根 r。
    let valid = format!("{PRE}\nfun f(own r: Res) {{ pairOwn(r.id, r) }}\n");
    run_shadow(&valid, "f", ShadowOutcome::Agree { rejected: false });

    // 拒绝 1：共享借用形参借出 r.id 后同调用移出整根 r -> L0135 活跃借用冲突，影子一致。
    let loan_conflict = format!("{PRE}\nfun f(own r: Res) {{ pair(r.id, r) }}\n");
    let owned_loan = run_shadow(&loan_conflict, "f", ShadowOutcome::Agree { rejected: true });
    assert_eq!(owned_loan.diagnostics()[0].code().to_string(), "L0135");

    // 拒绝 2：同调用中先按值消费整根 r，再读取 r.id -> L0131，影子一致。
    let after_move = format!("{PRE}\nfun f(own r: Res) {{ pairRev(r, r.id) }}\n");
    let owned_move = run_shadow(&after_move, "f", ShadowOutcome::Agree { rejected: true });
    assert_eq!(owned_move.diagnostics()[0].code().to_string(), "L0131");
}

#[test]
fn m2_value_class_method_with_move_only_root_across_branches_shadow_contract() {
    // 合法：Copyable value class 方法在调用前读取 r.id，随后按值交付 r。
    let valid = format!(
        "{PRE}\nfun f(s: Scale, flag: Boolean, own r: Res) {{ if (flag) {{ pairOwn(s.apply(r.id), r) }} else {{ useInt(s.apply(r.peek())); eat(r) }} }}\n"
    );
    run_shadow(&valid, "f", ShadowOutcome::Agree { rejected: false });

    // 拒绝：先消费 r 再调用 s.apply(r.id) -> L0131，影子一致。
    let bad = format!(
        "{PRE}\nfun f(s: Scale, own r: Res) {{ eat(r); useInt(s.apply(r.id)) }}\n"
    );
    let owned = run_shadow(&bad, "f", ShadowOutcome::Agree { rejected: true });
    assert_eq!(owned.diagnostics()[0].code().to_string(), "L0131");
}
