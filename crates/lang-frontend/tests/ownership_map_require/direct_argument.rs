//! The direct relay must transport the real Map receiver loan, not a String temporary.
use super::*;
use lang_frontend::{
    name_resolution::UnitReferenceTarget,
    ownership_checking::{
        LoanKind, UnitDropPoint, UnitLoanTarget,
        kernel_projection::shadow::{ShadowOutcome, kernel_verdicts},
    },
    type_checking::UnitExpressionId,
};

#[test]
fn map_borrow_direct_retires_only_the_exact_receiver_loan_at_consumer_return() {
    for (text, call_text, in_place_write) in [
        (
            r#"fun main(): Unit {
    var m = mutableMapOf<String, String>()
    m.put("a", "old")
    println(m.requireValue("a"))
    m.put("a", "new")
}"#,
            r#"println(m.requireValue("a"))"#,
            true,
        ),
        (
            r#"fun observe(borrow value: String): Unit { println(value) }
fun read(borrow m: Map<String, String>, borrow key: String): Unit {
    observe(m.requireValue(key))
}"#,
            "observe(m.requireValue(key))",
            false,
        ),
    ] {
        let mut sources = SourceMap::new();
        let source = sources.add_source("map.ko", text).unwrap();
        let lexed = lex(&sources, source).unwrap();
        let file = parse_file(&sources, &lexed).unwrap();
        assert!(file.diagnostics().is_empty());
        let caller = file
            .ast()
            .expressions()
            .iter()
            .find(|(_, node)| sources.slice(node.span()).unwrap() == call_text)
            .expect("literal outer call")
            .0;
        let (environment, types) = standard_environments();
        for input in [
            SourceUnitInput::memory_document(source, &file),
            SourceUnitInput::new("root", "map.ko", source, &file),
        ] {
            let inputs = [input];
            let index = index_compilation_unit(&sources, &inputs).unwrap();
            let unit = index.source_units()[0].id();
            let caller = UnitExpressionId::new(unit, caller);
            let names =
                resolve_compilation_unit_names(&sources, &inputs, &index, &environment).unwrap();
            let names = names.validate().unwrap();
            let typed = check_compilation_unit_types(&sources, &inputs, &names, &types).unwrap();
            assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
            let [require] = typed.map_require_values() else {
                panic!("one literal inner call")
            };
            let require = *require;
            let typed = typed.validate().unwrap();
            let owned = check_compilation_unit_ownership(&sources, &inputs, &names, &types, &typed)
                .unwrap();
            assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
            assert!(owned.deferred().is_empty(), "{:?}", owned.deferred());
            let function = if in_place_write { "main" } else { "read" };
            let shadow =
                kernel_verdicts(&sources, &inputs, names.names(), typed.types(), &[source])
                    .compare(owned.diagnostics());
            let shadow = shadow
                .iter()
                .find(|row| row.name == function)
                .expect("actual caller");
            assert_eq!(shadow.outcome, ShadowOutcome::Agree { rejected: false });

            let [fact] = owned.borrow_results().call_uses() else {
                panic!("one actual map argument handoff")
            };
            let receiver_span = file
                .ast()
                .expressions()
                .get(require.receiver().expression())
                .unwrap()
                .span();
            let [reference] = names.names().references_at(unit, receiver_span) else {
                panic!("one source-qualified receiver")
            };
            let UnitLoanTarget::Place(place) = fact.origin() else {
                panic!("Map source root, not a borrowed temporary")
            };
            assert!(place.is_root());
            assert_eq!(
                reference.target(),
                &UnitReferenceTarget::Symbol(place.root())
            );
            assert_eq!(fact.call(), caller);
            assert_eq!(fact.argument(), require.expression());
            assert_eq!(fact.expression(), require.expression());
            assert_eq!(fact.parent(), None);
            assert_eq!(fact.end_point(), UnitDropPoint::CallReturn(caller));
            assert_eq!(fact.source_loan().call(), require.expression());
            assert_eq!(fact.source_loan().argument(), require.receiver());

            let mut source = owned.loans().iter().filter(|loan| {
                loan.call() == require.expression() && loan.argument() == require.receiver()
            });
            let loan = source.next().expect("actual receiver loan");
            assert!(source.next().is_none());
            assert_eq!(loan.kind(), LoanKind::Shared);
            assert_eq!(loan.target(), fact.origin());
            let mut outer = owned
                .loans()
                .iter()
                .filter(|loan| loan.call() == caller && loan.argument() == fact.argument());
            assert_eq!(
                outer.next().expect("actual outer loan").target(),
                fact.origin()
            );
            assert!(outer.next().is_none());
            if in_place_write {
                assert!(
                    owned.drops().iter().all(|drop| {
                        drop.target()
                            != lang_frontend::ownership_checking::UnitDropTarget::Named(
                                place.root(),
                            )
                            || drop.point() != UnitDropPoint::CallReturn(caller)
                    }),
                    "the subsequent same-root write still needs the map owner"
                );
            }
            assert!(owned.validate().is_ok());
        }
    }
}

