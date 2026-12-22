//! P1 / M2 字段写入、兄弟字段借用隔离与字段可写性影子契约测试。
//!
//! 严格位于 ADR-0048 离线只读影子边界内：核对字段直接覆盖写入与活跃 `borrow val` 的冲突隔离
//! （`L0135`）、`borrow` 所有者字段写入拒绝、以及字段赋值 RHS 求值序（`L0131`）。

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
class Leaf(val id: Int)
class Holder(var a: Leaf, var b: Leaf)
fun readLeaf(x: Leaf): Unit {}
fun takeLeaf(own x: Leaf): Unit {}
fun readHolder(h: Holder): Unit {}
fun takeHolder(own h: Holder): Unit {}
fun makeFromRead(x: Leaf): Leaf = Leaf(x.id + 1)
"#;

fn run_shadow(source: &str, name: &str, expected: ShadowOutcome) -> CompilationUnitOwnership {
    let mut sources = SourceMap::new();
    let id = sources.add_source("m2_field_writes.ko", source).unwrap();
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
    let observed = match expected {
        ShadowOutcome::Agree { rejected: true } => &diagnostics[..diagnostics.len().min(1)],
        _ => diagnostics,
    };
    let row = verdicts
        .compare(observed)
        .into_iter()
        .find(|r| r.name == name)
        .expect("missing shadow row");
    assert_eq!(row.outcome, expected, "source:\n{source}\n{diagnostics:?}");
    owned
}

#[test]
fn m2_field_write_and_sibling_borrow_isolation_shadow_contract() {
    // 合法：直接覆盖可变字段，或在借用 h.a 期间写入互不相交的兄弟字段 h.b。
    for body in [
        "h.a = Leaf(3); readLeaf(h.a)",
        "borrow val p = h.a; h.b = Leaf(3); readLeaf(p)",
        "borrow val p = h.a; readLeaf(p); h.a = Leaf(3); readLeaf(h.a)",
    ] {
        let source = format!(
            "{PRE}\nfun f() {{ var h = Holder(Leaf(1), Leaf(2)); {body} }}\n"
        );
        run_shadow(&source, "f", ShadowOutcome::Agree { rejected: false });
    }

    // 拒绝：借用 h.a 或整根 h 仍存活时写入 h.a -> L0135，影子一致。
    for body in [
        "borrow val p = h.a; h.a = Leaf(3); readLeaf(p)",
        "borrow val p = h; h.a = Leaf(3); readHolder(p)",
    ] {
        let source = format!(
            "{PRE}\nfun f() {{ var h = Holder(Leaf(1), Leaf(2)); {body} }}\n"
        );
        let owned = run_shadow(&source, "f", ShadowOutcome::Agree { rejected: true });
        assert_eq!(owned.diagnostics()[0].code().to_string(), "L0135", "{body}");
    }
}

#[test]
fn m2_field_write_writability_and_rhs_consumption_shadow_contract() {
    // 合法：own / inout 所有者上的 var 字段允许赋值写入。
    for func in [
        "fun f(own h: Holder) { h.a = Leaf(3) }",
        "fun f(inout h: Holder) { h.a = Leaf(3) }",
    ] {
        let source = format!("{PRE}\n{func}\n");
        run_shadow(&source, "f", ShadowOutcome::Agree { rejected: false });
    }

    // 拒绝：RHS 移出 x 给 h.a 后复用 x -> L0131；borrow 所有者写入字段 -> 拒绝且影子一致。
    let rhs_reuse = format!(
        "{PRE}\nfun f() {{ var h = Holder(Leaf(1), Leaf(2)); val x = Leaf(3); h.a = x; takeLeaf(x) }}\n"
    );
    let owned = run_shadow(&rhs_reuse, "f", ShadowOutcome::Agree { rejected: true });
    assert_eq!(owned.diagnostics()[0].code().to_string(), "L0131");

    let borrow_write = format!("{PRE}\nfun f(h: Holder) {{ h.a = Leaf(3) }}\n");
    run_shadow(&borrow_write, "f", ShadowOutcome::Agree { rejected: true });
}

#[test]
fn m2_field_write_rhs_evaluation_order_shadow_contract() {
    // 合法：RHS 先共享读取 h.a，完成后再写入覆盖 h.a。
    let read_then_overwrite = format!(
        "{PRE}\nfun f() {{ var h = Holder(Leaf(1), Leaf(2)); h.a = makeFromRead(h.a); readLeaf(h.a) }}\n"
    );
    run_shadow(
        &read_then_overwrite,
        "f",
        ShadowOutcome::Agree { rejected: false },
    );

    // 拒绝：所有者 h 已被整根消费后再写入字段 h.a -> L0131，影子一致。
    let write_after_move = format!(
        "{PRE}\nfun f() {{ var h = Holder(Leaf(1), Leaf(2)); takeHolder(h); h.a = Leaf(3) }}\n"
    );
    let owned = run_shadow(&write_after_move, "f", ShadowOutcome::Agree { rejected: true });
    assert_eq!(owned.diagnostics()[0].code().to_string(), "L0131");
}
