//! SPEC-1054 的影子回归。先计算投影，再消费同一轮 Phase 2 产物跑正式检查。
//! 除主区间和错误码外，影子对照还核对内核给出的冲突来源区间。
use lang_frontend::{
    analysis::{UnitSourceDescriptor, analyze_basic_unit_ownership, analyze_unit_names},
    ownership_checking::{
        CompilationUnitOwnership,
        kernel_projection::shadow::{ShadowOutcome, kernel_verdicts},
    },
    source::SourceMap,
    type_checking::{check_compilation_unit_types, standard_environments},
};

#[path = "general_element_access/fields.rs"]
mod fields;

const PRE: &str = "class R(val n: Int)
fun take(own xs: MutableList<R>) {}
fun takeR(own r: R) {}
fun mut(inout r: R) {}
fun pair(inout a: R, inout b: R) {}
fun read(a: R, inout b: R) {}
fun write(inout a: R, b: R) {}
fun share(a: R, b: R) {}
fun whole(xs: MutableList<R>, inout r: R) {}
fun all(inout xs: MutableList<R>, r: R) {}
fun outer(a: R, own done: Unit) {}
fun run(g: () -> Unit) { g() }
fun nullable(n: Int?, inout m: Int) {}
";

fn compare(source: &str, name: &str, rejected: bool) {
    check(source, name, ShadowOutcome::Agree { rejected });
}

fn check(source: &str, name: &str, expected: ShadowOutcome) -> CompilationUnitOwnership {
    let mut sources = SourceMap::new();
    let id = sources.add_source("elements.ko", source).unwrap();
    let (names, types) = standard_environments();
    let snapshot = analyze_unit_names(
        sources,
        vec![UnitSourceDescriptor::memory_document(id)],
        names,
    )
    .unwrap();
    assert!(
        snapshot.parsed_files()[0].diagnostics().is_empty(),
        "{source}"
    );
    let names = snapshot.validated_names().unwrap();
    let inputs = snapshot.inputs();
    let typed = check_compilation_unit_types(snapshot.sources(), &inputs, names, &types).unwrap();
    assert!(
        typed.diagnostics().is_empty(),
        "{source}\n{:?}",
        typed.diagnostics()
    );
    let verdicts = kernel_verdicts(snapshot.sources(), &inputs, snapshot.names(), &typed, &[id]);
    let (_, owned) =
        analyze_basic_unit_ownership(snapshot.sources(), &inputs, names, &types, typed)
            .unwrap()
            .into_result()
            .unwrap();
    // 本组反例只有被测函数会被拒绝。只交付首条诊断，避免后续实参的错误掩盖前序错误。
    let diagnostics = owned.diagnostics();
    let observed = match expected {
        ShadowOutcome::Agree { rejected: true } => &diagnostics[..diagnostics.len().min(1)],
        _ => diagnostics,
    };
    let row = verdicts
        .compare(observed)
        .into_iter()
        .find(|row| row.name == name)
        .unwrap();
    assert_eq!(row.outcome, expected, "{source}\n{:?}", owned.diagnostics());
    owned
}

#[test]
fn containers_and_container_pass_are_compared() {
    compare(
        include_str!(
            "../../../../crates/lang-frontend/tests/fixtures/phase2/type-pass/sequential-containers.ko"
        ),
        "containers",
        false,
    );
    compare(
        include_str!(
            "../../../../crates/lang-frontend/tests/fixtures/phase3/ownership-pass/basic.ko"
        ),
        "containerPass",
        false,
    );
}

#[test]
fn element_and_whole_root_permissions_are_independent() {
    for (body, rejected) in [
        ("pair(&xs[1], &xs[(+0x1)])", true),
        ("pair(&xs[1], &xs[-1])", false),
        ("pair(&xs[0], &xs[i])", true),
        ("pair(&xs[i], &xs[j])", true),
        ("pair(&xs[0], &xs[1 + 2])", true),
        ("read(xs[1], &xs[0])", false),
        ("read(xs[1], &xs[1])", true),
        ("write(&xs[0], (xs[1]))", false),
        ("write(&xs[0], (xs)[0])", true),
        ("share(xs[i], xs[i])", false),
        ("whole(xs, &xs[1])", true),
        ("xs[0] = R(2); xs.add(R(3))", true),
        ("xs[0] = R(2); all(&xs, R(3))", true),
        ("mut(&xs[0]); take(xs)", false),
        ("take(xs); mut(&(xs)[0])", true),
        ("take(xs); (xs)[0] = R(2)", true),
        ("take(xs); share((xs)[0], R(3))", true),
        ("val r = R(1); xs[0] = r; takeR(r)", true),
        ("borrow val b = xs; xs[0] = R(2); share(b[1], b[0])", true),
        ("borrow val b = xs; share(b[1], b[0]); xs[0] = R(2)", false),
        ("for (x in xs) { mut(&xs[1]) }", true),
        ("run({ xs[0] = R(2) })", true),
        ("run({ mut(&xs[1]) })", true),
        ("outer(xs[0], (xs[0] = R(2)))", true),
        ("outer(xs[1], mut(&xs[0x1]))", true),
        ("outer(xs[i], (xs[0] = R(2)))", true),
    ] {
        compare(
            &format!("{PRE}fun f(i: Int, j: Int) {{ val xs = mutableListOf(R(1), R(2)); {body} }}"),
            "f",
            rejected,
        );
    }
}

