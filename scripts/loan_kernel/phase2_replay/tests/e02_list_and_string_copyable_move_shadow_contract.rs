//! P1 / E02 `String` 与 `List` 集合边界只读影子契约测试。
//!
//! 严格位于 ADR-0048 离线只读影子边界内：核对 Copyable `String` 重复读取与 `List<Int>` 借用/传值、
//! 以及 MoveOnly `List<Res>` 借用后消费与移出后复用（`L0131`）在前端与内核之间的影子一致。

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
fun useStr(s: String): Unit {}
fun useInt(n: Int): Unit {}
fun lookList(xs: List<Res>): Unit {}
fun eatList(own xs: List<Res>): Unit {}
fun eat(own r: Res): Unit {}
"#;

fn run_shadow(source: &str, name: &str, expected: ShadowOutcome) -> CompilationUnitOwnership {
    let mut sources = SourceMap::new();
    let id = sources.add_source("e02_list_string.ko", source).unwrap();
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
fn e02_string_copyable_reads_and_move_only_sibling_shadow_contract() {
    // 合法：String 为 Copyable，可多次传值并在分支内配合 MoveOnly 根 r 使用。
    let valid = format!(
        "{PRE}\nfun f(s: String, flag: Boolean, own r: Res) {{ useStr(s); if (flag) {{ useStr(s) }}; eat(r) }}\n"
    );
    run_shadow(&valid, "f", ShadowOutcome::Agree { rejected: false });

    // 拒绝：分支消费 r 后外部复用 r -> L0131，影子一致。
    let bad = format!(
        "{PRE}\nfun f(s: String, flag: Boolean, own r: Res) {{ if (flag) {{ useStr(s); eat(r) }}; eat(r) }}\n"
    );
    let owned = run_shadow(&bad, "f", ShadowOutcome::Agree { rejected: true });
    assert_eq!(owned.diagnostics()[0].code().to_string(), "L0131");
}

#[test]
fn e02_list_of_move_only_borrow_then_consume_vs_use_after_move_shadow_contract() {
    // 合法：多次共享读取 List<Res> 后按值消费整根。
    let valid = format!(
        "{PRE}\nfun f(own xs: List<Res>) {{ lookList(xs); lookList(xs); eatList(xs) }}\n"
    );
    run_shadow(&valid, "f", ShadowOutcome::Agree { rejected: false });

    // 拒绝：消费 List<Res> 后继续借用或再次消费 -> L0131，影子一致。
    for tail in ["lookList(xs)", "eatList(xs)"] {
        let bad = format!("{PRE}\nfun f(own xs: List<Res>) {{ eatList(xs); {tail} }}\n");
        let owned = run_shadow(&bad, "f", ShadowOutcome::Agree { rejected: true });
        assert_eq!(owned.diagnostics()[0].code().to_string(), "L0131", "{tail}");
    }
}

#[test]
fn e02_list_of_int_index_and_nullable_fallback_shadow_contract() {
    // 合法：Copyable List<Int> 索引与可空 Int? 回退搭配 MoveOnly 兄弟根 r。
    let valid = format!(
        "{PRE}\nfun f(xs: List<Int>, opt: Int?, own r: Res) {{ val n = opt ?: xs[0]; useInt(n); eat(r) }}\n"
    );
    run_shadow(&valid, "f", ShadowOutcome::Agree { rejected: false });

    // 拒绝：先消费 r 再在分支内读取 r.id -> L0131，影子一致。
    let bad = format!(
        "{PRE}\nfun f(xs: List<Int>, own r: Res) {{ eat(r); useInt(xs[0] + r.id) }}\n"
    );
    let owned = run_shadow(&bad, "f", ShadowOutcome::Agree { rejected: true });
    assert_eq!(owned.diagnostics()[0].code().to_string(), "L0131");
}
