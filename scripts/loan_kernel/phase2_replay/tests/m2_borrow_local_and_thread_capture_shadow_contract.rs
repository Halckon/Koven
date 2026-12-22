//! P1 / M2 持久 borrow 局部、for 循环借用与闭包捕获影子契约测试。
//!
//! 严格位于 ADR-0048 离线只读影子边界内：核对 `borrow val` 整根/字段链生命周期、
//! `for (x in xs)` 迭代源借用冲突、闭包共享/独占捕获区间与 `move` 闭包非法所有权捕获。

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
class Holder(var a: Leaf, var b: Leaf)
fun readLeaf(x: Leaf): Unit {}
fun mutLeaf(inout x: Leaf): Unit {}
fun takeLeaf(own x: Leaf): Unit {}
fun readHolder(h: Holder): Unit {}
fun mutHolder(inout h: Holder): Unit {}
fun takeHolder(own h: Holder): Unit {}
fun takeList(own xs: MutableList<Leaf>): Unit {}
fun mutEntry(inout x: Leaf): Unit {}
"#;

fn run_shadow(source: &str, name: &str, expected: ShadowOutcome) -> CompilationUnitOwnership {
    let mut sources = SourceMap::new();
    let id = sources.add_source("m2_borrow_capture.ko", source).unwrap();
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
fn m2_persistent_borrow_local_and_for_loop_conflict_shadow_contract() {
    for (body, rejected) in [
        // 整根 borrow val 存活期间阻止 inout 与 move，最后使用后释放。
        ("borrow val p = h; readHolder(p); mutHolder(&h); takeHolder(h)", false),
        ("borrow val p = h; mutHolder(&h); readHolder(p)", true),
        ("borrow val p = h; takeHolder(h); readHolder(p)", true),
        // 字段链 borrow val 允许修改互不相交的兄弟字段，但阻止同字段与整根消费。
        ("borrow val p = h.a; mutLeaf(&h.b); readLeaf(p)", false),
        ("borrow val p = h.a; mutLeaf(&h.a); readLeaf(p)", true),
        ("borrow val p = h.a; takeHolder(h); readLeaf(p)", true),
        // borrow val 结束后即可整根移出。
        ("borrow val p = h.a; readLeaf(p); takeHolder(h)", false),
    ] {
        let source = format!("{PRE}\nfun f(own h0: Holder) {{ var h = h0; {body} }}\n");
        run_shadow(&source, "f", ShadowOutcome::Agree { rejected });
    }

    // for 循环迭代源借用：循环体内禁止修改/消费 xs，循环结束后允许消费 xs。
    for (body, rejected) in [
        ("for (x in xs) { readLeaf(x) }; takeList(xs)", false),
        ("for (x in xs) { mutEntry(&xs[0]) }", true),
        ("for (x in xs) { takeList(xs) }", true),
    ] {
        let source = format!(
            "{PRE}\nfun f() {{ val xs = mutableListOf(Leaf(1), Leaf(2)); {body} }}\n"
        );
        run_shadow(&source, "f", ShadowOutcome::Agree { rejected });
    }
}

#[test]
fn m2_closure_shared_capture_and_immutable_capture_shadow_contract() {
    for (body, rejected) in [
        // 共享捕获：闭包存活期间允许并发共享读取与多个共享闭包共存，禁止 inout 与 move；最后调用后释放。
        (
            "val g = { readHolder(h) }; readHolder(h); g(); mutHolder(&h); takeHolder(h)",
            false,
        ),
        (
            "val g = { readHolder(h) }; val k = { readHolder(h) }; g(); k(); takeHolder(h)",
            false,
        ),
        ("val g = { readHolder(h) }; mutHolder(&h); g()", true),
        ("val g = { readHolder(h) }; takeHolder(h); g()", true),
    ] {
        let source = format!("{PRE}\nfun f(own h0: Holder) {{ var h = h0; {body} }}\n");
        run_shadow(&source, "f", ShadowOutcome::Agree { rejected });
    }

    // v1 闭包禁止对捕获绑定发起 inout 可变借用 -> L0135，影子一致。
    let immutable_capture = format!(
        "{PRE}\nfun f(own h0: Holder) {{ var h = h0; val g = {{ mutHolder(&h) }}; g() }}\n"
    );
    let owned = run_shadow(
        &immutable_capture,
        "f",
        ShadowOutcome::Agree { rejected: true },
    );
    assert_eq!(owned.diagnostics()[0].code().to_string(), "L0135");
}

#[test]
fn m2_move_closure_owned_capture_and_failure_order_shadow_contract() {
    // move 闭包消费自有局部后再次使用原根 -> L0131，影子一致。
    let move_then_use = format!(
        "{PRE}\nfun f(own h: Holder) {{ val g = move {{ readHolder(h) }}; g(); readHolder(h) }}\n"
    );
    let owned = run_shadow(
        &move_then_use,
        "f",
        ShadowOutcome::Agree { rejected: true },
    );
    assert_eq!(owned.diagnostics()[0].code().to_string(), "L0131");

    // move 闭包非法按所有权捕获 borrow/inout 形参 -> 拒绝且影子一致。
    for param in ["h: Holder", "inout h: Holder"] {
        let illegal_capture = format!(
            "{PRE}\nfun f({param}) {{ val g = move {{ readHolder(h) }}; g() }}\n"
        );
        let owned = run_shadow(
            &illegal_capture,
            "f",
            ShadowOutcome::Agree { rejected: true },
        );
        assert_eq!(owned.diagnostics()[0].code().to_string(), "L0138");
    }

    // move 闭包同时捕获两个自有局部，首个在形成前已被移动 -> 先报 L0131 且影子一致。
    let two_captures = format!(
        "{PRE}\nfun f(own a: Leaf, own b: Leaf) {{ takeLeaf(a); val g = move {{ readLeaf(a); readLeaf(b) }}; g() }}\n"
    );
    let owned = run_shadow(
        &two_captures,
        "f",
        ShadowOutcome::Agree { rejected: true },
    );
    assert_eq!(owned.diagnostics()[0].code().to_string(), "L0131");
}