#[test]
fn map_borrow_direct_does_not_extend_owned_or_other_consumers() {
    for (body, expected) in [
        ("pair(m.requireValue(key), key)", "L0164"),
        ("consume(m.requireValue(key))", "L0163"),
    ] {
        let text = format!(
            "fun pair(borrow first: String, borrow second: String): Unit {{}}\n\
             fun consume(own value: String): Unit {{}}\n\
             fun run(borrow m: Map<String, String>, borrow key: String): Unit {{ {body} }}"
        );
        let (memory, rooted) = checked_unit(&text);
        for owned in [memory, rooted] {
            assert!(
                owned
                    .diagnostics()
                    .iter()
                    .any(|d| d.code().to_string() == expected),
                "{text}: {:?}",
                owned.diagnostics()
            );
            assert!(owned.borrow_results().call_uses().is_empty());
        }
    }
}

#[test]
fn map_borrow_direct_conflicts_with_earlier_live_inout_only_for_the_same_root() {
    use lang_frontend::diagnostic::DiagnosticDetail;

    for receiver in ["m", "other"] {
        let text = format!(
            r#"fun observe(borrow value: String): Unit {{ println(value) }}
fun hold(inout target: MutableMap<String, String>, own action: Unit): Unit {{}}
fun run(): Unit {{
    var m = mutableMapOf<String, String>()
    var other = mutableMapOf<String, String>()
    hold(&m, observe({receiver}.requireValue("a")))
}}"#
        );
        let acquired = text.find("&m,").expect("first actual");
        let receiver_at = text
            .find(&format!("{receiver}.requireValue"))
            .expect("later Map receiver");
        let (memory, rooted) = checked_unit(&text);
        for owned in [memory, rooted] {
            if receiver == "m" {
                let [diagnostic] = owned.diagnostics() else {
                    panic!(
                        "expected only the live overlap error: {:?}",
                        owned.diagnostics()
                    );
                };
                assert_eq!(diagnostic.code().to_string(), "L0135");
                let span = diagnostic.primary_span();
                assert_eq!((span.start(), span.end()), (receiver_at, receiver_at + 1));
                assert!(diagnostic.details().iter().any(|detail| matches!(
                    detail,
                    DiagnosticDetail::Label(label)
                    if label.message() == "conflicting loan starts here"
                        && label.span().source_id() == span.source_id()
                        && label.span().start() == acquired
                        && label.span().end() == acquired + 1
                )));
                assert!(owned.borrow_results().call_uses().is_empty());
            } else {
                assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
                let [fact] = owned.borrow_results().call_uses() else {
                    panic!("a distinct Map still relays one live slot")
                };
                let mut held = owned.loans().iter().filter(|loan| {
                    loan.kind() == LoanKind::Exclusive && loan.begin_span().start() == acquired
                });
                let exclusive = held.next().expect("live first-argument loan");
                assert!(held.next().is_none());
                let UnitLoanTarget::Place(exclusive_root) = exclusive.target() else {
                    panic!("the first operand is a real exclusive root")
                };
                let UnitLoanTarget::Place(relay_root) = fact.origin() else {
                    panic!("the relay must borrow the distinct Map root")
                };
                assert!(exclusive_root.is_root() && relay_root.is_root());
                assert_ne!(exclusive_root.root(), relay_root.root());
                assert_ne!(exclusive.call(), fact.call());
                assert_eq!(fact.end_point(), UnitDropPoint::CallReturn(fact.call()));
                assert!(owned.validate().is_ok());
            }
        }
    }
}
