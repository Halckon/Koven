//! P1 / E02 标准库集合边界（Copyable 索引读取 vs MoveOnly 容器消费）只读影子契约测试。
//!
//! 严格位于 ADR-0048 离线只读影子边界内：核对 Copyable `Array<Int>` 重复索引读取、
//! MoveOnly 容器 `Array<Res>` 借用/移出后使用（`L0131`）与可空 Copyable 回退搭配 MoveOnly 兄弟根的影子一致。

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
class Res(val id: Int)
fun useInt(n: Int): Unit {}
fun lookArr(xs: Array<Res>): Unit {}
fun eatArr(own xs: Array<Res>): Unit {}
fun eat(own r: Res): Unit {}
"#;

fn run_shadow(source: &str, name: &str, expected: ShadowOutcome) -> CompilationUnitOwnership {
    let mut sources = SourceMap::new();
    let id = sources.add_source("e02_collections.ko", source).unwrap();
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
fn e02_copyable_array_repeated_index_reads_preserve_container_shadow_contract() {
    let valid = format!(
        "{PRE}\nfun f(xs: Array<Int>, flag: Boolean) {{ val a = xs[0]; val b = if (flag) {{ xs[1] }} else {{ xs[0] }}; useInt(a + b) }}\n"
    );
    run_shadow(&valid, "f", ShadowOutcome::Agree { rejected: false });
}

#[test]
fn e02_move_only_array_borrow_then_consume_vs_use_after_move_shadow_contract() {
    // 合法：借用读取 Array<Res> 后再按值消费整根。
    let valid = format!(
        "{PRE}\nfun f(own xs: Array<Res>) {{ lookArr(xs); lookArr(xs); eatArr(xs) }}\n"
    );
    run_shadow(&valid, "f", ShadowOutcome::Agree { rejected: false });

    // 拒绝：按值消费 Array<Res> 后再次借用或消费 -> L0131，影子一致。
    for tail in ["lookArr(xs)", "eatArr(xs)"] {
        let bad = format!("{PRE}\nfun f(own xs: Array<Res>) {{ eatArr(xs); {tail} }}\n");
        let owned = run_shadow(&bad, "f", ShadowOutcome::Agree { rejected: true });
        assert_eq!(owned.diagnostics()[0].code().to_string(), "L0131", "{tail}");
    }
}

#[test]
fn e02_copyable_array_index_with_move_only_sibling_branch_shadow_contract() {
    // 合法：Copyable 数组读取与可空回退不消费 MoveOnly 兄弟根 r。
    let valid = format!(
        "{PRE}\nfun f(xs: Array<Int>, opt: Int?, own r: Res) {{ val n = opt ?: xs[0]; useInt(n); eat(r) }}\n"
    );
    run_shadow(&valid, "f", ShadowOutcome::Agree { rejected: false });

    // 拒绝：分支内消费 r 后外层复用 r -> L0131，影子一致。
    let bad = format!(
        "{PRE}\nfun f(xs: Array<Int>, flag: Boolean, own r: Res) {{ if (flag) {{ useInt(xs[0]); eat(r) }}; eat(r) }}\n"
    );
    let owned = run_shadow(&bad, "f", ShadowOutcome::Agree { rejected: true });
    assert_eq!(owned.diagnostics()[0].code().to_string(), "L0131");
}
