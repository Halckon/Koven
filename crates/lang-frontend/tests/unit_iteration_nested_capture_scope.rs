//! Iteration-local loans in nested callables, checked through the Unit pipeline.

use lang_frontend::type_checking::standard_environments;

#[path = "support/borrow_rejection_unit.rs"]
mod borrow_rejection_unit;
#[path = "unit_iteration_nested_capture_scope/escape.rs"]
mod escape;
#[path = "support/iteration_unit_evidence.rs"]
mod iteration_unit_evidence;
use iteration_unit_evidence::with_iteration_unit_evidence;
#[path = "support/parser_test_assertions.rs"]
mod parser_test_assertions;
#[path = "unit_iteration_nested_capture_scope/pending_call.rs"]
mod pending_call;
#[path = "support/nullable_ownership_unit.rs"]
mod unit_ownership_evidence;

#[test]
fn nested_alternative_captures_cannot_outlive_either_iteration_local_source() {
    let original = nested_conditional_capture_source("{ read(xs) }");
    assert_iteration_local_capture_scope(&original, &["xs", "ys"]);
    assert_iteration_local_capture_scope(&original.replace("{ read(ys) }", "{}"), &["xs"]);
}

#[test]
fn loop_carried_environments_distinguish_scope_escape_from_unsupported_transport() {
    let text = "fun read(xs: List<Int>) {}\nfun run(flags: List<Boolean>) {
            var f: () -> Unit = {}
            var g: () -> Unit = {}
            for (_ in flags) {
                val prior = f
                val xs = listOf(1)
                block { g = prior }
                block { f = ({ read(xs) }) }
            }
            val first = g()
            val second = f()
        }";
    assert_iteration_local_capture_scope(text, &["xs"]);
    let no_escape = text
        .replace("                val xs = listOf(1)\n", "")
        .replace(
            "            for (_ in flags)",
            "            val xs = listOf(1)\n            for (_ in flags)",
        );
    for rooted in [false, true] {
        let (sources, _, owned) = unit_ownership_evidence::checked(
            &no_escape,
            "iteration.ko",
            rooted,
            standard_environments(),
        );
        let [diagnostic] = owned.diagnostics() else {
            panic!("one loop transport boundary: {:?}", owned.diagnostics());
        };
        assert_eq!(diagnostic.code().to_string(), "L0164");
        assert_eq!(
            diagnostic.message(),
            "shared closure capture across a loop requires conditional owner transport"
        );
        let span = diagnostic.primary_span();
        assert_eq!(sources.slice(span), Ok("xs"));
        assert_eq!(
            span.start(),
            no_escape.find("read(xs)").unwrap() + "read(".len()
        );
        assert!(owned.deferred().is_empty());
        assert!(owned.iterations().is_empty());
        assert!(owned.drops().is_empty());
        assert!(owned.loans().is_empty());
        assert!(owned.validate().is_err());
    }
}

#[test]
fn nested_optional_capture_cannot_outlive_its_iteration_local_source() {
    let original = nested_conditional_capture_source("{}");
    assert_iteration_local_capture_scope(&original, &["ys"]);
    assert_iteration_local_capture_scope(&original.replace("{ read(ys) }", "{}"), &[]);
}

fn assert_iteration_local_capture_scope(text: &str, escaping: &[&str]) {
    use lang_frontend::diagnostic::DiagnosticDetail;
    for rooted in [false, true] {
        let (sources, _, owned) =
            unit_ownership_evidence::checked(text, "iteration.ko", rooted, standard_environments());
        assert!(owned.deferred().is_empty(), "{:?}", owned.deferred());
        assert_eq!(
            owned.diagnostics().len(),
            escaping.len(),
            "{:?}",
            owned.diagnostics()
        );
        for (diagnostic, name) in owned.diagnostics().iter().zip(escaping) {
            assert_eq!(diagnostic.code().to_string(), "L0135");
            let primary = diagnostic.primary_span();
            assert_eq!(sources.slice(primary), Ok(*name));
            assert_eq!(
                primary.start(),
                text.find(&format!("read({name})")).unwrap() + "read(".len()
            );
            let [DiagnosticDetail::Label(declaration)] = diagnostic.details() else {
                panic!("the conflict identifies its iteration-local source");
            };
            assert_eq!(sources.slice(declaration.span()), Ok(*name));
            assert_eq!(
                declaration.span().start(),
                text.find(&format!("val {name}")).unwrap() + "val ".len()
            );
        }
        if escaping.is_empty() {
            assert_eq!(owned.iterations().len(), 1);
            assert!(owned.clone().validate().is_ok());
        } else {
            assert!(owned.iterations().is_empty());
            assert!(owned.drops().is_empty());
            assert!(owned.loans().is_empty());
            assert!(owned.direct_call_loan_ends().is_empty());
            assert!(owned.clone().validate().is_err());
        }
    }
}

fn nested_conditional_capture_source(initial: &str) -> String {
    "fun read(xs: List<Int>) {}\nfun run(flags: List<Boolean>) {
            var f: move () -> Unit = move {}
            for (flag in flags) {
                val xs = listOf(1)
                val ys = listOf(2)
                var g: () -> Unit = __INITIAL__
                if (flag) { g = { read(ys) } }
                f = move { val used = g() }
            }
            val used = f()
        }"
    .replace("__INITIAL__", initial)
}
