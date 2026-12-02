use super::whole_call_input::project_with_parameters;
use super::{AFTER, site};
use koven_offline_kernel::Failure;
use koven_offline_kernel::input::{Mode, Op, TypeClass};
use koven_offline_kernel::ownership::check_flow;

const AFTER_FIELD: &str =
    include_str!("../../../differential_cases/move-after-field-borrow-call.ko");
const DURING_FIELD: &str =
    include_str!("../../../differential_cases/move-during-field-borrow-call.ko");

#[test]
fn the_field_keeps_its_declared_type_and_full_source_place() {
    let (input, formals) = project_with_parameters(AFTER_FIELD, "transfer").unwrap();
    assert_eq!(formals, [site(41, 58), site(60, 80)]);
    let Op::CallSharedFieldOwn {
        callee,
        arguments: [shared, owned],
        field,
    } = &input.blocks[0].statements[2].op
    else {
        panic!("the source borrows a field")
    };
    let signature = &input.callees[*callee];
    assert_eq!(
        (field.owner, field.span),
        (input.locals[shared.local].ty, site(19, 21))
    );
    assert_ne!(field.ty, field.owner);
    assert_eq!(input.types[field.ty], TypeClass::Copyable);
    assert_eq!(
        (signature[0].ty, signature[0].mode),
        (field.ty, Mode::Shared)
    );
    assert_eq!(
        (signature[1].ty, signature[1].mode),
        (input.locals[owned.local].ty, Mode::Own)
    );
    assert_eq!((shared.local, shared.span), (0, site(194, 205)));
    assert_eq!((owned.local, owned.span), (1, site(207, 216)));
    assert_eq!(check_flow(input), Ok(()));
}

#[test]
fn identical_roots_report_the_whole_argument_the_borrowed_place_and_the_owned_formal() {
    let (input, formals) = project_with_parameters(DURING_FIELD, "transfer").unwrap();
    assert_eq!(
        check_flow(input),
        Err(Failure::Reject {
            code: "LOAN_CONFLICT",
            local: 0,
            span: site(207, 215),
            conflict: Some(site(194, 205)),
        })
    );
    assert_eq!(
        &DURING_FIELD[formals[1].start..formals[1].end],
        "own second: Resource"
    );
    assert_eq!(formals[1], site(60, 80));
}

#[test]
fn the_selected_field_and_formal_follow_symbol_identity_past_an_unselected_overload() {
    let source = format!(
        "class Packet(val id: Int)\nfun inspect(borrow first: String, own second: Packet): Unit {{}}\n{}",
        AFTER_FIELD
            .replace(
                "class Resource(val id: Int)",
                "class Resource(val number: Int)"
            )
            .replace("own second: Resource", "own second: Packet")
            .replace("unrelated = Resource(2)", "unrelated = Packet(2)")
            .replace("original.id", "original.number")
    );
    let (input, params) = project_with_parameters(&source, "transfer").unwrap();
    let Op::CallSharedFieldOwn {
        field,
        arguments: [a, b],
        ..
    } = &input.blocks[0].statements[2].op
    else {
        panic!("missing field")
    };
    assert_eq!(&source[field.span.start..field.span.end], "number");
    assert_eq!(&source[a.span.start..a.span.end], "original.number");
    assert_eq!(field.owner, input.locals[a.local].ty);
    assert_ne!(field.owner, input.locals[b.local].ty);
    assert_eq!(params[1].start, source.rfind("own second: Packet").unwrap());
    assert_eq!(check_flow(input), Ok(()));
}

#[test]
fn swapping_the_roots_preserves_the_field_owner_for_the_return() {
    let source = AFTER_FIELD
        .replace(
            "inspect(original.id, unrelated)",
            "inspect(unrelated.id, original)",
        )
        .replace("return original", "return unrelated");
    let (input, _) = project_with_parameters(&source, "transfer").unwrap();
    assert_eq!(check_flow(input), Ok(()));
    let moved = source.replace("return unrelated", "return original");
    let start = moved.rfind("original").unwrap();
    let (input, _) = project_with_parameters(&moved, "transfer").unwrap();
    assert_eq!(
        check_flow(input),
        Err(Failure::Reject {
            code: "MOVE_UNAVAILABLE",
            local: 0,
            span: site(start, start + "original".len()),
            conflict: None,
        })
    );
}

#[test]
fn identically_named_fields_keep_the_borrowed_receivers_declaration_byte_span() {
    let source = "// 同名字段 🍂
class First(val id: Int)
class Second(val id: Int)
fun inspect(borrow value: Int, own taken: First): Unit {}
fun transfer(): Second {
    val first = First(1)
    val second = Second(2)
    inspect(second.id, first)
    return second
}
";
    let (input, _) = project_with_parameters(source, "transfer").unwrap();
    let steps = &input.blocks[0].statements;
    let Op::CallSharedFieldOwn {
        arguments: [shared, owned],
        field,
        ..
    } = &steps[2].op
    else {
        panic!("expected the field of the second local")
    };
    assert_ne!(input.locals[0].ty, input.locals[1].ty);
    assert_eq!(
        (field.owner, field.span),
        (input.locals[1].ty, site(63, 65))
    );
    assert_eq!((shared.local, shared.span), (1, site(219, 228)));
    assert_eq!((owned.local, owned.span), (0, site(230, 235)));
    assert!(matches!(steps[3].op, Op::Move(1)));
    assert_eq!(steps[3].span, site(248, 254));
    assert_eq!(check_flow(input), Ok(()));
}

#[test]
fn the_direct_call_and_a_computed_borrow_cannot_be_misrepresented_as_a_stored_field() {
    let (direct, _) = project_with_parameters(AFTER, "transfer").unwrap();
    assert!(matches!(
        direct.blocks[0].statements[2].op,
        Op::CallUnit { .. }
    ));
    let computed = AFTER_FIELD.replace("original.id, unrelated", "original.id + 1, unrelated");
    assert!(project_with_parameters(&computed, "transfer").is_err());
}

#[test]
fn conflict_anchors_follow_renamed_fields_and_reordered_declarations() {
    let renamed = DURING_FIELD
        .replace("id", "number")
        .replace("original", "carried");
    let reordered = DURING_FIELD.replace(
        "val original = Resource(1)\n    val unrelated = Resource(2)",
        "val unrelated = Resource(2)\n    val original = Resource(1)",
    );
    for (source, field_use, root_name, slot) in [
        (renamed.as_str(), "carried.number", "carried", 0),
        (reordered.as_str(), "original.id", "original", 1),
    ] {
        let (input, params) = project_with_parameters(source, "transfer").unwrap();
        let origin = source.rfind(field_use).unwrap();
        let primary = source[origin..].find(", ").unwrap() + origin + 2;
        let parameter = source.find("own second: Resource").unwrap();
        assert_eq!(
            params[1],
            site(parameter, parameter + "own second: Resource".len())
        );
        assert_eq!(
            check_flow(input),
            Err(Failure::Reject {
                code: "LOAN_CONFLICT",
                local: slot,
                span: site(primary, primary + root_name.len()),
                conflict: Some(site(origin, origin + field_use.len())),
            })
        );
    }
}
