//! 从真实声明与调用解析结果核对字段重借的字节位置和身份。
#[path = "baseline/compare.rs"]
mod compare;
mod host;
#[path = "field_reborrow/multi.rs"]
mod multi;
mod reborrow_input;

use koven_offline_kernel::{
    field_reborrow::{Outcome, Rejection, Root, check_with_bindings, diagnostics},
    input::{Mode, Span, TypeClass},
};

const DISTINCT: &str =
    include_str!("../../differential_cases/projected-reborrow-distinct-fields.ko");
const SAME: &str = include_str!("../../differential_cases/projected-reborrow-same-field.ko");
const SHARED: &str = include_str!("../../differential_cases/projected-reborrow-shared-parent.ko");
const VAL: &str = include_str!("../../differential_cases/projected-reborrow-val-field.ko");

fn s(start: usize, end: usize) -> Span {
    Span { start, end }
}

fn replay(source: &str, caller: &str) -> Outcome {
    let (input, bindings) = reborrow_input::from_source(source, caller).unwrap();
    check_with_bindings(&input, bindings).unwrap()
}

#[test]
fn all_four_snapshots_supply_the_original_permissions_and_diagnostic_locations() {
    assert_eq!(replay(DISTINCT, "relay"), Outcome::Accepted);
    for (source, code, primary, origin) in [
        (SAME, "L0135", s(183, 184), s(172, 181)),
        (SHARED, "L0134", s(184, 185), s(145, 149)),
        (VAL, "L0134", s(183, 184), s(144, 148)),
    ] {
        assert_eq!(
            replay(source, "relay"),
            Outcome::Rejected {
                code,
                primary,
                origin,
                parameter: s(81, 101),
            }
        );
    }
    let (input, _) = reborrow_input::from_source(VAL, "relay").unwrap();
    let Root::ParentLoan(parent) = input.root else {
        panic!("expected parent loan")
    };
    assert_eq!(parent.mode, Mode::Inout);
    assert_eq!(parent.span, s(144, 148));
    let [left, right] = input.arguments.map(|arg| input.fields[arg.field]);
    assert!(left.mutable && !right.mutable);
    assert_eq!((left.field.span, right.field.span), (s(17, 21), s(35, 40)));
    assert_eq!(input.types[right.field.ty], TypeClass::PureMoveOnly);
}

fn at(source: &str, token: &str) -> Span {
    let start = source.find(token).unwrap();
    s(start, start + token.len())
}

#[test]
fn field_identity_survives_renaming_reordering_and_multibyte_prefixes() {
    let text = format!("// 声明和调用的偏移发生变化\n{}", SAME)
        .replace(
            "var left: String, var right: String",
            "var spare: String, var payload: String",
        )
        .replace("held.left", "node.payload")
        .replace("held:", "node:")
        .replace("relay", "forward")
        .replace("visit", "touch")
        .replace("Holder", "Record");
    let (input, bindings) = reborrow_input::from_source(&text, "forward").unwrap();
    let [first, second] = input.arguments;
    assert_eq!(first.field, second.field);
    assert_eq!(input.fields[first.field].field.span, at(&text, "payload"));
    assert_eq!(
        check_with_bindings(&input, bindings).unwrap(),
        Outcome::Rejected {
            code: "L0135",
            primary: at(&text, "&"),
            origin: at(&text, "node.payload"),
            parameter: at(&text, "inout target: String"),
        }
    );
}

#[test]
fn reverse_conflict_keeps_the_first_ampersand_as_its_origin() {
    let text = DISTINCT
        .replace(
            "borrow seen: String, inout target: String",
            "inout seen: String, borrow target: String",
        )
        .replace("target = \"new\"", "seen = \"new\"")
        .replace("held.left, &held.right", "&held.left, held.left");
    let last = text.rfind("held.left").unwrap();
    assert_eq!(
        replay(&text, "relay"),
        Outcome::Rejected {
            code: "L0135",
            primary: s(last, last + "held.left".len()),
            origin: at(&text, "&"),
            parameter: at(&text, "borrow target: String"),
        }
    );
}

#[test]
fn named_field_arguments_keep_source_order_and_selected_formal_spans() {
    for args in [
        "seen = held.left, target = &held.right",
        "target = &held.right, seen = held.left",
        "held.left, target = &held.right",
    ] {
        let text = DISTINCT.replace("held.left, &held.right", args);
        assert_eq!(replay(&text, "relay"), Outcome::Accepted, "{args}");
    }
    let text = SAME.replace(
        "held.left, &held.left",
        "target = &held.left, seen = held.left",
    );
    let read = text.rfind("held.left").unwrap();
    assert_eq!(
        replay(&text, "relay"),
        Outcome::Rejected {
            code: "L0135",
            primary: s(read, read + "held.left".len()),
            origin: at(&text, "&"),
            parameter: at(&text, "borrow seen: String"),
        }
    );
}

