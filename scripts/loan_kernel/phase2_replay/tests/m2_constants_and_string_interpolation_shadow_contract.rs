//! P1 / M2 字符串插值求值序、二元算术/比较操作数消费与常量混合影子契约测试。
//!
//! 严格位于 ADR-0048 离线只读影子边界内：核对字符串插值从左到右求值、插值内控制表达式移动、
//! 以及二元运算操作数从左到右求值的所有权影子一致性（`L0131`）。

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
fun eat(own r: R): Unit {}
fun lookInt(r: R): Int = r.id
fun eatInt(own r: R): Int = 0
fun useStr(s: String): Unit {}
fun useInt(n: Int): Unit {}
fun useBool(b: Boolean): Unit {}
"#;

fn run_shadow(source: &str, name: &str, expected: ShadowOutcome) -> CompilationUnitOwnership {
    let mut sources = SourceMap::new();
    let id = sources.add_source("m2_interpolation.ko", source).unwrap();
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
fn m2_string_interpolation_order_and_branch_move_shadow_contract() {
    // 合法：插值仅读取字段，或先读后移。
    for func in [
        "fun f(own h: R) { val s = \"${h.id}\"; useStr(s); eat(h) }",
        "fun f(own h: R) { val s = \"${lookInt(h)}-${eatInt(h)}\"; useStr(s) }",
        "fun f(own h: R, d: Boolean) { val s = \"${if (d) h.id else 0}\"; useStr(s); eat(h) }",
    ] {
        let source = format!("{PRE}\n{func}\n");
        run_shadow(&source, "f", ShadowOutcome::Agree { rejected: false });
    }

    // 拒绝：插值前孔消费后孔读取、或插值内 MoveOnly 分支移出后外部复用 -> L0131，影子一致。
    for func in [
        "fun f(own h: R) { val s = \"${eatInt(h)}-${lookInt(h)}\"; useStr(s) }",
        "fun f(own h: R, d: Boolean) { val s = \"${(if (d) h else R(1)).id}\"; useStr(s); eat(h) }",
    ] {
        let source = format!("{PRE}\n{func}\n");
        let owned = run_shadow(&source, "f", ShadowOutcome::Agree { rejected: true });
        assert_eq!(owned.diagnostics()[0].code().to_string(), "L0131", "{func}");
    }
}

#[test]
fn m2_binary_arithmetic_and_comparison_operand_order_shadow_contract() {
    // 合法：左操作数共享读取，右操作数消费。
    for func in [
        "fun f(own h: R) { useInt(lookInt(h) + eatInt(h)) }",
        "fun f(own h: R) { useBool(lookInt(h) == eatInt(h)) }",
        "fun f(own h: R) { useInt((1 + lookInt(h)) * (eatInt(h) + 2)) }",
    ] {
        let source = format!("{PRE}\n{func}\n");
        run_shadow(&source, "f", ShadowOutcome::Agree { rejected: false });
    }

    // 拒绝：左操作数先消费，右操作数再读取 -> L0131，影子一致。
    for func in [
        "fun f(own h: R) { useInt(eatInt(h) + lookInt(h)) }",
        "fun f(own h: R) { useBool(eatInt(h) < lookInt(h)) }",
        "fun f(own h: R) { useInt((1 + eatInt(h)) * (lookInt(h) + 2)) }",
    ] {
        let source = format!("{PRE}\n{func}\n");
        let owned = run_shadow(&source, "f", ShadowOutcome::Agree { rejected: true });
        assert_eq!(owned.diagnostics()[0].code().to_string(), "L0131", "{func}");
    }
}

#[test]
fn m2_integer_constant_folded_indices_conflict_shadow_contract() {
    // 常量折叠等价下标（1 与 1 + 0）指向同一元素槽：同时 inout 拒绝，不同常量下标放行。
    let pre = "class R(val id: Int)\nfun swap(inout a: R, inout b: R): Unit {}\n";
    let disjoint = format!(
        "{pre}fun f() {{ val xs = mutableListOf(R(1), R(2)); swap(&xs[0], &xs[1]) }}\n"
    );
    run_shadow(&disjoint, "f", ShadowOutcome::Agree { rejected: false });

    let aliased = format!(
        "{pre}fun f() {{ val xs = mutableListOf(R(1), R(2)); swap(&xs[1], &xs[0 + 1]) }}\n"
    );
    run_shadow(&aliased, "f", ShadowOutcome::Agree { rejected: true });
}