#[test]
fn element_writes_respect_parameter_modes_and_existing_loans() {
    for (param, body, rejected) in [
        ("own xs", "pair(&xs[0], &xs[1])", false),
        ("inout xs", "pair(&xs[0], &xs[1])", false),
        ("inout xs", "all(&xs, xs[1])", true),
        ("xs", "mut(&xs[1])", true),
        ("xs", "xs[0] = R(2)", true),
        ("xs", "run({ xs[0] = R(2) })", true),
        ("xs", "run({ mut(&xs[1]) })", true),
    ] {
        compare(
            &format!("{PRE}fun f({param}: MutableList<R>) {{ {body} }}"),
            "f",
            rejected,
        );
    }
}

#[test]
fn immutable_root_assignment_keeps_its_existing_boundary() {
    let source = format!(
        "{PRE}fun f() {{ val xs = mutableListOf(R(1)); xs[0] = R(2); xs = mutableListOf(R(3)) }}"
    );
    let owned = check(
        &source,
        "f",
        ShadowOutcome::OutOfScope {
            reason: "general: assigns to an immutable binding".into(),
        },
    );
    let [error] = owned.diagnostics() else {
        panic!("{:?}", owned.diagnostics())
    };
    let at = source.rfind("xs").unwrap();
    assert_eq!(error.code().to_string(), "L0134");
    assert_eq!(error.primary_span().start(), at);
    assert_eq!(error.primary_span().end(), at + 2);
}

#[test]
fn hidden_root_holds_and_nullable_copies_cannot_stand_in_for_element_loans() {
    for (body, reason) in [
        (
            "val xs = arrayOf(1, 2); nullable(xs[0], &xs[0])",
            "general: borrowed element requiring a conversion",
        ),
        (
            "var xs = mutableListOf(R(1), R(2)); outer(xs[0], (xs[1] = R(2)))",
            "general: nested access to distinct reserved elements",
        ),
        (
            "val xs = mutableListOf(R(1), R(2)); outer(xs[0], mut(&xs[1]))",
            "general: nested access to distinct reserved elements",
        ),
    ] {
        let source = format!("{PRE}fun f() {{ {body} }}");
        let owned = check(
            &source,
            "f",
            ShadowOutcome::OutOfScope {
                reason: reason.into(),
            },
        );
        assert!(
            owned.diagnostics().is_empty(),
            "{source}\n{:?}",
            owned.diagnostics()
        );
    }
}

#[test]
fn reads_use_the_whole_subscript_for_live_exclusive_loans() {
    compare(
        &format!(
            "{PRE}fun f() {{ var xs = arrayOf(1, 2); val g = {{ xs = arrayOf(3) }}; val y = xs[0]; g() }}"
        ),
        "f",
        true,
    );
}

#[test]
fn an_exclusively_captured_index_is_read_before_the_element_loan() {
    for call in [
        "mut(&xs[i])",
        "pair(&xs[0], &xs[i])",
        "write(&xs[0], xs[i])",
        "read(xs[0], &xs[(i)])",
    ] {
        let source = format!(
            "{PRE}fun f() {{ val xs = mutableListOf(R(1)); var i = 0; val g = {{ i = 1 }}; {call}; g() }}"
        );
        let owned = check(&source, "f", ShadowOutcome::Agree { rejected: true });
        let first = &owned.diagnostics()[0];
        assert_eq!(first.code().to_string(), "L0135");
        let span = first.primary_span();
        let start = source.rfind('i').unwrap();
        assert_eq!((span.start(), span.end()), (start, start + 1));
    }
}

#[test]
fn an_unreadable_index_does_not_cancel_an_earlier_argument_or_outlive_its_capture() {
    for (before, body, code, marker) in [
        ("take(xs);", "mut(&xs[i]); g()", "L0131", "xs[i]"),
        ("", "take(xs); pair(&xs[0], &xs[i]); g()", "L0131", "xs[0]"),
        ("", "g(); pair(&xs[0], &xs[i])", "L0135", "&xs[i]"),
    ] {
        let source = format!(
            "{PRE}fun f() {{ val xs = mutableListOf(R(1)); {before} var i = 0; val g = {{ i = 1 }}; {body} }}"
        );
        let owned = check(&source, "f", ShadowOutcome::Agree { rejected: true });
        let first = &owned.diagnostics()[0];
        assert_eq!(first.code().to_string(), code);
        assert_eq!(first.primary_span().start(), source.find(marker).unwrap());
    }
    // 共享捕获允许读取下标。此时只要保留第二实参，就能在 & 处发现冲突。
    compare(
        &format!(
            "{PRE}fun f() {{ val xs = mutableListOf(R(1)); var i = 0; val g = {{ i }}; pair(&xs[0], &xs[i]); g() }}"
        ),
        "f",
        true,
    );
}

#[test]
fn a_moved_first_argument_precedes_the_unreadable_subscript_of_the_second() {
    let source = format!(
        "{PRE}fun eat(own a: MutableList<R>, inout b: R) {{}}\n\
         fun f() {{ val xs = mutableListOf(R(1)); var i = 0; val g = {{ i = 1 }}; eat(xs, &xs[i]); g() }}"
    );
    let owned = check(&source, "f", ShadowOutcome::Agree { rejected: true });
    assert_eq!(owned.diagnostics()[0].code().to_string(), "L0131");
}

