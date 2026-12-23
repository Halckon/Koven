//! P1 / M2 多根早退 Elvis、`if` 早退分叉与 `when` 安全属性组合影子契约测试。
//!
//! 严格位于 ADR-0048 离线只读影子边界内：核对多 MoveOnly 形参与 `a ?: return` 早退链、
//! `if` 早退路径保护兄弟路径，以及 `enum class` `when` 结合可空安全属性访问的影子一致。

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
value class Info(val code: Int)
enum class State { Ready, Wait }
fun look(r: Res): Unit {}
fun eat(own r: Res): Unit {}
fun useInt(n: Int): Unit {}
"#;

fn run_shadow(source: &str, name: &str, expected: ShadowOutcome) -> CompilationUnitOwnership {
    let mut sources = SourceMap::new();
    let id = sources.add_source("m2_early_return_elvis.ko", source).unwrap();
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
fn m2_multi_root_early_return_leaves_remaining_roots_valid_on_fallthrough_shadow_contract() {
    // 合法：a ?: return 早退仅消费 a，直落路径可继续消费 x 与 b。
    let valid = format!(
        "{PRE}\nfun f(own a: Res?, own b: Res): Int {{ val x = a ?: return 0; eat(x); eat(b); return 1 }}\n"
    );
    run_shadow(&valid, "f", ShadowOutcome::Agree { rejected: false });

    // 拒绝：早退前已消费 b，直落路径再复用 b -> L0131，影子一致。
    let bad = format!(
        "{PRE}\nfun f(own a: Res?, own b: Res): Int {{ eat(b); val x = a ?: return 0; eat(x); eat(b); return 1 }}\n"
    );
    let owned = run_shadow(&bad, "f", ShadowOutcome::Agree { rejected: true });
    assert_eq!(owned.diagnostics()[0].code().to_string(), "L0131");
}

#[test]
fn m2_elvis_early_return_inside_if_branch_preserves_sibling_path_shadow_contract() {
    // 合法：if 分支必返回，分支内消费 b 不影响外层直落路径消费 b。
    let valid = format!(
        "{PRE}\nfun f(flag: Boolean, own a: Res?, own b: Res): Int {{ if (flag) {{ val x = a ?: return 1; eat(x); eat(b); return 2 }}; eat(b); return 3 }}\n"
    );
    run_shadow(&valid, "f", ShadowOutcome::Agree { rejected: false });

    // 拒绝：if 分支未返回时消费了 b，外层直落路径再次消费 b -> L0131，影子一致。
    let bad = format!(
        "{PRE}\nfun f(flag: Boolean, own a: Res?, own b: Res): Int {{ if (flag) {{ val x = a ?: return 1; eat(x); eat(b) }}; eat(b); return 3 }}\n"
    );
    let owned = run_shadow(&bad, "f", ShadowOutcome::Agree { rejected: true });
    assert_eq!(owned.diagnostics()[0].code().to_string(), "L0131");
}

#[test]
fn m2_when_with_elvis_and_safe_property_on_copyable_carrier_shadow_contract() {
    // 合法：when 各臂结合 Copyable 安全属性访问并对称处理 MoveOnly 根 r。
    let valid = format!(
        "{PRE}\nfun f(s: State, info: Info?, own r: Res) {{\n    when (s) {{\n        State.Ready -> {{ useInt(info?.code ?: 0); eat(r) }}\n        State.Wait -> {{ look(r); eat(r) }}\n    }}\n}}\n"
    );
    run_shadow(&valid, "f", ShadowOutcome::Agree { rejected: false });

    // 拒绝：when 仅在一臂消费 r 后外部复用 r -> L0131，影子一致。
    let bad = format!(
        "{PRE}\nfun f(s: State, info: Info?, own r: Res) {{\n    when (s) {{\n        State.Ready -> {{ useInt(info?.code ?: 0); eat(r) }}\n        State.Wait -> {{ look(r) }}\n    }}\n    eat(r)\n}}\n"
    );
    let owned = run_shadow(&bad, "f", ShadowOutcome::Agree { rejected: true });
    assert_eq!(owned.diagnostics()[0].code().to_string(), "L0131");
}
