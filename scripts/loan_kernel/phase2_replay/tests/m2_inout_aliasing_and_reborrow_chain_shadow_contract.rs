//! P1 / M2 `inout` 同调别名冲突、重借用链与覆写/移出限制影子契约测试。
//!
//! 严格位于 ADR-0048 离线只读影子边界内：核对同调双 `inout`/读写混用别名冲突（`L0135`）、
//! `inout` 形参派生 `borrow val` 重借用与覆写放行、以及禁止从 `inout` 形参移出（`L0133`）。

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
fun mk(): Res = Res(1)
fun look(r: Res): Unit {}
fun eat(own r: Res): Unit {}
fun poke(inout r: Res): Unit {}
fun swap(inout a: Res, inout b: Res): Unit {}
fun readAndInout(a: Res, inout b: Res): Unit {}
"#;

fn run_shadow(source: &str, name: &str, expected: ShadowOutcome) -> CompilationUnitOwnership {
    let mut sources = SourceMap::new();
    let id = sources.add_source("m2_inout_aliasing.ko", source).unwrap();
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
fn m2_inout_same_call_aliasing_and_distinct_roots_shadow_contract() {
    // 合法：互不相同的可变局部可同时以 inout 传入。
    let distinct = format!("{PRE}\nfun f() {{ var a = mk(); var b = mk(); swap(&a, &b) }}\n");
    run_shadow(&distinct, "f", ShadowOutcome::Agree { rejected: false });

    // 拒绝：同一局部在同调中重复 inout 或同时共享+inout -> L0135，影子一致。
    for body in ["swap(&a, &a)", "readAndInout(a, &a)"] {
        let source = format!("{PRE}\nfun f() {{ var a = mk(); {body} }}\n");
        let owned = run_shadow(&source, "f", ShadowOutcome::Agree { rejected: true });
        assert_eq!(owned.diagnostics()[0].code().to_string(), "L0135", "{body}");
    }
}

#[test]
fn m2_inout_parameter_reborrow_and_overwrite_shadow_contract() {
    // 合法：inout 形参重借用结束后可再次 inout，也可直接覆写新值。
    for func in [
        "fun f(inout x: Res) { borrow val p = x; look(p); poke(&x) }",
        "fun f(inout x: Res) { x = mk(); look(x) }",
    ] {
        let source = format!("{PRE}\n{func}\n");
        run_shadow(&source, "f", ShadowOutcome::Agree { rejected: false });
    }

    // 拒绝：重借用仍存活时对 inout 形参再次 inout 或覆写 -> L0135，影子一致。
    for func in [
        "fun f(inout x: Res) { borrow val p = x; poke(&x); look(p) }",
        "fun f(inout x: Res) { borrow val p = x; x = mk(); look(p) }",
    ] {
        let source = format!("{PRE}\n{func}\n");
        let owned = run_shadow(&source, "f", ShadowOutcome::Agree { rejected: true });
        assert_eq!(owned.diagnostics()[0].code().to_string(), "L0135", "{func}");
    }
}

#[test]
fn m2_inout_parameter_cannot_be_moved_out_shadow_contract() {
    // 拒绝：inout 形参不可直接移出给 own 槽 -> L0133，影子一致。
    let move_inout = format!("{PRE}\nfun f(inout x: Res) {{ eat(x) }}\n");
    let owned = run_shadow(&move_inout, "f", ShadowOutcome::Agree { rejected: true });
    assert_eq!(owned.diagnostics()[0].code().to_string(), "L0133");
}