#[test]
fn an_earlier_loan_or_handoff_is_checked_before_rejecting_an_element_move() {
    let pre = format!(
        "{PRE}fun eat(inout a: R, own b: R) {{}}\n\
         fun keep(a: R, own b: R) {{}}\n\
         fun pass(own a: MutableList<R>, own b: R) {{}}\n"
    );
    for (call, code) in [
        ("eat(&xs[0], xs[0])", "L0135"),
        ("eat(&xs[0], xs[i])", "L0135"),
        ("eat(&xs[0], xs[1])", "L0136"),
        ("keep(xs[0], xs[0])", "L0135"),
        ("keep(xs[0], xs[1])", "L0136"),
        ("pass(xs, xs[0])", "L0131"),
    ] {
        let source = format!("{pre}fun f(i: Int) {{ val xs = mutableListOf(R(1), R(2)); {call} }}");
        let owned = check(&source, "f", ShadowOutcome::Agree { rejected: true });
        assert_eq!(owned.diagnostics()[0].code().to_string(), code, "{call}");
    }
}

#[test]
fn reading_size_creates_no_element_loan_during_a_later_argument() {
    for (binding, actual, rejected) in [
        ("own b: R", "xs[0]", true),
        ("inout b: R", "&xs[0]", false),
        ("own b: MutableList<R>", "xs", false),
    ] {
        let source = format!(
            "{PRE}fun useSize(n: Int, {binding}) {{}}\n\
             fun f() {{ val xs = mutableListOf(R(1)); useSize((xs.size), {actual}) }}"
        );
        let owned = check(&source, "f", ShadowOutcome::Agree { rejected });
        if rejected {
            assert_eq!(owned.diagnostics()[0].code().to_string(), "L0136");
        }
    }
    // 第一个共享实参只保留 xs[1]。中间的 size 不能扩大其范围。
    let source = format!(
        "{PRE}fun spaced(a: R, n: Int, own b: R) {{}}\n\
         fun f() {{ val xs = mutableListOf(R(1), R(2)); spaced(xs[1], xs.size, xs[0]) }}"
    );
    let owned = check(&source, "f", ShadowOutcome::Agree { rejected: true });
    assert_eq!(owned.diagnostics()[0].code().to_string(), "L0136");
}

#[test]
fn a_hidden_reservation_checks_availability_at_the_root_name() {
    for element in ["xs[0]", "(xs)[0]", "(xs[0])"] {
        let source = format!(
            "{PRE}fun f() {{ val xs = mutableListOf(R(1)); take(xs); outer({element}, (xs[0] = R(2))) }}"
        );
        let owned = check(&source, "f", ShadowOutcome::Agree { rejected: true });
        let first = &owned.diagnostics()[0];
        assert_eq!(first.code().to_string(), "L0131");
        let span = first.primary_span();
        let start = source.find(element).unwrap() + element.find("xs").unwrap();
        assert_eq!((span.start(), span.end()), (start, start + 2));
    }
}

#[test]
fn a_hidden_reservation_conflicting_with_an_exclusive_capture_marks_the_whole_argument() {
    for element in ["xs[0]", "(xs)[0]", "(xs[0])"] {
        let source = format!(
            "{PRE}fun f() {{ var xs = mutableListOf(R(1)); val g = {{ xs = mutableListOf(R(2)) }}; outer({element}, take(xs)); g() }}"
        );
        let owned = check(&source, "f", ShadowOutcome::Agree { rejected: true });
        let first = &owned.diagnostics()[0];
        assert_eq!(first.code().to_string(), "L0135");
        let span = first.primary_span();
        let start = source.find(element).unwrap();
        assert_eq!((span.start(), span.end()), (start, start + element.len()));
    }
}

#[test]
fn a_moved_rhs_precedes_an_immutable_element_write() {
    compare(
        &format!("{PRE}fun f(xs: MutableList<R>) {{ val r = R(1); takeR(r); xs[0] = r }}"),
        "f",
        true,
    );
}

#[test]
fn a_moved_rhs_precedes_a_conflicting_element_write() {
    compare(
        &format!(
            "{PRE}fun f() {{ val xs = mutableListOf(R(1)); val r = R(2); takeR(r); for (v in xs) {{ xs[0] = r }} }}"
        ),
        "f",
        true,
    );
}

#[test]
fn discarding_an_element_differs_from_reading_a_member_of_it() {
    compare(
        &format!("{PRE}fun f() {{ val xs = mutableListOf(R(1)); xs[0]; take(xs) }}"),
        "f",
        true,
    );
    compare(
        &format!("{PRE}fun f() {{ val xs = mutableListOf(R(1)); xs[0].n; take(xs) }}"),
        "f",
        false,
    );
}

#[test]
fn subscript_values_passed_to_mutating_intrinsics_are_copied() {
    for body in [
        "xs.insertAt(xs[0], 3)",
        "xs.removeAt(xs[0])",
        "xs.swap(xs[0], xs[1])",
    ] {
        compare(
            &format!("{PRE}fun f() {{ var xs = mutableListOf(0, 1); {body} }}"),
            "f",
            false,
        );
    }
}

#[test]
fn moving_the_receiver_during_index_evaluation_invalidates_the_element() {
    for (ty, constructor) in [("Array", "arrayOf"), ("MutableList", "mutableListOf")] {
        compare(
            &format!(
                "fun pick(own a: {ty}<Int>): Int = 0\nfun f() {{ val xs = {constructor}(1, 2); val n = xs[pick(xs)] }}"
            ),
            "f",
            true,
        );
    }
}

