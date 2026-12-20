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