#[test]
fn reverse_binding_keeps_distinct_field_types_and_reports_the_first_readonly_write() {
    let text = DISTINCT
        .replace("var left: String", "var left: Int")
        .replace("borrow seen: String", "borrow seen: Int")
        .replace("Holder(\"a\"", "Holder(1")
        .replace(
            "held.left, &held.right",
            "target = &held.right, seen = held.left",
        );
    let (input, bindings) = reborrow_input::from_source(&text, "relay").unwrap();
    assert_eq!(bindings, [1, 0]);
    assert_ne!(input.parameters[0].ty, input.parameters[1].ty);
    assert_eq!(check_with_bindings(&input, bindings), Ok(Outcome::Accepted));

    let text = SHARED.replace("borrow seen:", "inout seen:").replace(
        "held.left, &held.right",
        "target = &held.right, seen = &held.left",
    );
    assert_eq!(
        replay(&text, "relay"),
        Outcome::Rejected {
            code: "L0134",
            primary: at(&text, "&"),
            origin: at(&text, "held"),
            parameter: at(&text, "inout target: String"),
        }
    );
}

fn reversed_errors(text: &str, caller: &str) -> Vec<Rejection> {
    let (input, bindings) = reborrow_input::from_source(text, caller).unwrap();
    assert_eq!(bindings, [1, 0]);
    diagnostics(&input, bindings).unwrap().collect()
}

#[test]
fn two_denied_writes_keep_both_markers_and_their_own_selected_parameters() {
    let parent = r#"class Holder(var left: String, var right: String)
fun visit(inout seen: String, inout target: String): Unit { }
fun relay(borrow held: Holder): Unit { visit(target = &held.left, seen = &held.left) }
fun main(): Unit { var h = Holder("a", "b"); relay(h) }
"#;
    let local = r#"class Holder(val left: String, val right: String)
fun visit(inout seen: String, inout target: String): Unit { }
fun main(): Unit { var h = Holder("a", "b"); visit(target = &h.right, seen = &h.left) }
"#;
    for (text, caller, origin) in [
        (parent, "relay", at(parent, "held")),
        (local, "main", s(135, 136)),
    ] {
        let second = text.rfind('&').unwrap();
        let expected = [
            (at(text, "&"), "inout target: String"),
            (s(second, second + 1), "inout seen: String"),
        ]
        .map(|(primary, formal)| Rejection {
            code: "L0134",
            primary,
            origin,
            parameter: at(text, formal),
        });
        assert_eq!(reversed_errors(text, caller), expected);
    }
}

#[test]
fn frontend_comparison_checks_the_second_label_even_when_code_and_count_match() {
    use compare::{Comparison, compare_diagnostics};
    let text = SHARED.replace("borrow seen:", "inout seen:").replace(
        "held.left, &held.right",
        "target = &held.right, seen = &held.left",
    );
    let mut errors = reversed_errors(&text, "relay");
    assert_eq!(errors.len(), 2);
    let compare = |errors: &[Rejection]| {
        compare_diagnostics(
            &text,
            errors
                .iter()
                .map(|r| (r.code, r.primary, r.origin, r.parameter)),
        )
    };
    assert_eq!(compare(&errors), Ok(Comparison::Match));
    errors[1].parameter = errors[0].parameter;
    assert!(matches!(compare(&errors), Ok(Comparison::Different(_))));
    assert!(matches!(
        compare(&errors[..1]),
        Ok(Comparison::Different(_))
    ));
    assert!(compare_diagnostics("fun (", std::iter::empty()).is_err());
}

#[test]
fn a_read_after_the_same_write_conflicts_only_if_the_write_was_granted() {
    let mutable = r#"class Holder(var left: String, var right: String)
fun visit(borrow seen: String, inout target: String): Unit { }
fun main(): Unit { val h = Holder("a", "b"); visit(target = &h.left, seen = h.left) }
"#;
    let readonly = mutable.replace("var left:", "val left:");
    assert_eq!(
        reversed_errors(&readonly, "main"),
        [Rejection {
            code: "L0134",
            primary: at(&readonly, "&"),
            origin: s(136, 137),
            parameter: at(&readonly, "inout target: String"),
        }]
    );
    assert_eq!(
        reversed_errors(mutable, "main"),
        [Rejection {
            code: "L0135",
            primary: s(189, 195),
            origin: at(mutable, "&"),
            parameter: at(mutable, "borrow seen: String"),
        }]
    );
}

