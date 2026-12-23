//! P1 / M2 两阶段可变接收者预约、接收者可写性与字段重借用影子契约测试。
//!
//! 严格位于 ADR-0048 离线只读影子边界内：核对 `inout fun` 两阶段接收者预约与冲突、
//! `val`/`var`/`borrow`/`inout` 接收者可写性（`L0134`）以及 `var`/`val` 字段重借用一致性。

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
class Box1(var value: Int) {
    fun read(): Int = this.value
    inout fun write(delta: Int): Unit { this.value = delta }
    inout fun bumpAndRead(): Int { this.value = this.value + 1; return this.value }
}
class Holder(var a: Box1, val b: Box1)
fun eatBox(own b: Box1): Int = 0
"#;

fn run_shadow(source: &str, name: &str, expected: ShadowOutcome) -> CompilationUnitOwnership {
    let mut sources = SourceMap::new();
    let id = sources.add_source("m2_two_phase.ko", source).unwrap();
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
fn m2_two_phase_mutable_receiver_reservation_shadow_contract() {
    // 合法：两阶段预约期间允许对接收者做共享读取（`b.read()`），随后激活独占写入。
    let valid_two_phase = format!("{PRE}\nfun f() {{ var b = Box1(1); b.write(b.read()) }}\n");
    run_shadow(
        &valid_two_phase,
        "f",
        ShadowOutcome::Agree { rejected: false },
    );

    // 拒绝：预约期间消费接收者或再次发起独占可变调用均冲突且影子一致。
    for body in ["b.write(eatBox(b))", "b.write(b.bumpAndRead())"] {
        let source = format!("{PRE}\nfun f() {{ var b = Box1(1); {body} }}\n");
        run_shadow(&source, "f", ShadowOutcome::Agree { rejected: true });
    }
}

#[test]
fn m2_receiver_writability_val_vs_var_vs_borrow_shadow_contract() {
    // 合法：`inout` 形参、`own` 所有权形参与 `var` 局部均可调用 `inout fun` 方法。
    for func in [
        "fun f(inout b: Box1) { b.write(1) }",
        "fun f(own b: Box1) { b.write(1) }",
        "fun f(own b0: Box1) { var b = b0; b.write(1) }",
    ] {
        let source = format!("{PRE}\n{func}\n");
        run_shadow(&source, "f", ShadowOutcome::Agree { rejected: false });
    }

    // 拒绝：`borrow` 只读形参调用 `inout fun` 报 L0134 且影子一致。
    let borrow_receiver = format!("{PRE}\nfun f(b: Box1) {{ b.write(1) }}\n");
    let owned = run_shadow(
        &borrow_receiver,
        "f",
        ShadowOutcome::Agree { rejected: true },
    );
    assert_eq!(owned.diagnostics()[0].code().to_string(), "L0134");
}

#[test]
fn m2_field_reborrow_and_mutable_field_write_shadow_contract() {
    let field_pre = format!("{PRE}\nfun mutBox(inout b: Box1): Unit {{}}\n");

    // 合法：单跳 `var` 字段在 `own`/`inout`/`var` 所有者上允许 `inout` 实参借用。
    for func in [
        "fun f() { var h = Holder(Box1(1), Box1(2)); mutBox(&h.a) }",
        "fun f(inout h: Holder) { mutBox(&h.a) }",
        "fun f(own h: Holder) { mutBox(&h.a) }",
    ] {
        let source = format!("{field_pre}\n{func}\n");
        run_shadow(&source, "f", ShadowOutcome::Agree { rejected: false });
    }

    // 拒绝：不可变 `val` 字段或 `borrow` 所有者上的 `var` 字段均不可作为 `inout` 实参 -> L0134。
    for func in [
        "fun f() { var h = Holder(Box1(1), Box1(2)); mutBox(&h.b) }",
        "fun f(h: Holder) { mutBox(&h.a) }",
    ] {
        let source = format!("{field_pre}\n{func}\n");
        let owned = run_shadow(&source, "f", ShadowOutcome::Agree { rejected: true });
        assert_eq!(owned.diagnostics()[0].code().to_string(), "L0134", "{func}");
    }

    // 边界：对字段接收者直接调用 `inout fun`（`h.a.write(3)`）当前必须显式 fail-closed 为 OutOfScope。
    let field_receiver_call =
        format!("{PRE}\nfun f() {{ var h = Holder(Box1(1), Box1(2)); h.a.write(3) }}\n");
    run_shadow(
        &field_receiver_call,
        "f",
        ShadowOutcome::OutOfScope {
            reason: "general: exclusive borrow of an untracked place".to_string(),
        },
    );
}
