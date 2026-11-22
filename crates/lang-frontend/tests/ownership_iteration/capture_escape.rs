use super::*;

fn assert_unit_escape_rejected(text: &str, code: &str) {
    for rooted in [false, true] {
        let (_, owned) =
            borrow_rejection_unit::checked(text, "iteration.ko", rooted, standard_environments());
        let [diagnostic] = owned.diagnostics() else {
            panic!("expected one diagnostic: {text}: {:?}", owned.diagnostics());
        };
        assert_eq!(diagnostic.code().to_string(), code, "{text}");
        assert!(owned.iterations().is_empty(), "{text}");
        assert!(owned.validate().is_err(), "{text}");
    }
}

#[test]
fn borrowed_element_closure_cannot_escape_the_callable() {
    assert_unit_escape_rejected(
        "class Node {}\nfun touch(n: Node) {}\nfun run(xs: List<Node>): () -> Unit { for (n in xs) { return ({ touch(n) }) }; return ({ -> }) }",
        "L0137",
    );
}

#[test]
fn borrowed_element_closure_cannot_survive_its_iteration() {
    for exit in ["", "break", "continue"] {
        assert_unit_escape_rejected(
            &format!(
                "fun read(n: Int) {{}}\nfun run(xs: List<Int>) {{ var f: () -> Unit = {{}}\nfor (n in xs) {{ f = ({{ read(n) }})\n{exit} }}\nval used = f() }}"
            ),
            "L0137",
        );
    }
}

#[test]
fn borrowed_element_closure_released_before_iteration_end_is_valid() {
    let text = "fun read(n: Int) {}\nfun run(xs: List<Int>) { var f: () -> Unit = {}\nfor (n in xs) { f = ({ read(n) })\nval used = f() } }";
    for rooted in [false, true] {
        let (_, owned) =
            borrow_rejection_unit::checked(text, "iteration.ko", rooted, standard_environments());
        assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
        assert_eq!(owned.iterations().len(), 1);
        assert!(owned.validate().is_ok());
    }
}

#[test]
fn moved_closure_cannot_hide_an_iteration_borrowed_capture() {
    assert_unit_escape_rejected(
        "fun read(n: Int) {}\nfun run(xs: List<Int>) { var f: move () -> Unit = move {}\nfor (n in xs) { var g: () -> Unit = { read(n) }\nf = (move { g() })\nif (true) { g = ({}) }\nbreak }\nval used = f() }",
        "L0137",
    );
}

#[test]
fn moved_closure_with_iteration_capture_can_finish_in_the_same_body() {
    use lang_frontend::ownership_checking::{
        ClosureCaptureMode, DropPoint, IterationCleanupAction as Action,
    };
    let (sources, parsed, owned) = checked(
        "fun read(n: Int) {}\nfun run(xs: List<Int>) { var f: move () -> Unit = move {}\nfor (n in xs) { var g: () -> Unit = { read(n) }\nf = (move { g() })\nval used = f()\nbreak } }",
    );
    assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
    assert_eq!(owned.iterations().len(), 1);
    let capture = owned
        .captures()
        .iter()
        .find(|capture| capture.mode() == ClosureCaptureMode::Shared)
        .unwrap();
    let call = parsed
        .ast()
        .expressions()
        .iter()
        .find_map(|(id, node)| (sources.slice(node.span()).unwrap() == "f()").then_some(id))
        .unwrap();
    assert!(
        owned.cleanup_steps().iter().any(|(point, action)| {
            *point == DropPoint::CallReturn(call)
                && matches!(action, Action::EndCaptureLoan { source, .. } if *source == capture.source())
        }),
        "the nested borrowed environment must release the element before break: {:?}",
        owned.cleanup_steps()
    );
}