fn assert_moved_index_with_root(source: &str, name: &str, index: &str, root: &str) {
    let owned = check(source, name, ShadowOutcome::Agree { rejected: true });
    let first = &owned.diagnostics()[0];
    assert_eq!(first.code().to_string(), "L0131");
    let span = first.primary_span();
    let start = source.find(index).unwrap();
    assert_eq!((span.start(), span.end()), (start, start + index.len()));
    let Some(lang_frontend::diagnostic::DiagnosticDetail::Label(label)) = first.details().first()
    else {
        panic!("缺少移出来源：{first:?}");
    };
    let needle = format!("({root})");
    let moved = source.rfind(&needle).unwrap() + 1;
    assert_eq!(
        (label.span().start(), label.span().end()),
        (moved, moved + root.len())
    );
}

fn assert_moved_index(source: &str, name: &str, index: &str) {
    assert_moved_index_with_root(source, name, index, "h");
}

fn assert_moved_direct_index(source: &str, name: &str, index: &str) {
    assert_moved_index_with_root(source, name, index, "xs");
}

/// 首条诊断是 L0131，且标在 `tail`（`.字段名 }`）里的字段名上。
fn assert_moved_field_name(source: &str, tail: &str) {
    let owned = check(source, "f", ShadowOutcome::Agree { rejected: true });
    let first = &owned.diagnostics()[0];
    assert_eq!(first.code().to_string(), "L0131");
    let start = source.rfind(tail).unwrap() + 1;
    let span = first.primary_span();
    assert_eq!(
        (span.start(), span.end()),
        (start, start + tail.len() - ".".len() - " }".len())
    );
}

#[test]
fn moving_the_parent_during_index_evaluation_invalidates_the_field_read() {
    let source = "class H(val xs: List<Int>)
fun take(own h: H): Int = 0
fun f(own h: H) { val v = h.xs[take(h)] }
";
    assert_moved_index(source, "f", "h.xs[take(h)]");
    let grouped = source.replace("h.xs", "((h.xs))");
    assert_moved_index(&grouped, "f", "((h.xs))[take(h)]");
    let nested = source
        .replace("fun take", "class Outer(val h: H)\nfun take")
        .replace("own h: H", "own h: Outer")
        .replace("h.xs", "h.h.xs");
    assert_moved_index(&nested, "f", "h.h.xs[take(h)]");
}

#[test]
fn the_field_read_needs_the_parent_only_on_edges_that_complete_the_index() {
    // SPEC-1107 原输入。退出臂可交付 h；将 return 换成 0 后，该臂也会读取元素。
    let source = r#"class Holder(val xs: List<Int?>)
fun consume(own h: Holder) { println("consume") }
fun show(b: Boolean) {
    val h = Holder(listOf<Int?>(7))
    h.xs[if (b) { consume(h); return } else 0]!!
    println("after")
}
fun main() { show(true); show(false) }
"#;
    compare(source, "show", false);
    assert_moved_index(
        &source.replace("return }", "0 }"),
        "show",
        "h.xs[if (b) { consume(h); 0 } else 0]",
    );
}

#[test]
fn reading_a_field_after_a_different_move_or_reinitialization_keeps_the_parent() {
    compare(
        "class H(val xs: List<Int>)\nfun take(own h: H): Int = 0\n\
         fun f(own h: H, own g: H) { val v = h.xs[take(g)] }",
        "f",
        false,
    );
}

/// SPEC-1523：投影接收者先于下标求值，下标正常完成时对它的改写报 L0135；改写后提前离开仍合法。
/// 内核没有“完成时才冲突”的操作，两者都须退回范围外，不能静默接受。
#[test]
fn an_index_writing_its_projected_receiver_is_never_silently_accepted() {
    let pre = "class H(var xs: MutableList<Int>)\nfun take(own h: H): Int = 0\n\
               fun grow(inout xs: MutableList<List<Int>>): Int { xs.add(listOf(1)); return 0 }\n";
    for (body, rejected) in [
        (
            "fun f(b: Boolean) { var h = H(mutableListOf(1)); val v = h.xs[if (b) { take(h); h = H(mutableListOf(2)); 0 } else 0] }",
            true,
        ),
        (
            "fun f() { val h = H(mutableListOf(1)); val v = h.xs[if (true) { h.xs = mutableListOf(2); 0 } else 0] }",
            true,
        ),
        (
            "fun f() { var g = mutableListOf(listOf(1)); val v = g[0][grow(&g)] }",
            true,
        ),
        (
            "fun f(b: Boolean) { val h = H(mutableListOf(1)); val v = h.xs[if (b) { h.xs = mutableListOf(2); return } else 0] }",
            false,
        ),
    ] {
        let source = format!("{pre}{body}\n");
        let owned = check(
            &source,
            "f",
            ShadowOutcome::OutOfScope {
                reason: "general: index writes the root of its projected receiver".into(),
            },
        );
        let codes: Vec<_> = owned
            .diagnostics()
            .iter()
            .map(|d| d.code().to_string())
            .collect();
        assert_eq!(codes, vec!["L0135"; usize::from(rejected)], "{body}");
    }
}

#[test]
fn earlier_field_or_argument_errors_precede_the_index_recheck() {
    let moved = "class H(val xs: List<Int>)\nfun take(own h: H): Int = 0\n\
                 fun f(own h: H) { take(h); val v = h.xs[take(h)] }";
    let owned = check(moved, "f", ShadowOutcome::Agree { rejected: true });
    let first = &owned.diagnostics()[0];
    assert_eq!(first.code().to_string(), "L0131");
    let span = first.primary_span();
    assert_eq!(&moved[span.start()..span.end()], "xs");

    let loan = r#"class Holder(val xs: List<Int?>)
fun use(h: Holder, n: Int) {}
fun consume(own h: Holder) {}
fun show(b: Boolean) {
    val h = Holder(listOf<Int?>(7))
    use(h, h.xs[if (b) { consume(h); return } else 0]!!)
}
fun main() { show(true) }
"#;
    let owned = check(loan, "show", ShadowOutcome::Agree { rejected: true });
    assert_eq!(owned.diagnostics()[0].code().to_string(), "L0135");
}

