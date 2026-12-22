//! P1 / M2 字段链、顺序容器元素访问与带索引借用返回影子契约测试。
//!
//! 严格位于 ADR-0048 离线只读影子边界内：先算 `kernel_verdicts`，再消费同轮 Phase 2 产物运行
//! `analyze_basic_unit_ownership` 并核对 `ShadowOutcome::Agree` 与主/次级诊断区间。

use lang_frontend::{
    analysis::{UnitSourceDescriptor, analyze_basic_unit_ownership, analyze_unit_names},
    diagnostic::DiagnosticDetail,
    ownership_checking::{
        CompilationUnitOwnership,
        kernel_projection::shadow::{ShadowOutcome, kernel_verdicts},
    },
    source::SourceMap,
    type_checking::{check_compilation_unit_types, standard_environments},
};

const PRE: &str = r#"
class Entry(val key: Int)
fun takeList(own xs: MutableList<Entry>): Unit {}
fun takeEntry(own e: Entry): Unit {}
fun mutEntry(inout e: Entry): Unit {}
fun pairInout(inout a: Entry, inout b: Entry): Unit {}
fun readAndMut(a: Entry, inout b: Entry): Unit {}
fun sharePair(a: Entry, b: Entry): Unit {}
"#;

fn run_shadow(source: &str, name: &str, expected: ShadowOutcome) -> CompilationUnitOwnership {
    let mut sources = SourceMap::new();
    let id = sources.add_source("m2_elements.ko", source).unwrap();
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
fn m2_element_and_field_chain_access_matrix_agrees_with_frontend() {
    for (body, rejected) in [
        ("pairInout(&xs[0], &xs[1])", false),
        ("pairInout(&xs[1], &xs[(+0x1)])", true),
        ("pairInout(&xs[0], &xs[i])", true),
        ("readAndMut(xs[0], &xs[1])", false),
        ("readAndMut(xs[0], &xs[0])", true),
        ("sharePair(xs[i], xs[i])", false),
        ("mutEntry(&xs[0]); takeList(xs)", false),
        ("takeList(xs); mutEntry(&xs[0])", true),
        ("borrow val b = xs; b[0] = Entry(9)", true),
        ("for (e in xs) { mutEntry(&xs[1]) }", true),
        ("val r = Entry(3); xs[0] = r; takeEntry(r)", true),
    ] {
        let source = format!(
            "{PRE}\nfun f(i: Int) {{ val xs = mutableListOf(Entry(1), Entry(2)); {body} }}\n"
        );
        run_shadow(&source, "f", ShadowOutcome::Agree { rejected });
    }

    // 字段链元素写入：自有可变容器通过，只读借用根与下标中移出父对象均拒绝且影子一致。
    for (source, rejected) in [
        (
            "class Entry(val key: Int)\nclass Bag(var xs: MutableList<Entry>)\nclass Wrap(var bag: Bag)\n\
             fun f(own w: Wrap, own e: Entry) { w.bag.xs[0] = e }",
            false,
        ),
        (
            "class Entry(val key: Int)\nclass Bag(var xs: MutableList<Entry>)\n\
             fun f(b: Bag, own e: Entry) { b.xs[0] = e }",
            true,
        ),
        (
            "class Entry(val key: Int)\nclass Bag(var xs: MutableList<Entry>)\n\
             fun eat(own b: Bag): Int = 0\n\
             fun f(own b: Bag, own e: Entry) { b.xs[eat(b)] = e }",
            true,
        ),
    ] {
        run_shadow(source, "f", ShadowOutcome::Agree { rejected });
    }
}

#[test]
fn m2_indexed_field_read_distinguishes_exiting_arm_from_completing_arm() {
    let exiting = r#"
class Holder(val xs: List<Int?>)
fun consume(own h: Holder): Unit {}
fun f(flag: Boolean): Unit {
    val h = Holder(listOf<Int?>(7))
    h.xs[if (flag) { consume(h); return } else 0]!!
}
"#;
    run_shadow(exiting, "f", ShadowOutcome::Agree { rejected: false });

    // 把退出臂的 return 换成 0 后，该臂会到达元素读取并报 L0131，且标签指向 consume(h) 中的 h。
    let completing = exiting.replace("return }", "0 }");
    let owned = run_shadow(&completing, "f", ShadowOutcome::Agree { rejected: true });
    let diag = &owned.diagnostics()[0];
    assert_eq!(diag.code().to_string(), "L0131");
    let target = "h.xs[if (flag) { consume(h); 0 } else 0]";
    let start = completing.find(target).unwrap();
    assert_eq!(
        (diag.primary_span().start(), diag.primary_span().end()),
        (start, start + target.len())
    );
    let Some(DiagnosticDetail::Label(label)) = diag.details().first() else {
        panic!("expected prior-move label");
    };
    let moved = completing.rfind("(h)").unwrap() + 1;
    assert_eq!((label.span().start(), label.span().end()), (moved, moved + 1));
}

#[test]
fn m2_indexed_borrow_return_and_invalid_origin_agree_with_shadow() {
    // 合法：借用返回源自 source，辅助索引实参 xs[0] 仅做共享读取。
    let valid = r#"
class Box1(val text: String)
fun pick(aux: Box1, source: Box1): borrow String from source = source.text
fun f(a: Box1, xs: List<Box1>): borrow String from a = pick(xs[0], a)
"#;
    run_shadow(valid, "f", ShadowOutcome::Agree { rejected: false });

    // 非法来源：返回借用来自另一形参 b 而非声明的 from a -> L0162，影子一致。
    let wrong_origin = r#"
class Box1(val text: String)
fun pick(aux: Box1, source: Box1): borrow String from source = source.text
fun f(a: Box1, b: Box1, xs: List<Box1>): borrow String from a = pick(xs[0], b)
"#;
    let owned = run_shadow(wrong_origin, "f", ShadowOutcome::Agree { rejected: true });
    assert_eq!(owned.diagnostics()[0].code().to_string(), "L0162");
}