#[test]
fn nested_iteration_capture_cleanup_keeps_the_selected_branch_guard() {
    use lang_frontend::ownership_checking::{
        ClosureCaptureMode, DropPoint, IterationCleanupAction as Action,
    };
    let (sources, parsed, owned) = checked(
        "fun read(n: Int) {}\nfun run(xs: List<Int>, flag: Boolean) { for (n in xs) {\nvar g: () -> Unit = {}\nif (flag) { g = ({ read(n) }) } else { g = ({}) }\nval f: move () -> Unit = move { g() }\nval used = f()\nbreak } }",
    );
    assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
    let source = owned
        .captures()
        .iter()
        .find(|capture| capture.mode() == ClosureCaptureMode::Shared)
        .unwrap()
        .source();
    let call = parsed
        .ast()
        .expressions()
        .iter()
        .find_map(|(id, node)| (sources.slice(node.span()).unwrap() == "f()").then_some(id))
        .unwrap();
    let endings = owned
        .cleanup_steps()
        .iter()
        .filter_map(|(point, action)| match action {
            Action::EndCaptureLoan {
                source: actual,
                condition,
                ..
            } if *point == DropPoint::CallReturn(call) && *actual == source => Some(*condition),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(endings.len(), 1, "{endings:?}");
    assert!(
        endings[0].is_some(),
        "the unselected closure has no element loan"
    );
}

#[test]
fn returned_moved_closure_cannot_hide_an_iteration_borrowed_capture() {
    assert_unit_escape_rejected(
        "fun read(n: Int) {}\nfun run(xs: List<Int>): move () -> Unit { for (n in xs) {\nval g: () -> Unit = { read(n) }\nval f: move () -> Unit = move { g() }\nreturn f }\nreturn move {} }",
        "L0137",
    );
}

#[test]
fn moved_closure_keeps_the_captured_value_before_source_reassignment() {
    let text = "fun read(n: Int) {}\nfun empty(): () -> Unit = ({})\nfun deliver(own f: move () -> Unit) {}\nfun run(n: Int, flag: Boolean) { var g: () -> Unit = empty()\nval f: move () -> Unit = move { g() }\nif (flag) { g = ({ read(n) }) } else { g = ({ read(n) }) }\nval sent = deliver(f)\nval used = g() }";
    for rooted in [false, true] {
        let (_, owned) =
            borrow_rejection_unit::checked(text, "iteration.ko", rooted, standard_environments());
        assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
        assert!(owned.validate().is_ok());
    }
}

#[test]
fn lambda_tail_cannot_return_borrowed_move_only_source() {
    let original = "fun run() { val f: (List<Int>) -> List<Int> = { xs -> for (_ in xs) {}\nxs } }";
    let explicit = original.replace("\nxs", "\nreturn xs");
    for text in [original, &explicit] {
        for rooted in [false, true] {
            let (sources, owned) = borrow_rejection_unit::checked(
                text,
                "iteration.ko",
                rooted,
                standard_environments(),
            );
            let [diagnostic] = owned.diagnostics() else {
                panic!("exactly one borrowed move: {:?}", owned.diagnostics());
            };
            assert_eq!(diagnostic.code().to_string(), "L0133");
            let span = diagnostic.primary_span();
            assert_eq!(span.start(), text.rfind("xs").unwrap());
            assert_eq!(sources.slice(span), Ok("xs"));
            assert!(owned.iterations().is_empty());
            assert!(owned.drops().is_empty());
            assert!(owned.validate().is_err());
        }
    }
}

#[test]
fn lambda_tail_can_transfer_owned_or_copyable_source() {
    let text = "fun run() {
        val owned: (own List<Int>) -> List<Int> = { xs -> for (_ in xs) {}\nxs }
        val copied: (Int) -> Int = { n -> n }
    }";
    for rooted in [false, true] {
        let (sources, owned) =
            borrow_rejection_unit::checked(text, "iteration.ko", rooted, standard_environments());
        assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
        assert_eq!(owned.iterations().len(), 1);
        let transferred = owned
            .bindings()
            .iter()
            .find(|binding| sources.slice(binding.declaration_span()) == Ok("xs"))
            .expect("actual owned lambda parameter")
            .symbol();
        assert!(
            owned.drops().iter().all(|drop| {
                drop.target()
                    != lang_frontend::ownership_checking::UnitDropTarget::Named(transferred)
            }),
            "the returned owner must not be dropped in the lambda"
        );
        assert!(owned.validate().is_ok());
    }
}

#[test]
fn lambda_tail_cannot_return_a_borrowed_closure() {
    assert_unit_escape_rejected(
        "fun read(xs: List<Int>) {}\nfun run() { val f: (List<Int>) -> () -> Unit = { xs -> for (_ in xs) {}\nval inner = { read(xs) }\ninner } }",
        "L0137",
    );
}

#[test]
fn returning_control_tails_cannot_hide_borrowed_closures() {
    for tail in [
        "if (flag) inner else inner",
        "when { flag -> inner\nelse -> inner }",
        "if (flag) { val local = { read(xs) }\nlocal } else inner",
    ] {
        let text = format!(
            "fun read(xs: List<Int>) {{}}\nfun run(flag: Boolean) {{ val f: (List<Int>) -> () -> Unit = {{ xs -> for (_ in xs) {{}}\nval inner = {{ read(xs) }}\n{tail} }} }}"
        );
        for rooted in [false, true] {
            let (_, owned) = borrow_rejection_unit::checked(
                &text,
                "iteration.ko",
                rooted,
                standard_environments(),
            );
            assert!(!owned.diagnostics().is_empty(), "{tail}");
            assert!(
                owned
                    .diagnostics()
                    .iter()
                    .all(|d| d.code().to_string() == "L0137"),
                "{tail}: {:?}",
                owned.diagnostics()
            );
            assert!(owned.iterations().is_empty());
            assert!(owned.validate().is_err(), "{tail}");
        }
    }
}

#[test]
fn local_control_results_do_not_escape_and_returned_calls_do_not_return_the_closure() {
    for tail in [
        "val local = if (flag) inner else inner\nval result = local()",
        "if (flag) inner() else inner()",
        "when { flag -> inner()\nelse -> inner() }",
    ] {
        let text = format!(
            "fun read(xs: List<Int>) {{}}\nfun run(flag: Boolean) {{ val f: (List<Int>) -> Unit = {{ xs -> for (_ in xs) {{}}\nval inner = {{ read(xs) }}\n{tail} }} }}"
        );
        for rooted in [false, true] {
            let (_, owned) = borrow_rejection_unit::checked(
                &text,
                "iteration.ko",
                rooted,
                standard_environments(),
            );
            assert!(
                owned.diagnostics().is_empty(),
                "{tail}: {:?}",
                owned.diagnostics()
            );
            assert_eq!(owned.iterations().len(), 1);
            assert!(owned.validate().is_ok(), "{tail}");
        }
    }
}

#[test]
fn control_result_aliases_preserve_each_borrowed_closure_origin() {
    for initializer in [
        "if (flag) first else first",
        "if (flag) first else second",
        "when { flag -> first\nelse -> second }",
        "if (flag) { val branch = { read(xs) }\nbranch } else second",
    ] {
        let text = format!(
            "fun read(xs: List<Int>) {{}}\nfun leak(xs: List<Int>, flag: Boolean): () -> Unit {{ for (_ in xs) {{}}\nval first = {{ read(xs) }}\nval second = {{ read(xs) }}\nval alias = {initializer}\nreturn alias }}"
        );
        for rooted in [false, true] {
            let (_, owned) = borrow_rejection_unit::checked(
                &text,
                "iteration.ko",
                rooted,
                standard_environments(),
            );
            assert!(!owned.diagnostics().is_empty(), "{initializer}");
            assert!(
                owned
                    .diagnostics()
                    .iter()
                    .all(|d| d.code().to_string() == "L0137"),
                "{initializer}: {:?}",
                owned.diagnostics()
            );
            assert!(owned.iterations().is_empty());
            assert!(owned.validate().is_err(), "{initializer}");
        }
    }
}

#[test]
fn control_result_capture_loans_protect_each_possible_source_until_alias_last_use() {
    for consumed in ["xs", "ys"] {
        let text = format!(
            "fun read(xs: List<Int>) {{}}\nfun consume(own xs: List<Int>) {{}}\nfun run(own xs: List<Int>, own ys: List<Int>, flag: Boolean) {{ val alias: () -> Unit = if (flag) ({{ read(xs) }}) else ({{ read(ys) }})\nval consumed = consume({consumed})\nval result = alias() }}"
        );
        for rooted in [false, true] {
            let (_, owned) = borrow_rejection_unit::checked(
                &text,
                "iteration.ko",
                rooted,
                standard_environments(),
            );
            assert!(
                owned
                    .diagnostics()
                    .iter()
                    .any(|d| d.code().to_string() == "L0135"),
                "{consumed}: {:?}",
                owned.diagnostics()
            );
            assert!(owned.validate().is_err());
        }
    }
}

#[test]
fn control_join_releases_closures_dead_on_every_successor() {
    use lang_frontend::ownership_checking::{UnitDropPoint, UnitDropTarget};
    let text = "fun read(xs: List<Int>) {}\nfun consume(own xs: List<Int>) {}\nfun run(own xs: List<Int>, flag: Boolean) { val f = { read(xs) }\nif (flag) { val ignored = f() }\nval consumed = consume(xs) }";
    let still_live = text.replace("consume(xs) }", "consume(xs)\nval last = f() }");
    assert_ne!(still_live, text);
    for rooted in [false, true] {
        let (sources, owned) =
            borrow_rejection_unit::checked(text, "iteration.ko", rooted, standard_environments());
        assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
        assert!(owned.deferred().is_empty(), "{:?}", owned.deferred());
        let binder = text.find("val f").unwrap() + "val ".len();
        let releases = owned
            .drops()
            .iter()
            .filter(|fact| {
                matches!(fact.target(), UnitDropTarget::Named(_))
                    && fact.value_origin().start() == binder
                    && sources.slice(fact.value_origin()) == Ok("f")
            })
            .map(|fact| (fact.point(), fact.target()))
            .collect::<Vec<_>>();
        assert_eq!(releases.len(), 2, "{releases:?}");
        assert_eq!(
            releases[0].1, releases[1].1,
            "both edges release the same holder"
        );
        assert!(
            releases
                .iter()
                .any(|(point, _)| matches!(point, UnitDropPoint::BranchEntry { branch: 1, .. }))
        );
        assert!(
            releases
                .iter()
                .any(|(point, _)| matches!(point, UnitDropPoint::CallReturn(_)))
        );
        assert!(owned.validate().is_ok());

        let alias_live = still_live
            .replace("if (flag)", "val alias = f\nif (flag)")
            .replace("= f()", "= alias()");
        for rejected_source in [still_live.as_str(), alias_live.as_str()] {
            let (sources, rejected) = borrow_rejection_unit::checked(
                rejected_source,
                "iteration.ko",
                rooted,
                standard_environments(),
            );
            let [diagnostic] = rejected.diagnostics() else {
                panic!("{:?}", rejected.diagnostics());
            };
            assert_eq!(diagnostic.code().to_string(), "L0135");
            assert_eq!(sources.slice(diagnostic.primary_span()), Ok("xs"));
            assert_eq!(
                diagnostic.primary_span().start(),
                rejected_source.rfind("xs").unwrap()
            );
            assert!(rejected.validate().is_err());
        }
    }
}

#[test]
fn inout_assignment_cannot_export_an_iteration_borrowed_closure() {
    for value in [
        "({ read(n) })",
        "if (flag) ({ read(n) }) else ({})",
        "if (flag) { val captured: () -> Unit = { read(n) }\ncaptured } else ({})",
        "when (flag) { true -> { val captured: () -> Unit = { read(n) }\ncaptured }\nelse -> ({}) }",
    ] {
        let text = format!(
            "fun read(n: Int) {{}}\nfun run(inout slot: () -> Unit, xs: List<Int>, flag: Boolean) {{ for (n in xs) {{ slot = {value}\nbreak }} }}"
        );
        for rooted in [false, true] {
            let (_, owned) = borrow_rejection_unit::checked(
                &text,
                "iteration.ko",
                rooted,
                standard_environments(),
            );
            assert!(
                owned
                    .diagnostics()
                    .iter()
                    .any(|diagnostic| diagnostic.code().to_string() == "L0137"),
                "{value}: the caller's slot outlives this iteration capture: {:?}",
                owned.diagnostics()
            );
            assert!(
                owned.drops().is_empty(),
                "invalid cleanup must not be published"
            );
            assert!(
                owned.captures().is_empty(),
                "invalid captures must not be published"
            );
            assert!(owned.validate().is_err());
        }
    }
}

#[test]
fn inout_assignment_accepts_owned_and_capture_free_environments() {
    for (ty, value) in [
        ("() -> Unit", "({})"),
        ("() -> Unit", "if (flag) ({}) else ({})"),
        ("move () -> Unit", "move { read(n) }"),
        ("move () -> Unit", "if (flag) move { read(n) } else move {}"),
    ] {
        let text = format!(
            "fun read(n: Int) {{}}\nfun run(inout slot: {ty}, xs: List<Int>, flag: Boolean) {{ for (n in xs) {{ slot = {value}\nbreak }} }}"
        );
        for rooted in [false, true] {
            let (_, owned) = borrow_rejection_unit::checked(
                &text,
                "iteration.ko",
                rooted,
                standard_environments(),
            );
            assert!(
                owned.diagnostics().is_empty(),
                "{value}: owned snapshots and capture-free values can outlive this call: {:?}",
                owned.diagnostics()
            );
            assert!(owned.validate().is_ok());
        }
    }
}

#[test]
fn value_argument_cannot_hide_an_iteration_capture_in_a_branch_local() {
    let text = "fun read(n: Int) {}\nfun deliver(own callback: () -> Unit) {}\nfun run(xs: List<Int>, flag: Boolean) { for (n in xs) { val sent = deliver(if (flag) { val captured: () -> Unit = { read(n) }\ncaptured } else ({}) )\nbreak } }";
    for rooted in [false, true] {
        let (_, owned) =
            borrow_rejection_unit::checked(text, "iteration.ko", rooted, standard_environments());
        assert!(
            owned
                .diagnostics()
                .iter()
                .any(|diagnostic| diagnostic.code().to_string() == "L0137"),
            "Value delivery must check the branch's actual environment: {:?}",
            owned.diagnostics()
        );
        assert!(owned.validate().is_err());
    }
}

#[test]
fn construction_cannot_hide_an_iteration_capture_in_a_branch_local() {
    let text = "class Stored(val callback: () -> Unit)\nfun read(n: Int) {}\nfun run(xs: List<Int>, flag: Boolean) { for (n in xs) { val stored = Stored(if (flag) { val captured: () -> Unit = { read(n) }\ncaptured } else ({}) )\nbreak } }";
    for rooted in [false, true] {
        let (_, owned) =
            borrow_rejection_unit::checked(text, "iteration.ko", rooted, standard_environments());
        assert!(
            owned
                .diagnostics()
                .iter()
                .any(|diagnostic| diagnostic.code().to_string() == "L0137"),
            "field initialization must check the branch's actual environment: {:?}",
            owned.diagnostics()
        );
        assert!(owned.validate().is_err());
    }
}

#[test]
fn branch_local_owned_snapshots_can_be_delivered_or_stored() {
    let text = "class Stored(val callback: move () -> Unit)\nfun read(n: Int) {}\nfun deliver(own callback: move () -> Unit) {}\nfun run(xs: List<Int>, flag: Boolean) { for (n in xs) { val sent = deliver(if (flag) { val captured: move () -> Unit = move { read(n) }\ncaptured } else move {})\nval stored = Stored(when (flag) { true -> { val captured: move () -> Unit = move { read(n) }\ncaptured }\nelse -> move {} })\nbreak } }";
    for rooted in [false, true] {
        let (_, owned) =
            borrow_rejection_unit::checked(text, "iteration.ko", rooted, standard_environments());
        assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
        assert!(owned.validate().is_ok());
    }
}

#[test]
fn element_storage_cannot_keep_an_iteration_capture_past_the_element_access() {
    for value in [
        "({ read(n) })",
        "if (flag) { val captured: () -> Unit = { read(n) }\ncaptured } else ({})",
        "when (flag) { true -> { val captured: () -> Unit = { read(n) }\ncaptured }\nelse -> ({}) }",
    ] {
        let text = format!(
            "fun read(n: Int) {{}}\nfun run(inout slots: Array<() -> Unit>, xs: List<Int>, flag: Boolean) {{ for (n in xs) {{ slots[0] = {value}\nbreak }} }}"
        );
        // The original three source literals already run through both real Unit inputs.
        // Retain the rejection and nonpublication oracles, not the obsolete Single run.
        for rooted in [false, true] {
            let (_, owned) = borrow_rejection_unit::checked(
                &text,
                "iteration.ko",
                rooted,
                standard_environments(),
            );
            assert!(
                owned
                    .diagnostics()
                    .iter()
                    .any(|d| d.code().to_string() == "L0137"),
                "{value}/{rooted}: {:?}",
                owned.diagnostics()
            );
            // Empty cleanup also preserves checked()'s Named-owner invariant.
            assert!(
                owned.drops().is_empty(),
                "invalid cleanup must not be published"
            );
            assert!(
                owned.captures().is_empty(),
                "invalid captures must not be published"
            );
        }
    }
}

#[test]
fn element_storage_unit_accepts_owned_and_capture_free_environments() {
    for container in ["Array", "MutableList"] {
        for (ty, value) in [
            ("() -> Unit", "({})"),
            ("move () -> Unit", "move { read(n) }"),
            (
                "move () -> Unit",
                "if (flag) { val captured: move () -> Unit = move { read(n) }\ncaptured } else move {}",
            ),
        ] {
            let text = format!(
                "fun read(n: Int) {{}}\nfun run(inout slots: {container}<{ty}>, xs: List<Int>, flag: Boolean) {{ for (n in xs) {{ slots[0] = {value}\nbreak }} }}"
            );
            for rooted in [false, true] {
                let (_, owned) = borrow_rejection_unit::checked(
                    &text,
                    "iteration.ko",
                    rooted,
                    standard_environments(),
                );
                assert!(
                    owned.diagnostics().is_empty(),
                    "{container}/{value}/{rooted}: {:?}",
                    owned.diagnostics()
                );
                assert!(owned.validate().is_ok());
            }
        }
    }
}

#[test]
fn element_storage_escape_check_preserves_unreachable_tails_and_local_assignments() {
    for exit in ["return", "break", "continue"] {
        let text = format!(
            "fun read(n: Int) {{}}\nfun run(inout slots: Array<() -> Unit>, xs: List<Int>, flag: Boolean) {{ for (n in xs) {{ slots[0] = if (flag) {{ {exit}\n({{ read(n) }}) }} else ({{}}) }} }}"
        );
        for rooted in [false, true] {
            let (_, owned) = borrow_rejection_unit::checked(
                &text,
                "iteration.ko",
                rooted,
                standard_environments(),
            );
            assert!(
                owned.diagnostics().is_empty(),
                "{exit}/{rooted}: {:?}",
                owned.diagnostics()
            );
            assert!(owned.validate().is_ok());
        }
    }
    let text = "fun read(n: Int) {}\nfun run(xs: List<Int>) { var f: () -> Unit = {}\nfor (n in xs) { f = ({ read(n) })\nval used = f() } }";
    for rooted in [false, true] {
        let (_, owned) =
            borrow_rejection_unit::checked(text, "iteration.ko", rooted, standard_environments());
        assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
        assert!(owned.validate().is_ok());
    }
}
