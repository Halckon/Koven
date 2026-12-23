//! P1 / M2 字段实参求值序、整根替换顺序与解构影子契约测试。
//!
//! 严格位于 ADR-0048 离线只读影子边界内：先算 `kernel_verdicts`，再消费同轮 Phase 2 产物运行
//! `analyze_basic_unit_ownership` 并核对 `ShadowOutcome::Agree` 与诊断码/主区间。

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
class Leaf(val id: Int)
class Holder(var a: Leaf, var b: Leaf, val count: Int)
class Outer(var inner: Holder)
fun readLeaf(x: Leaf): Unit {}
fun mutLeaf(inout x: Leaf): Unit {}
fun takeLeaf(own x: Leaf): Unit {}
fun readHolder(h: Holder): Unit {}
fun mutHolder(inout h: Holder): Unit {}
fun takeHolder(own h: Holder): Unit {}
fun pairInout(inout x: Leaf, inout y: Leaf): Unit {}
fun readAndMut(x: Leaf, inout y: Leaf): Unit {}
fun ownAndRead(own x: Leaf, y: Leaf): Unit {}
fun parentAndField(h: Holder, inout x: Leaf): Unit {}
fun useInt(n: Int): Unit {}
fun passThrough(own h: Holder): Holder = h
fun freshHolder(): Holder = Holder(Leaf(10), Leaf(20), 2)
"#;

fn run_shadow(source: &str, name: &str, expected: ShadowOutcome) -> CompilationUnitOwnership {
    let mut sources = SourceMap::new();
    let id = sources.add_source("m2_field_args.ko", source).unwrap();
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
fn m2_same_call_field_arguments_and_partial_move_shadow_contract() {
    for (body, rejected) in [
        // 同调中互不相交的单跳兄弟字段路径（borrow/inout）均允许且影子一致。
        ("pairInout(&h.a, &h.b)", false),
        ("readAndMut(h.a, &h.b)", false),
        // 同调中重叠字段、父子路径冲突与非 Copyable 字段部分移出（L0132）均拒绝且影子一致。
        ("pairInout(&h.a, &h.a)", true),
        ("readAndMut(h.a, &h.a)", true),
        ("ownAndRead(h.a, h.b)", true),
        ("ownAndRead(h.a, h.a)", true),
        ("parentAndField(h, &h.a)", true),
        // Copyable 字段多次复制允许；非 Copyable 字段移出绑定即触发 L0132 拒绝。
        ("val n = h.count; useInt(n); useInt(h.count)", false),
        ("val x = h.a; takeLeaf(x)", true),
    ] {
        let source = format!("{PRE}\nfun f(own h: Holder) {{ {body} }}\n");
        run_shadow(&source, "f", ShadowOutcome::Agree { rejected });
    }

    // 多跳嵌套字段的独占借用超出当前一般投影深度，必须显式 fail-closed 为 OutOfScope 而非静默误判。
    let nested_inout =
        format!("{PRE}\nfun f(own o: Outer) {{ pairInout(&o.inner.a, &o.inner.b) }}\n");
    run_shadow(
        &nested_inout,
        "f",
        ShadowOutcome::OutOfScope {
            reason: "general: exclusive borrow of an untracked place".to_string(),
        },
    );
}

#[test]
fn m2_whole_root_replacement_evaluation_order_shadow_contract() {
    // 合法：RHS 消费旧 h 后再整根替换 h，且随后可正常读取新 h。
    let valid_replace = format!(
        "{PRE}\nfun f() {{ var h = freshHolder(); h = passThrough(h); readHolder(h) }}\n"
    );
    run_shadow(&valid_replace, "f", ShadowOutcome::Agree { rejected: false });

    // 合法：字段借用最后一次使用在整根替换之前结束。
    let ended_borrow = format!(
        "{PRE}\nfun f() {{ var h = freshHolder(); borrow val p = h.a; readLeaf(p); h = freshHolder(); readHolder(h) }}\n"
    );
    run_shadow(&ended_borrow, "f", ShadowOutcome::Agree { rejected: false });

    // 拒绝：字段借用跨越整根替换仍存活，阻止赋值覆盖原根。
    let live_borrow_conflict = format!(
        "{PRE}\nfun f() {{ var h = freshHolder(); borrow val p = h.a; h = freshHolder(); readLeaf(p) }}\n"
    );
    run_shadow(
        &live_borrow_conflict,
        "f",
        ShadowOutcome::Agree { rejected: true },
    );

    // 拒绝：RHS 先读取已移动的 h，求值序下先于赋值目标写回报错（L0131）。
    let rhs_use_after_move = format!(
        "{PRE}\nfun f() {{ var h = freshHolder(); takeHolder(h); h = passThrough(h) }}\n"
    );
    let owned = run_shadow(
        &rhs_use_after_move,
        "f",
        ShadowOutcome::Agree { rejected: true },
    );
    assert_eq!(owned.diagnostics()[0].code().to_string(), "L0131");
}

#[test]
fn m2_value_class_destructuring_and_use_after_destructure_shadow_contract() {
    let base = r#"
class Leaf(val id: Int)
value class MovePair(val first: Leaf, val second: Leaf)
value class CopyPair(val x: Int, val y: Int)
fun takeLeaf(own x: Leaf): Unit {}
fun takeMovePair(own p: MovePair): Unit {}
fun useCopyPair(p: CopyPair): Unit {}
fun useInt(n: Int): Unit {}
"#;

    // 合法：MoveOnly value class 按字段名解构出两个字段并分别消费。
    let valid_move_destructure = format!(
        "{base}\nfun f(own p: MovePair) {{ val (first, second) = p; takeLeaf(first); takeLeaf(second) }}\n"
    );
    run_shadow(
        &valid_move_destructure,
        "f",
        ShadowOutcome::Agree { rejected: false },
    );

    // 拒绝：MoveOnly value class 解构后再次消费原根 p。
    let use_after_destructure = format!(
        "{base}\nfun f(own p: MovePair) {{ val (first, second) = p; takeLeaf(first); takeLeaf(second); takeMovePair(p) }}\n"
    );
    let owned = run_shadow(
        &use_after_destructure,
        "f",
        ShadowOutcome::Agree { rejected: true },
    );
    assert_eq!(owned.diagnostics()[0].code().to_string(), "L0131");

    // 合法：Copyable value class 解构后原根仍可继续读取。
    let copy_destructure = format!(
        "{base}\nfun f(c: CopyPair) {{ val (x, y) = c; useInt(x); useInt(y); useCopyPair(c) }}\n"
    );
    run_shadow(
        &copy_destructure,
        "f",
        ShadowOutcome::Agree { rejected: false },
    );
}