#[test]
fn invalid_argument_labels_never_supply_a_field_reborrow_input() {
    for args in [
        "missing = held.left, target = &held.right",
        "seen = held.left, seen = &held.right",
        "seen = held.left, &held.right",
    ] {
        let text = DISTINCT.replace("held.left, &held.right", args);
        assert!(
            reborrow_input::from_source(&text, "relay").is_err(),
            "{args}"
        );
    }
}

#[test]
fn an_extra_statement_nested_access_or_different_call_shape_cannot_be_discarded() {
    let changed = [
        DISTINCT.replace(
            "visit(held.left, &held.right)",
            "visit(held.left, &held.right); visit(held.left, &held.right)",
        ),
        DISTINCT.replace(
            "visit(held.left, &held.right)",
            "if (true) { visit(held.left, &held.right) }",
        ),
        DISTINCT
            .replace("relay(inout held: Holder)", "relay(own held: Holder)")
            .replace("relay(&h)", "relay(h)"),
        DISTINCT.replace(
            "visit(held.left, &held.right)",
            "visit(\"literal\", &held.right)",
        ),
        DISTINCT
            .replace(
                "class Holder(var left: String, var right: String)",
                "class Boxed(val text: String)\nclass Holder(var left: Boxed, var right: String)",
            )
            .replace("visit(held.left,", "visit(held.left.text,")
            .replace("Holder(\"a\",", "Holder(Boxed(\"a\"),"),
    ];
    for text in changed {
        assert!(
            reborrow_input::from_source(&text, "relay").is_err(),
            "{text}"
        );
    }
}

#[test]
fn a_concrete_generic_owner_supplies_the_instantiated_field_type() {
    let text = DISTINCT
        .replace(
            "Holder(var left: String, var right: String)",
            "Holder<T>(var left: T, var right: T)",
        )
        .replace("held: Holder", "held: Holder<String>");
    let (input, bindings) = reborrow_input::from_source(&text, "relay").unwrap();
    assert_eq!(check_with_bindings(&input, bindings), Ok(Outcome::Accepted));
    let Root::ParentLoan(parent) = input.root else {
        panic!("expected parent loan")
    };
    for (argument, formal) in input.arguments.iter().zip(input.parameters) {
        let field = input.fields[argument.field].field;
        assert_eq!((field.owner, field.ty), (parent.ty, formal.ty));
        assert_eq!(input.types[field.ty], TypeClass::PureMoveOnly);
    }
}

#[test]
fn implicit_borrow_keeps_the_read_only_parent_permission() {
    let text = SHARED.replace("borrow held:", "held:");
    let (input, bindings) = reborrow_input::from_source(&text, "relay").unwrap();
    assert!(matches!(input.root, Root::ParentLoan(p) if p.mode == Mode::Shared));
    let name = text.find("held:").unwrap();
    assert_eq!(
        check_with_bindings(&input, bindings).unwrap(),
        Outcome::Rejected {
            code: "L0134",
            primary: at(&text, "&"),
            origin: s(name, name + "held".len()),
            parameter: at(&text, "inout target: String"),
        }
    );
}

#[test]
fn a_borrowed_unit_signature_cannot_be_replayed_as_an_ordinary_unit_call() {
    for text in [
        SHARED.replace(
            "relay(borrow held: Holder): Unit",
            "relay(borrow held: Holder): borrow Unit from held",
        ),
        DISTINCT.replace(
            "inout target: String): Unit",
            "inout target: String): borrow Unit from seen",
        ),
    ] {
        host::with_source(&text, |_, _, _| Ok(())).unwrap();
        assert!(reborrow_input::from_source(&text, "relay").is_err());
    }
}

#[test]
fn caller_replay_only_uses_the_selected_callee_signature() {
    let text = DISTINCT.replace("target = \"new\"", "println(seen); target = \"new\"");
    assert_eq!(replay(&text, "relay"), Outcome::Accepted);
}

#[test]
fn value_classes_with_the_same_field_names_never_supply_an_ordinary_class_witness() {
    let value = DISTINCT.replace("class Holder", "value class Holder");
    let numbers = value
        .replace("String", "Int")
        .replace("\"a\"", "1")
        .replace("\"b\"", "2")
        .replace("\"new\"", "3");
    for text in [value, numbers] {
        host::with_source(&text, |_, _, _| Ok(())).unwrap();
        assert!(reborrow_input::from_source(&text, "relay").is_err());
    }
}

