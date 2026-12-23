//! P1 / M2 非 Copyable 组件移出（`L0132`/`L0133`/`L0136`）与容器借用局部影子契约测试。
//!
//! 严格位于 ADR-0048 离线只读影子边界内：核对 `own` 所有者字段移出（`L0132`）、
//! `inout`/`borrow` 所有者字段移出（`L0133`）、容器元素移出（`L0136`）与容器 `borrow val` 冲突（`L0135`）。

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
class R(val id: Int)
class H(var r: R, val n: Int)
fun look(r: R): Unit {}
fun take(own r: R): Unit {}
fun mutR(inout r: R): Unit {}
fun lookList(xs: MutableList<R>): Unit {}
fun takeList(own xs: MutableList<R>): Unit {}
fun useInt(n: Int): Unit {}
"#;

fn run_shadow(source: &str, name: &str, expected: ShadowOutcome) -> CompilationUnitOwnership {
    let mut sources = SourceMap::new();
    let id = sources.add_source("m2_components.ko", source).unwrap();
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
fn m2_non_copyable_field_component_move_is_rejected_across_modes() {
    // own 所有者字段部分移出报 L0132；inout/borrow 所有者字段移出报 L0133，均与影子一致。
    for (func, code) in [
        ("fun f(own h: H) { val x = h.r; take(x) }", "L0132"),
        ("fun f(inout h: H) { take(h.r) }", "L0133"),
        ("fun f(h: H) { take(h.r) }", "L0133"),
    ] {
        let source = format!("{PRE}\n{func}\n");
        let owned = run_shadow(&source, "f", ShadowOutcome::Agree { rejected: true });
        assert_eq!(owned.diagnostics()[0].code().to_string(), code, "{func}");
    }

    // 对照：Copyable 字段可自由复制读取。
    let copy_field = format!("{PRE}\nfun f(h: H) {{ val a = h.n; val b = h.n; useInt(a + b) }}\n");
    run_shadow(&copy_field, "f", ShadowOutcome::Agree { rejected: false });
}

#[test]
fn m2_non_copyable_container_element_move_is_rejected_with_l0136() {
    // 非 Copyable 容器元素不可直接移出或作为 borrow val 初始化移出 -> L0136，影子一致。
    for func in [
        "fun f(own xs: MutableList<R>) { val x = xs[0]; take(x) }",
        "fun f(own xs: List<R>) { take(xs[0]) }",
        "fun f() { val xs = mutableListOf(R(1), R(2)); borrow val e = xs[0]; look(e) }",
    ] {
        let source = format!("{PRE}\n{func}\n");
        let owned = run_shadow(&source, "f", ShadowOutcome::Agree { rejected: true });
        assert_eq!(owned.diagnostics()[0].code().to_string(), "L0136", "{func}");
    }

    // 对照：Copyable 元素（Int）可自由复制。
    let copy_elem = format!(
        "{PRE}\nfun f(own ns: MutableList<Int>) {{ val a = ns[0]; val b = ns[0]; useInt(a + b) }}\n"
    );
    run_shadow(&copy_elem, "f", ShadowOutcome::Agree { rejected: false });
}

#[test]
fn m2_persistent_container_borrow_local_holds_elements_until_last_use() {
    // 合法：borrow val p = xs 使用结束后，可修改元素或整根消费容器。
    let released = format!(
        "{PRE}\nfun f() {{ val xs = mutableListOf(R(1), R(2)); borrow val p = xs; lookList(p); mutR(&xs[0]); takeList(xs) }}\n"
    );
    run_shadow(&released, "f", ShadowOutcome::Agree { rejected: false });

    // 拒绝：容器借用仍存活期间整根消费容器或独占借用元素 -> L0135，影子一致。
    for body in [
        "borrow val p = xs; takeList(xs); lookList(p)",
        "borrow val p = xs; mutR(&xs[0]); lookList(p)",
    ] {
        let source = format!(
            "{PRE}\nfun f() {{ val xs = mutableListOf(R(1), R(2)); {body} }}\n"
        );
        let owned = run_shadow(&source, "f", ShadowOutcome::Agree { rejected: true });
        assert_eq!(owned.diagnostics()[0].code().to_string(), "L0135", "{body}");
    }
}
