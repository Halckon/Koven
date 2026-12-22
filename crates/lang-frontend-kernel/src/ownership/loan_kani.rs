use super::{Place, write_error};
use crate::input::{Argument, ElementIndex, Field, FieldAccess, FieldPlace, Local, Root, Span};

fn any_span() -> Span {
    let start: usize = kani::any();
    let end: usize = kani::any();
    Span { start, end }
}

fn any_element_index() -> ElementIndex {
    match kani::any::<u8>() % 2 {
        0 => ElementIndex::Known(kani::any()),
        _ => ElementIndex::Unknown,
    }
}

fn any_place() -> Place {
    match kani::any::<u8>() % 3 {
        0 => Place::Whole,
        1 => Place::Field(any_span()),
        _ => Place::Element(any_element_index()),
    }
}

fn any_root() -> Root {
    match kani::any::<u8>() % 4 {
        0 => Root::Owned,
        1 => Root::Shared,
        2 => Root::Exclusive,
        _ => Root::Captured,
    }
}

fn any_field_access() -> FieldAccess {
    match kani::any::<u8>() % 3 {
        0 => FieldAccess::Inline,
        1 => FieldAccess::Payload,
        _ => FieldAccess::ReadOnly,
    }
}

#[kani::proof]
fn loan_place_overlaps_reflexive_symmetric_and_whole_dominates() {
    let a = any_place();
    let b = any_place();
    // 自反性：任何访问位置都与自身重叠。
    assert!(a.overlaps(a));
    // 对称性。
    assert_eq!(a.overlaps(b), b.overlaps(a));
    // 整根与任意位置重叠。
    assert!(Place::Whole.overlaps(b));
    assert!(a.overlaps(Place::Whole));
    // 未知元素与任意位置重叠（字段与元素之间无分离证据）。
    assert!(Place::Element(ElementIndex::Unknown).overlaps(b));
}

#[kani::proof]
fn loan_place_overlaps_exact_disjointness() {
    let s1 = any_span();
    let s2 = any_span();
    assert_eq!(Place::Field(s1).overlaps(Place::Field(s2)), s1 == s2);

    let i1: i128 = kani::any();
    let i2: i128 = kani::any();
    assert_eq!(
        Place::Element(ElementIndex::Known(i1)).overlaps(Place::Element(ElementIndex::Known(i2))),
        i1 == i2
    );

    // 字段与元素永不分离。
    let elem = any_element_index();
    assert!(Place::Field(s1).overlaps(Place::Element(elem)));
}

#[kani::proof]
fn loan_write_error_matches_static_writability_spec() {
    let root = Local {
        ty: 0,
        scoped: kani::any(),
        root: any_root(),
        mutable: kani::any(),
    };
    let has_element: bool = kani::any();
    let has_field: bool = kani::any();
    let receiver: bool = kani::any();
    let access = any_field_access();

    let argument = Argument {
        local: 0,
        span: Span { start: 0, end: 1 },
        field: has_field.then_some(FieldPlace {
            field: Field {
                owner: 0,
                span: Span { start: 0, end: 1 },
                ty: 0,
            },
            access,
        }),
        element: has_element.then_some(ElementIndex::Known(0)),
        receiver,
        name: None,
    };

    let outer_writable = if has_element {
        true
    } else if has_field {
        match access {
            FieldAccess::Inline => root.mutable,
            FieldAccess::Payload => true,
            FieldAccess::ReadOnly => false,
        }
    } else if receiver {
        true
    } else {
        root.mutable
    };

    let actual = write_error(&root, &argument);
    if !outer_writable || root.root == Root::Shared {
        let code = actual.expect("expected LOAN_IMMUTABLE");
        assert!(code.len() == b"LOAN_IMMUTABLE".len());
        assert!(code.as_bytes()[0] == b'L');
    } else if root.root == Root::Captured {
        let code = actual.expect("expected IMMUTABLE_CAPTURE");
        assert!(code.len() == b"IMMUTABLE_CAPTURE".len());
        assert!(code.as_bytes()[0] == b'I');
    } else {
        assert!(actual.is_none());
    }
}