#[test]
fn initialized_local_field_calls_preserve_source_order_and_binding_identity() {
    let text = r#"// 本地持有的普通 class
class Holder(var left: String, var right: String)
fun visit(borrow seen: String, inout target: String): Unit { }
fun main(): Unit { val h = Holder("a", "b"); visit(target = &h.right, seen = h.left) }
"#;
    for binding in ["val", "var"] {
        let source = text.replace("val h =", &format!("{binding} h ="));
        assert_eq!(replay(&source, "main"), Outcome::Accepted);
        let readonly = source.replace("var right:", "val right:");
        let root = readonly.find("h = Holder").unwrap();
        assert_eq!(
            replay(&readonly, "main"),
            Outcome::Rejected {
                code: "L0134",
                primary: at(&readonly, "&"),
                origin: s(root, root + 1),
                parameter: at(&readonly, "inout target: String"),
            }
        );
        let aliased = source.replace("&h.right", "&h.left");
        let last = aliased.rfind("h.left").unwrap();
        assert_eq!(
            replay(&aliased, "main"),
            Outcome::Rejected {
                code: "L0135",
                primary: s(last, last + "h.left".len()),
                origin: at(&aliased, "&"),
                parameter: at(&aliased, "borrow seen: String"),
            }
        );
    }
}

#[test]
fn unsupported_local_initializers_or_extra_operations_cannot_supply_a_fresh_owner() {
    let text = r#"
class Holder(var left: String, var right: String)
fun visit(borrow seen: String, inout target: String): Unit { }
fun label(): String = "a"
fun make(): Holder = Holder("a", "b")
fun main(): Unit { val item = Holder("a", "b"); visit(item.left, &item.right) }
"#;
    for source in [
        text.replace("val item = Holder(\"a\", \"b\")", "val item = make()"),
        text.replace("val item = Holder(\"a\",", "val item = Holder(label(),"),
        text.replace(
            "val item = Holder(\"a\",",
            "val item = Holder(\"${label()}\",",
        ),
        text.replace("; visit(item", "; println(\"before\"); visit(item"),
        text.replace(
            "; visit(item",
            "; val other = Holder(\"c\", \"d\"); visit(other",
        ),
        text.replace("visit(item.left", "visit(Holder(\"c\", \"d\").left"),
        text.replace("class Holder", "value class Holder"),
    ] {
        host::with_source(&source, |_, _, _| Ok(())).unwrap();
        assert!(
            reborrow_input::from_source(&source, "main").is_err(),
            "{source}"
        );
    }
}

#[test]
fn matrix_modes_cannot_substitute_the_other_root_even_if_the_caller_name_matches() {
    let wrong_main = DISTINCT
        .split("fun main")
        .next()
        .unwrap()
        .replace("fun relay", "fun main");
    let owned_relay = DISTINCT
        .replace(
            "fun relay(inout held: Holder): Unit {",
            "fun relay(): Unit { val held = Holder(\"a\", \"b\");",
        )
        .replace("relay(&h)", "relay()");
    reborrow_input::from_source(&wrong_main, "main").unwrap();
    reborrow_input::from_source(&owned_relay, "relay").unwrap();
    assert!(reborrow_input::matrix_input(&wrong_main, true).is_err());
    assert!(reborrow_input::matrix_input(&owned_relay, false).is_err());
}

#[test]
fn a_three_cycle_maps_source_to_declaration_even_when_the_callee_is_declared_later() {
    let text = "class Holder(var left: String, var right: Int)\n\
        fun main(): Unit { val h = Holder(\"a\", 2); visit(c = &h.left, a = h.right, b = h.left) }\n\
        fun visit(borrow a: Int, borrow b: String, inout c: String): Unit { }\n";
    let (input, order) = reborrow_input::from_source_with_arity::<3>(text, "main").unwrap();
    assert_eq!(order, [2, 0, 1]);
    let errors: Vec<_> = diagnostics(&input, order)
        .unwrap()
        .map(|r| (r.code, r.primary, r.origin, r.parameter))
        .collect();
    let start = text.rfind("h.left").unwrap();
    assert_eq!(
        errors,
        [(
            "L0135",
            s(start, start + "h.left".len()),
            at(text, "&"),
            at(text, "borrow b: String")
        )]
    );
    assert_eq!(
        compare::compare_diagnostics(text, errors.into_iter()),
        Ok(compare::Comparison::Match)
    );
}