#[test]
fn field_rechecks_do_not_hide_a_failed_argument_inside_the_index() {
    let source = "class H(val xs: List<Int>)\nfun take(own h: H): Int = 0\n\
                  fun f(own h: H, b: Boolean) { h.xs[if (b) { take(h); take(h) } else 0] }";
    assert_second_move_rejected(source);
}

fn assert_second_move_rejected(source: &str) {
    let owned = check(source, "f", ShadowOutcome::Agree { rejected: true });
    let first = &owned.diagnostics()[0];
    assert_eq!(first.code().to_string(), "L0131");
    let at = source.rfind("(h)").unwrap() + 1;
    let span = first.primary_span();
    assert_eq!((span.start(), span.end()), (at, at + 1));
}

#[test]
fn indexed_field_reads_keep_their_own_site_in_nested_lambda_bodies() {
    let source = "class H(val xs: List<Int>)\nfun take(own h: H): Int = 0\n\
                  fun f() { val g = { val k = { val h = H(listOf(1)); h.xs[take(h)] }; k() }; g() }";
    assert_moved_index(source, "f", "h.xs[take(h)]");
}

fn field_chain(element: &str, read: &str) -> String {
    format!(
        "class E(val n: Int, val ys: List<Int>)\nclass H(val xs: List<{element}>)\n\
         fun take(own h: H): Int = 0\nfun f(own h: H) {{ val v = {read} }}\n"
    )
}

#[test]
fn a_projected_copy_field_reads_the_element_at_the_field() {
    // SPEC-1375：可复制字段在字段名处按整个元素取值，下标移走根后应拒绝。
    for read in ["h.xs[take(h)].n", "(h.xs[take(h)]).n"] {
        assert_moved_field_name(&field_chain("E", read), ".n }");
    }
    // 字段之后再取下标时，中间元素只求地址，末级元素取值时根已移出。
    for read in ["h.xs[take(h)].ys[0]", "h.xs[0].ys[take(h)]"] {
        assert_moved_index(&field_chain("E", read), "f", read);
    }
}

#[test]
fn nested_field_indices_read_the_parent_only_at_the_terminal_element() {
    for read in ["h.xs[take(h)][0]", "(h.xs[take(h)])[0]", "h.xs[0][take(h)]"] {
        assert_moved_index(&field_chain("List<Int>", read), "f", read);
    }
}

#[test]
fn the_outer_index_argument_precedes_the_field_read() {
    for (ty, read) in [
        ("List<Int>", "h.xs[take(h)][take(h)]"),
        ("E", "h.xs[take(h)].ys[take(h)]"),
    ] {
        assert_second_move_rejected(&field_chain(ty, read));
    }
}

#[test]
fn an_index_operand_or_size_receiver_reads_the_intermediate_element() {
    for (ty, read) in [
        ("Int", "h.xs[h.xs[take(h)]]"),
        ("List<Int>", "h.xs[take(h)].size"),
    ] {
        assert_moved_index(&field_chain(ty, read), "f", "h.xs[take(h)]");
    }
}

#[test]
fn exiting_the_outer_index_skips_the_field_read_without_deferring_it() {
    for body in [
        "fun f(own h: H) { h.xs[take(h)][return] }",
        "fun f(own h: H, b: Boolean) { h.xs[take(h)][if (b) return else return] }",
        "fun f(own h: H) { loop { h.xs[take(h)][break] } }",
        r#"fun f(own h: H) { h.xs[take(h)][error("x")] }"#,
    ] {
        let source =
            format!("class H(val xs: List<List<Int>>)\nfun take(own h: H): Int = 0\n{body}\n");
        let owned = check(&source, "f", ShadowOutcome::Agree { rejected: false });
        assert!(owned.deferred().is_empty(), "{body}");
    }
}

#[test]
fn size_borrows_the_whole_grouped_field_receiver() {
    for (ty, receiver) in [
        ("List<Int>", "h.xs[take(h)]"),
        ("List<Int>", "(h.xs[take(h)])"),
        ("List<Int>", "((h.xs[take(h)]))"),
        ("List<Int>", "(((h.xs))[take(h)])"),
        ("List<List<Int>>", "(h.xs[take(h)][0])"),
        ("List<List<Int>>", "(h.xs[0][take(h)])"),
        ("List<List<Int>>", "((h.xs[take(h)]))[0]"),
        ("Map<Int, Int>", "h.xs[take(h)]"),
        ("Map<Int, Int>", "(h.xs[take(h)])"),
    ] {
        let source = format!(
            "class H(val xs: List<{ty}>)\nfun take(own h: H): Int = 0\n\
             fun f(own h: H) {{ val v = {receiver}.size }}\n"
        );
        assert_moved_index(&source, "f", receiver);
    }
}

#[test]
fn nested_size_uses_the_first_failing_receiver_without_changing_ordinary_reads() {
    let size = "class H(val xs: List<List<Int>>)\nfun take(own h: H): Int = 0\n\
                fun f(own h: H) { val v = h.xs[(h.xs[take(h)]).size].size }\n";
    assert_moved_index(size, "f", "(h.xs[take(h)])");
    let own = "class H(val xs: List<Int>)\nfun take(own h: H): Int = 0\nfun eat(own i: Int) {}\n\
               fun f(own h: H) { eat((h.xs[take(h)])) }\n";
    assert_moved_index(own, "f", "h.xs[take(h)]");
    assert_moved_index(&field_chain("Int", "(h.xs[take(h)])"), "f", "h.xs[take(h)]");
    // 同名用户字段不建立内建 size 的共享借用，诊断标在字段名上。
    let named = field_chain("E", "(h.xs[take(h)]).size").replace("val n:", "val size:");
    assert_moved_field_name(&named, ".size }");
}

