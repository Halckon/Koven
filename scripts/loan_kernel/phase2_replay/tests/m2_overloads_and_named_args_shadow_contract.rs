//! P1 / M2 同名函数重载、命名实参重排求值序与重载模式分派影子契约测试。
//!
//! 严格位于 ADR-0048 离线只读影子边界内：核对同文件同名重载函数的独立影子结论、
//! 命名实参按源码书写顺序求值、以及按形参模式分派的借用/所有权重载一致性。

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
fun look(r: Res): Unit {}
fun eat(own r: Res): Unit {}
fun lookInt(r: Res): Int = r.id
fun eatInt(own r: Res): Int = 0
fun pair(first: Int, second: Int): Unit {}
fun mixed(keep: Res, own drop: Res): Unit {}
fun handle(r: Res): Unit {}
fun handle(own r: Res, tag: Int): Unit {}
"#;

fn run_shadow(source: &str, name: &str, expected: ShadowOutcome) -> CompilationUnitOwnership {
    let mut sources = SourceMap::new();
    let id = sources.add_source("m2_overloads.ko", source).unwrap();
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
fn m2_same_name_overloads_yield_independent_shadow_verdicts() {
    let source = r#"
class Res(val id: Int)
fun eat(own r: Res): Unit {}
fun f(own h: Res) { eat(h); eat(h) }
fun f(own h: Res, n: Int) { eat(h) }
"#;
    let mut sources = SourceMap::new();
    let id = sources.add_source("overloads.ko", source).unwrap();
    let (names_env, types_env) = standard_environments();
    let snapshot = analyze_unit_names(
        sources,
        vec![UnitSourceDescriptor::memory_document(id)],
        names_env,
    )
    .unwrap();
    let names = snapshot.validated_names().unwrap();
    let inputs = snapshot.inputs();
    let typed =
        check_compilation_unit_types(snapshot.sources(), &inputs, names, &types_env).unwrap();
    assert!(typed.diagnostics().is_empty());
    let verdicts = kernel_verdicts(snapshot.sources(), &inputs, snapshot.names(), &typed, &[id]);
    let (_, owned) =
        analyze_basic_unit_ownership(snapshot.sources(), &inputs, names, &types_env, typed)
            .unwrap()
            .into_result()
            .unwrap();
    assert_eq!(owned.diagnostics().len(), 1);
    assert_eq!(owned.diagnostics()[0].code().to_string(), "L0131");

    let rows: Vec<_> = verdicts
        .compare(owned.diagnostics())
        .into_iter()
        .filter(|r| r.name == "f")
        .map(|r| r.outcome)
        .collect();
    assert_eq!(
        rows,
        vec![
            ShadowOutcome::Agree { rejected: true },
            ShadowOutcome::Agree { rejected: false },
        ]
    );
}

#[test]
fn m2_named_argument_reordering_evaluation_order_shadow_contract() {
    // 命名实参按源码书写顺序求值：先写 lookInt(h) 再写 eatInt(h) 允许，颠倒则报 L0131。
    let ok_order = format!(
        "{PRE}\nfun f(own h: Res) {{ pair(second = lookInt(h), first = eatInt(h)) }}\n"
    );
    run_shadow(&ok_order, "f", ShadowOutcome::Agree { rejected: false });

    let bad_order = format!(
        "{PRE}\nfun f(own h: Res) {{ pair(second = eatInt(h), first = lookInt(h)) }}\n"
    );
    let owned = run_shadow(&bad_order, "f", ShadowOutcome::Agree { rejected: true });
    assert_eq!(owned.diagnostics()[0].code().to_string(), "L0131");

    // 命名实参绑定对应形参模式：drop 为 own，keep 为 borrow。
    let keep_survives = format!(
        "{PRE}\nfun f(own a: Res, own b: Res) {{ mixed(drop = b, keep = a); look(a) }}\n"
    );
    run_shadow(&keep_survives, "f", ShadowOutcome::Agree { rejected: false });

    let drop_consumed = format!(
        "{PRE}\nfun f(own a: Res, own b: Res) {{ mixed(drop = b, keep = a); look(b) }}\n"
    );
    let owned = run_shadow(&drop_consumed, "f", ShadowOutcome::Agree { rejected: true });
    assert_eq!(owned.diagnostics()[0].code().to_string(), "L0131");
}

#[test]
fn m2_overload_dispatch_mode_selection_shadow_contract() {
    // 1 参重载为 borrow，调用后仍可消费 h。
    let borrow_overload = format!("{PRE}\nfun f(own h: Res) {{ handle(h); eat(h) }}\n");
    run_shadow(
        &borrow_overload,
        "f",
        ShadowOutcome::Agree { rejected: false },
    );

    // 2 参重载为 own，调用后再次消费 h -> L0131，影子一致。
    let own_overload = format!("{PRE}\nfun f(own h: Res) {{ handle(h, 1); eat(h) }}\n");
    let owned = run_shadow(&own_overload, "f", ShadowOutcome::Agree { rejected: true });
    assert_eq!(owned.diagnostics()[0].code().to_string(), "L0131");
}
