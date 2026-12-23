//! P1 / E02 `IntRange` 循环、可空泛型 `value class` 载体与范围判等影子契约测试。
//!
//! 严格位于 ADR-0048 离线只读影子边界内：核对 `for (i in 0..3)` 循环读取 vs 移出 MoveOnly 根、
//! `Holder<Int>?` 安全访问 vs `Holder<Res>?` Elvis 消费，以及 `(0..3) == (0..3)` 分支的影子一致。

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
value class Holder<T>(val v: T)
fun mk(): Res = Res(1)
fun look(r: Res): Unit {}
fun eat(own r: Res): Unit {}
fun eatHolder(own h: Holder<Res>): Unit {}
fun useInt(n: Int): Unit {}
"#;

fn run_shadow(source: &str, name: &str, expected: ShadowOutcome) -> CompilationUnitOwnership {
    let mut sources = SourceMap::new();
    let id = sources.add_source("e02_range_holder.ko", source).unwrap();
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
fn e02_int_range_for_loop_read_vs_move_shadow_contract() {
    // 合法：0..3 循环内仅借用读取 r，循环外消费 r。
    let valid = format!(
        "{PRE}\nfun f(own r: Res) {{ for (i in 0..3) {{ useInt(i); look(r) }}; eat(r) }}\n"
    );
    run_shadow(&valid, "f", ShadowOutcome::Agree { rejected: false });

    // 拒绝：0..3 循环内直接消费 r 且无重赋 -> L0131，影子一致。
    let bad = format!(
        "{PRE}\nfun f(own r: Res) {{ for (i in 0..3) {{ useInt(i); eat(r) }} }}\n"
    );
    let owned = run_shadow(&bad, "f", ShadowOutcome::Agree { rejected: true });
    assert_eq!(owned.diagnostics()[0].code().to_string(), "L0131");
}

#[test]
fn e02_nullable_generic_value_class_copyable_vs_move_only_shadow_contract() {
    // 合法：Copyable Holder<Int>? 可多次安全访问；MoveOnly Holder<Res>? 经 Elvis 消费一次。
    let valid_copy = format!(
        "{PRE}\nfun f(h: Holder<Int>?, own r: Res) {{ useInt(h?.v ?: 0); useInt(h?.v ?: 1); eat(r) }}\n"
    );
    run_shadow(&valid_copy, "f", ShadowOutcome::Agree { rejected: false });

    let valid_move = format!(
        "{PRE}\nfun f(own h: Holder<Res>?) {{ val x = h ?: Holder(mk()); eatHolder(x) }}\n"
    );
    run_shadow(&valid_move, "f", ShadowOutcome::Agree { rejected: false });

    // 拒绝：MoveOnly Holder<Res>? 经 Elvis 消费后复用 h -> L0131，影子一致。
    let bad_move = format!(
        "{PRE}\nfun f(own h: Holder<Res>?) {{ val x = h ?: Holder(mk()); eatHolder(x); val y = h ?: Holder(mk()); eatHolder(y) }}\n"
    );
    let owned = run_shadow(&bad_move, "f", ShadowOutcome::Agree { rejected: true });
    assert_eq!(owned.diagnostics()[0].code().to_string(), "L0131");
}

#[test]
fn e02_range_equality_branch_with_move_only_root_shadow_contract() {
    // 合法：整数范围判等分支早退，不影响直落路径消费 r。
    let valid = format!(
        "{PRE}\nfun f(own r: Res) {{ if ((0..3) == (0..3)) {{ eat(r); return }}; eat(r) }}\n"
    );
    run_shadow(&valid, "f", ShadowOutcome::Agree { rejected: false });

    // 拒绝：去掉 return 后双路径汇合处再次消费 r -> L0131，影子一致。
    let bad = format!(
        "{PRE}\nfun f(own r: Res) {{ if ((0..3) == (0..3)) {{ eat(r) }}; eat(r) }}\n"
    );
    let owned = run_shadow(&bad, "f", ShadowOutcome::Agree { rejected: true });
    assert_eq!(owned.diagnostics()[0].code().to_string(), "L0131");
}