fn direct_chain(element: &str, read: &str) -> String {
    format!(
        "class E(val n: Int, val ys: List<Int>)\n\
         fun take(own xs: List<{element}>): Int = 0\n\
         fun f(own xs: List<{element}>) {{ val v = {read} }}\n"
    )
}

#[test]
fn direct_root_projected_copy_field_reads_the_element_at_the_field() {
    // SPEC-1375：可复制字段在字段名处按整个元素取值，下标移走根后应拒绝。
    for read in ["xs[take(xs)].n", "(xs[take(xs)]).n"] {
        assert_moved_field_name(&direct_chain("E", read), ".n }");
    }
    // 字段之后再取下标时，中间元素只求地址，末级元素取值时根已移出。
    for read in ["xs[take(xs)].ys[0]", "xs[0].ys[take(xs)]"] {
        assert_moved_direct_index(&direct_chain("E", read), "f", read);
    }
}

#[test]
fn direct_root_nested_indices_read_only_at_the_terminal_element() {
    for read in ["xs[take(xs)][0]", "(xs[take(xs)])[0]", "xs[0][take(xs)]"] {
        assert_moved_direct_index(&direct_chain("List<Int>", read), "f", read);
    }
    let array = "fun take(own xs: Array<Array<Int>>): Int = 0\n\
                 fun f(own xs: Array<Array<Int>>) { val v = xs[take(xs)][0] }\n";
    assert_moved_direct_index(array, "f", "xs[take(xs)][0]");
}

#[test]
fn direct_root_outer_index_argument_precedes_the_element_read() {
    for (ty, read) in [
        ("List<Int>", "xs[take(xs)][take(xs)]"),
        ("E", "xs[take(xs)].ys[take(xs)]"),
    ] {
        let source = direct_chain(ty, read);
        let owned = check(&source, "f", ShadowOutcome::Agree { rejected: true });
        let first = &owned.diagnostics()[0];
        assert_eq!(first.code().to_string(), "L0131");
        let at = source.rfind("(xs)").unwrap() + 1;
        let span = first.primary_span();
        assert_eq!((span.start(), span.end()), (at, at + 2), "{read}");
    }
}

#[test]
fn direct_root_index_operand_and_grouped_size_receiver_keep_exact_spans() {
    assert_moved_direct_index(
        &direct_chain("Int", "xs[xs[take(xs)]]"),
        "f",
        "xs[take(xs)]",
    );

    for (ty, receiver) in [
        ("List<Int>", "xs[take(xs)]"),
        ("List<Int>", "(xs[take(xs)])"),
        ("List<Int>", "((xs[take(xs)]))"),
        ("List<Int>", "(((xs))[take(xs)])"),
        ("List<List<Int>>", "(xs[take(xs)][0])"),
        ("List<List<Int>>", "(xs[0][take(xs)])"),
        ("List<List<Int>>", "((xs[take(xs)]))[0]"),
        ("Map<Int, Int>", "xs[take(xs)]"),
        ("Map<Int, Int>", "(xs[take(xs)])"),
    ] {
        let source = format!(
            "fun take(own xs: List<{ty}>): Int = 0\n\
             fun f(own xs: List<{ty}>) {{ val v = {receiver}.size }}\n"
        );
        assert_moved_direct_index(&source, "f", receiver);
    }

    let nested_size = "fun take(own xs: List<List<Int>>): Int = 0\n\
                       fun f(own xs: List<List<Int>>) { val v = xs[(xs[take(xs)]).size].size }\n";
    assert_moved_direct_index(nested_size, "f", "(xs[take(xs)])");
    let own_arg = "fun take(own xs: List<Int>): Int = 0\nfun eat(own i: Int) {}\n\
                   fun f(own xs: List<Int>) { eat((xs[take(xs)])) }\n";
    assert_moved_direct_index(own_arg, "f", "xs[take(xs)]");
    assert_moved_direct_index(&direct_chain("Int", "(xs[take(xs)])"), "f", "xs[take(xs)]");
    let named = direct_chain("E", "(xs[take(xs)]).size").replace("val n:", "val size:");
    assert_moved_field_name(&named, ".size }");
}

#[test]
fn direct_root_exiting_the_outer_index_skips_the_read_without_deferring_it() {
    for body in [
        "fun f(own xs: List<List<Int>>) { xs[take(xs)][return] }",
        "fun f(own xs: List<List<Int>>, b: Boolean) { xs[take(xs)][if (b) return else return] }",
        "fun f(own xs: List<List<Int>>) { loop { xs[take(xs)][break] } }",
        r#"fun f(own xs: List<List<Int>>) { xs[take(xs)][error("x")] }"#,
    ] {
        let source = format!("fun take(own xs: List<List<Int>>): Int = 0\n{body}\n");
        let owned = check(&source, "f", ShadowOutcome::Agree { rejected: false });
        assert!(owned.deferred().is_empty(), "{body}");
    }
}

