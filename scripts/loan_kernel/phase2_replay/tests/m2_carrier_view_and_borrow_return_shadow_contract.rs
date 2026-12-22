//! P1 / M2 借用返回来源链（`from source`）、多形参来源选择与并发借用返回影子契约测试。
//!
//! 严格位于 ADR-0048 离线只读影子边界内：核对多层 `borrow ... from source` 转发、
//! 错误来源拒绝（`L0162`）、多形参来源精准绑定与多个并发借用返回的根生命周期保持（`L0135`）。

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
class Box1(val text: String)
fun pick(source: Box1): borrow String from source = source.text
fun forward(source: Box1): borrow String from source = pick(source)
fun pickFirst(a: Box1, b: Box1): borrow String from a = a.text
fun pickSecond(a: Box1, b: Box1): borrow String from b = b.text
fun readStr(s: String): Unit {}
fun takeBox(own b: Box1): Unit {}
"#;

fn run_shadow(source: &str, name: &str, expected: ShadowOutcome) -> CompilationUnitOwnership {
    let mut sources = SourceMap::new();
    let id = sources.add_source("m2_borrow_return.ko", source).unwrap();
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
fn m2_borrow_return_chain_and_invalid_origin_shadow_contract() {
    // 合法：通过中间转发函数返回声明来源的借用，且调用方在最后使用借用后释放源根。
    for func in [
        "fun f(a: Box1): borrow String from a = forward(a)",
        "fun f(own a: Box1) { borrow val s = forward(a); readStr(s); takeBox(a) }",
    ] {
        let source = format!("{PRE}\n{func}\n");
        run_shadow(&source, "f", ShadowOutcome::Agree { rejected: false });
    }

    // 拒绝：返回借用源自另一形参 b 或源自局部临时值 -> L0162，影子一致。
    for func in [
        "fun f(a: Box1, b: Box1): borrow String from a = forward(b)",
        "fun f(a: Box1): borrow String from a { val t = Box1(\"tmp\"); return pick(t) }",
    ] {
        let source = format!("{PRE}\n{func}\n");
        let owned = run_shadow(&source, "f", ShadowOutcome::Agree { rejected: true });
        assert_eq!(owned.diagnostics()[0].code().to_string(), "L0162", "{func}");
    }

    // 拒绝：调用方在借用返回局部仍存活时消费原根 -> L0135，影子一致。
    let conflict = format!(
        "{PRE}\nfun f(own a: Box1) {{ borrow val s = forward(a); takeBox(a); readStr(s) }}\n"
    );
    let owned = run_shadow(&conflict, "f", ShadowOutcome::Agree { rejected: true });
    assert_eq!(owned.diagnostics()[0].code().to_string(), "L0135");
}

#[test]
fn m2_multi_param_borrow_return_origin_selection_shadow_contract() {
    // 合法：仅锁定被声明为来源的形参，非来源形参可在借用存活期间自由消费。
    for body in [
        "borrow val s = pickFirst(x, y); takeBox(y); readStr(s); takeBox(x)",
        "borrow val s = pickSecond(x, y); takeBox(x); readStr(s); takeBox(y)",
    ] {
        let source = format!("{PRE}\nfun f(own x: Box1, own y: Box1) {{ {body} }}\n");
        run_shadow(&source, "f", ShadowOutcome::Agree { rejected: false });
    }

    // 拒绝：在借用存活期间消费被声明为来源的那个形参 -> L0135，影子一致。
    for body in [
        "borrow val s = pickFirst(x, y); takeBox(x); readStr(s)",
        "borrow val s = pickSecond(x, y); takeBox(y); readStr(s)",
    ] {
        let source = format!("{PRE}\nfun f(own x: Box1, own y: Box1) {{ {body} }}\n");
        let owned = run_shadow(&source, "f", ShadowOutcome::Agree { rejected: true });
        assert_eq!(owned.diagnostics()[0].code().to_string(), "L0135", "{body}");
    }
}

#[test]
fn m2_concurrent_borrow_returns_hold_root_until_all_end() {
    // 合法：两个源自同一根的并发借用返回均结束使用后再消费原根。
    let both_ended = format!(
        "{PRE}\nfun f(own a: Box1) {{ borrow val s1 = pick(a); borrow val s2 = forward(a); readStr(s1); readStr(s2); takeBox(a) }}\n"
    );
    run_shadow(&both_ended, "f", ShadowOutcome::Agree { rejected: false });

    // 拒绝：任一并发借用返回仍存活时消费原根 -> L0135，影子一致。
    for body in [
        "borrow val s1 = pick(a); borrow val s2 = forward(a); readStr(s1); takeBox(a); readStr(s2)",
        "borrow val s1 = pick(a); borrow val s2 = forward(a); readStr(s2); takeBox(a); readStr(s1)",
    ] {
        let source = format!("{PRE}\nfun f(own a: Box1) {{ {body} }}\n");
        let owned = run_shadow(&source, "f", ShadowOutcome::Agree { rejected: true });
        assert_eq!(owned.diagnostics()[0].code().to_string(), "L0135", "{body}");
    }
}
