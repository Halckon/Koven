//! 从真实声明与调用解析结果核对字段重借的字节位置和身份。
mod host;
mod reborrow_input;

use koven_offline_kernel::{
    field_reborrow::{Outcome, check},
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
    check(&reborrow_input::from_source(source, caller).unwrap()).unwrap()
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
    let input = reborrow_input::from_source(VAL, "relay").unwrap();
    assert_eq!(input.parent.mode, Mode::Inout);
    assert_eq!(input.parent.span, s(144, 148));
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
    let input = reborrow_input::from_source(&text, "forward").unwrap();
    let [first, second] = input.arguments;
    assert_eq!(first.field, second.field);
    assert_eq!(input.fields[first.field].field.span, at(&text, "payload"));
    assert_eq!(
        check(&input).unwrap(),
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
        DISTINCT.replace(
            "held.left, &held.right",
            "seen = held.left, target = &held.right",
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
    let input = reborrow_input::from_source(&text, "relay").unwrap();
    assert_eq!(check(&input), Ok(Outcome::Accepted));
    for (argument, formal) in input.arguments.iter().zip(input.parameters) {
        let field = input.fields[argument.field].field;
        assert_eq!((field.owner, field.ty), (input.parent.ty, formal.ty));
        assert_eq!(input.types[field.ty], TypeClass::PureMoveOnly);
    }
}

#[test]
fn implicit_borrow_keeps_the_read_only_parent_permission() {
    let text = SHARED.replace("borrow held:", "held:");
    let input = reborrow_input::from_source(&text, "relay").unwrap();
    assert_eq!(input.parent.mode, Mode::Shared);
    let name = text.find("held:").unwrap();
    assert_eq!(
        check(&input).unwrap(),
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