#[test]
fn exclusive_capture_checks_element_read_at_the_terminal_site() {
    for source in [
        "fun f() { var xs = mutableListOf(mutableListOf(1)); val g = { xs = mutableListOf(mutableListOf(2)) }; val v = xs[0][0]; g() }",
        "fun f() { var xs = mutableListOf(mutableListOf(1)); val g = { xs = mutableListOf(mutableListOf(2)) }; val v = (xs[0]).size; g() }",
        "class H(var xs: MutableList<MutableList<Int>>)\nfun f() { var h = H(mutableListOf(mutableListOf(1))); val g = { h = H(mutableListOf(mutableListOf(2))) }; val v = h.xs[0][0]; g() }",
        "class H(var xs: MutableList<MutableList<Int>>)\nfun f() { var h = H(mutableListOf(mutableListOf(1))); val g = { h = H(mutableListOf(mutableListOf(2))) }; val v = h.xs[0].size; g() }",
        "fun take(own y: List<Int>): Int = 0\nfun f(own y: List<Int>) { val _ = take(y); var xs = mutableListOf(1); val g = { xs = mutableListOf(2) }; val v = xs[take(y)]; g() }",
        // SPEC-1375：可复制的元素字段同样在终点读取整个元素。
        "class Box(val n: Int)\nfun f() { var xs = mutableListOf(Box(1)); val g = { xs = mutableListOf(Box(2)) }; val v = xs[0].n; g() }",
        "class Box(val n: Int)\nclass H(var xs: MutableList<Box>)\nfun f() { var h = H(mutableListOf(Box(1))); val g = { h = H(mutableListOf(Box(2))) }; val v = h.xs[0].n; g() }",
    ] {
        compare(source, "f", true);
    }
}

#[test]
fn element_assignment_revisiting_its_root_matches_formal_order_and_spans() {
    for source in [
        "fun f(own xs: MutableList<Int>) { xs[xs[0]] = 42 }",
        "fun f(own xs: MutableList<Int>) { xs[0] = xs[1] }",
        "fun f(own xs: MutableList<Int>) { xs[0] += xs[1] }",
        "fun f(inout xs: MutableList<Int>) { xs[0] = xs[1] }",
        "class Box(val n: Int)
fun f(own xs: MutableList<Box>, own b: Box) { xs[xs.size - 1] = b }",
    ] {
        compare(source, "f", false);
    }

    for source in [
        "fun take(own xs: MutableList<Int>): Int = 0
fun f(own xs: MutableList<Int>) { xs[take(xs)] = 42 }",
        "fun take(own xs: MutableList<Int>): Int = 0
fun f(own xs: MutableList<Int>) { xs[0] = take(xs) }",
        "fun take(own xs: MutableList<Int>): Int = 0
fun f(own xs: MutableList<Int>) { (xs)[0] = take(xs) }",
        "fun take(own xs: MutableList<Int>): Int = 0
fun f(own xs: MutableList<Int>) { xs[take(xs)] += 1 }",
        "fun take(own xs: MutableList<Int>): Int = 0
fun f(own xs: MutableList<Int>) { xs[take(xs)] = take(xs) }",
        "fun take(own xs: MutableList<Int>): Int = 0
fun f(own xs: MutableList<Int>) { xs[xs[take(xs)]] = 42 }",
        "class Box(val n: Int)
fun take(own xs: MutableList<Box>): Box = Box(0)
fun f(own xs: MutableList<Box>) { xs[0] = take(xs) }",
        "fun take(own xs: MutableList<Int>) {}
fun f(own xs: MutableList<Int>) { take(xs); xs[xs[0]] = 42 }",
        "fun take(own xs: MutableList<Int>) {}
fun f(own xs: MutableList<Int>) { take(xs); xs[0] = xs[1] }",
        "fun take(own xs: MutableList<Int>): Int = 0
fun f(own xs: MutableList<Int>) { val _ = take(xs); xs[take(xs)] = 42 }",
        "fun f(xs: MutableList<Int>) { xs[0] = xs[1] }",
        "fun f(xs: MutableList<Int>) { xs[xs[0]] = 42 }",
        "fun take(own xs: MutableList<Int>): Int = 0
fun f(xs: MutableList<Int>) { xs[take(xs)] = 42 }",
        "fun take(own xs: MutableList<Int>): Int = 0
fun f(inout xs: MutableList<Int>) { xs[take(xs)] = 42 }",
        "fun f(own xs: MutableList<Int>) { for (x in xs) { xs[0] = xs[1] } }",
        "fun f(own xs: MutableList<Int>) { for (x in xs) { xs[xs[0]] = 42 } }",
        "fun f() { var xs = mutableListOf(1, 2); val g = { xs = mutableListOf(3) }; xs[0] = xs[1]; g() }",
        "fun f() { var xs = mutableListOf(1, 2); val g = { xs = mutableListOf(3) }; xs[xs[0]] = 42; g() }",
    ] {
        compare(source, "f", true);
    }

    let branching = "fun take(own xs: MutableList<Int>): Int = 0
                     fun f(own xs: MutableList<Int>, b: Boolean) { xs[0] = if (b) take(xs) else 1 }";
    check(
        branching,
        "f",
        ShadowOutcome::OutOfScope {
            reason: "general: guarded element assignment with a branching value".into(),
        },
    );
}

