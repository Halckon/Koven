//! P1 / M2 循环求值序、同调参数求值与分组/可空提升移动影子契约测试。
//!
//! 严格位于 ADR-0048 离线只读影子边界内：核对 `while` 守卫与嵌套循环重赋、
//! 同调参数左到右求值顺序、两阶段多实参预约以及括号分组/可空提升的移动一致性。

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
class Box1(var value: Int) {
    fun read(): Int = this.value
    inout fun add2(a: Int, b: Int): Unit { this.value = this.value + a + b }
}
fun mk(): Res = Res(1)
fun look(r: Res): Unit {}
fun check(r: Res): Boolean = true
fun eat(own r: Res): Unit {}
fun takeBool(own r: Res): Boolean = true
fun lookInt(r: Res): Int = r.id
fun eatInt(own r: Res): Int = 0
fun mutInt(inout r: Res): Int = 0
fun eatBox(own b: Box1): Int = 0
fun pair(a: Int, b: Int): Unit {}
"#;

fn run_shadow(source: &str, name: &str, expected: ShadowOutcome) -> CompilationUnitOwnership {
    let mut sources = SourceMap::new();
    let id = sources.add_source("m2_loop_order.ko", source).unwrap();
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
fn m2_while_guard_evaluation_order_and_nested_loop_shadow_contract() {
    // 合法：守卫只借用读取；嵌套循环每次消费后均在回边前重赋。
    for func in [
        "fun f() { val h = mk(); while (check(h)) { look(h) }; eat(h) }",
        "fun f(c: Boolean, d: Boolean) { var h = mk(); while (c) { while (d) { eat(h); h = mk() } }; eat(h) }",
    ] {
        let source = format!("{PRE}\n{func}\n");
        run_shadow(&source, "f", ShadowOutcome::Agree { rejected: false });
    }

    // 拒绝：守卫消费 h 后循环体再次读取；嵌套循环内消费外层 h 未重赋 -> L0131。
    for func in [
        "fun f() { val h = mk(); while (takeBool(h)) { look(h) } }",
        "fun f(c: Boolean, d: Boolean) { val h = mk(); while (c) { while (d) { eat(h) } } }",
    ] {
        let source = format!("{PRE}\n{func}\n");
        let owned = run_shadow(&source, "f", ShadowOutcome::Agree { rejected: true });
        assert_eq!(owned.diagnostics()[0].code().to_string(), "L0131", "{func}");
    }
}

#[test]
fn m2_same_call_argument_order_and_two_phase_multi_arg_shadow_contract() {
    // 合法：先共享读取再消费；先释放共享借用再 inout；两阶段接收者预约期允许多个共享读取实参。
    for func in [
        "fun f(own h: Res) { pair(lookInt(h), eatInt(h)) }",
        "fun f(own h0: Res) { var h = h0; pair(lookInt(h), mutInt(&h)) }",
        "fun f() { var b = Box1(1); b.add2(b.read(), b.read()) }",
    ] {
        let source = format!("{PRE}\n{func}\n");
        run_shadow(&source, "f", ShadowOutcome::Agree { rejected: false });
    }

    // 拒绝：先消费后读取或 inout -> L0131；两阶段接收者预约期第二实参消费接收者 -> 拒绝且影子一致。
    for func in [
        "fun f(own h: Res) { pair(eatInt(h), lookInt(h)) }",
        "fun f(own h0: Res) { var h = h0; pair(eatInt(h), mutInt(&h)) }",
    ] {
        let source = format!("{PRE}\n{func}\n");
        let owned = run_shadow(&source, "f", ShadowOutcome::Agree { rejected: true });
        assert_eq!(owned.diagnostics()[0].code().to_string(), "L0131", "{func}");
    }
    let reserved_move = format!(
        "{PRE}\nfun f() {{ var b = Box1(1); b.add2(b.read(), eatBox(b)) }}\n"
    );
    run_shadow(&reserved_move, "f", ShadowOutcome::Agree { rejected: true });
}

#[test]
fn m2_grouped_consume_and_nullable_upcast_move_shadow_contract() {
    // 合法：括号分组或可空提升移出后仅消费新目标。
    for func in [
        "fun f(own h: Res) { eat((h)) }",
        "fun f(own h: Res) { val x: Res? = h; eat(x!!) }",
    ] {
        let source = format!("{PRE}\n{func}\n");
        run_shadow(&source, "f", ShadowOutcome::Agree { rejected: false });
    }

    // 拒绝：括号分组移出、括号分支移出、可空提升移出后复用原根 -> L0131，影子一致。
    for func in [
        "fun f(own h: Res) { eat((h)); look(h) }",
        "fun f(c: Boolean, own a: Res, own b: Res) { val y = (if (c) (a) else (b)); eat(y); look(a) }",
        "fun f(own h: Res) { val x: Res? = h; eat(h) }",
    ] {
        let source = format!("{PRE}\n{func}\n");
        let owned = run_shadow(&source, "f", ShadowOutcome::Agree { rejected: true });
        assert_eq!(owned.diagnostics()[0].code().to_string(), "L0131", "{func}");
    }
}