#[test]
fn borrow_local_element_mutations_align_with_formal_conflict_code() {
    for source in [
        "fun f() { var xs = mutableListOf(1, 2); borrow val b = xs; b[0] = 3 }",
        "fun f() { var xs = mutableListOf(1, 2); borrow val b = xs; b[0] = b[1] }",
        "class Res(val n: Int)
fun f(own r: Res) { var xs = mutableListOf(Res(1)); borrow val b = xs; b[0] = r }",
        "class Res(val n: Int)
fun look(r: Res) {}
fun f(own r: Res) { var xs = mutableListOf(Res(1)); borrow val b = xs; b[0] = r; look(b[0]) }",
        "fun mut_i(inout x: Int) {}
fun f() { var xs = mutableListOf(1, 2); borrow val b = xs; mut_i(&b[0]) }",
        "class H(var xs: MutableList<Int>)
fun f(own h: H) { borrow val b = h.xs; b[0] = 3 }",
        "fun f() { var xs = mutableListOf(mutableListOf(1)); for (y in xs) { y[0] = 2 } }",
    ] {
        compare(source, "f", true);
    }

    for source in [
        "fun f(xs: MutableList<Int>) { borrow val b = xs; b[0] = 3 }",
        "fun f(xs: MutableList<Int>) { borrow val b = xs; b[0] = b[1] }",
        "fun mut_i(inout x: Int) {}
fun f(xs: MutableList<Int>) { borrow val b = xs; mut_i(&b[0]) }",
    ] {
        check(
            source,
            "f",
            ShadowOutcome::OutOfScope {
                reason: "general: element mutation through a borrow of a shared root".into(),
            },
        );
    }
}

#[test]
fn field_chain_element_assignments_match_formal_verdicts_and_spans() {
    for source in [
        "class Res(val n: Int)
value class VH(var xs: MutableList<Res>, var n: Int)
fun f(own h: VH, own r: Res) { h.xs[0] = r }",
        "class Res(val n: Int)
class H(var xs: MutableList<Res>, var n: Int)
fun f(own h: H, own r: Res) { h.xs[0] = r }",
        "class Res(val n: Int)
class RO(val xs: MutableList<Res>)
fun f(own h: RO, own r: Res) { h.xs[0] = r }",
        "class Res(val n: Int)
value class VH(var xs: MutableList<Res>, var n: Int)
fun f(inout h: VH, own r: Res) { h.xs[0] = r }",
        "value class VHInt(var xs: MutableList<Int>, var n: Int)
fun use_i(x: Int) {}
fun f(own h: VHInt) { borrow val p = h.n; h.xs[0] = 1; use_i(p) }",
        "class HInt(var xs: MutableList<Int>, var n: Int)
fun f(own h: HInt) { h.xs[0] = h.xs[1] }",
        "class Res(val n: Int)
class H(var xs: MutableList<Res>)
class Outer(var inner: H)
fun f(own o: Outer, own r: Res) { o.inner.xs[0] = r }",
        "class H2(var xs: MutableList<MutableList<Int>>)
fun f(own h: H2) { h.xs[0][1] = 2 }",
    ] {
        compare(source, "f", false);
    }

    for source in [
        "class Res(val n: Int)
class H(var xs: MutableList<Res>)
fun f(h: H, own r: Res) { h.xs[0] = r }",
        "class Res(val n: Int)
value class VH(var xs: MutableList<Res>)
fun f(h: VH, own r: Res) { h.xs[0] = r }",
        "class Res(val n: Int)
class H(var xs: MutableList<Res>)
fun f(own h: H) { for (x in h.xs) { h.xs[0] = Res(2) } }",
        "value class VHInt(var xs: MutableList<Int>, var n: Int)
fun use_i(x: Int) {}
fun f(own h: VHInt) { borrow val p = h.xs; h.xs[0] = 1; use_i(p[0]) }",
        "class Res(val n: Int)
class H(var xs: MutableList<Res>)
fun f(own h: H, own r: Res) { val g = h; h.xs[0] = r }",
        "class Res(val n: Int)
class H(var xs: MutableList<Res>)
class Outer(var inner: H)
fun f(own o: Outer, own r: Res) { val g = o; o.inner.xs[0] = r }",
        "class Res(val n: Int)
class H(var xs: MutableList<Res>)
fun eat_h(own h: H): Int = 0
fun f(own h: H, own r: Res) { h.xs[eat_h(h)] = r }",
        "class Res(val n: Int)
class H(var xs: MutableList<Res>)
fun take_h(own h: H): Res = Res(0)
fun f(own h: H) { h.xs[0] = take_h(h) }",
        "class Res(val n: Int)
class H(var xs: MutableList<Res>, var n: Int)
fun f(own r: Res) { var h = H(mutableListOf(Res(1)), 0); val g = { h = H(mutableListOf(Res(2)), 0) }; h.xs[0] = r; g() }",
        "class Res(val n: Int)
class H(var xs: MutableList<Res>, var n: Int)
fun use_i(x: Int) {}
fun f(own r: Res) { var h = H(mutableListOf(Res(1)), 0); val g = { use_i(h.n) }; h.xs[0] = r; g() }",
        "class HInt(var xs: MutableList<Int>, var n: Int)
class OuterInt(var inner: HInt)
fun use_i(x: Int) {}
fun f(own o: OuterInt) { borrow val p = o.inner; o.inner.xs[0] = 1; use_i(p.n) }",
    ] {
        compare(source, "f", true);
    }

    let deep_sibling = "class HInt(var xs: MutableList<Int>, var n: Int)
class OuterInt(var inner: HInt)
fun use_i(x: Int) {}
fun f(own o: OuterInt) { borrow val p = o.inner.n; o.inner.xs[0] = 1; use_i(p) }";
    check(
        deep_sibling,
        "f",
        ShadowOutcome::OutOfScope {
            reason: "general: nested field element write under a deeper borrow".into(),
        },
    );
}
