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

#[kani::proof]
fn loan_place_ord_is_total_and_whole_is_minimum() {
    let a = any_place();
    let b = any_place();
    let c = any_place();

    // Whole 必须是最小元素，确保 check_call 的 range((local, Place::Whole)..) 覆盖同根所有位置。
    assert!(Place::Whole <= a);
    assert!(Place::Whole <= b);

    // 自反性、反对称性与传递性。
    assert_eq!(a.cmp(&a), std::cmp::Ordering::Equal);
    if a <= b && b <= a {
        assert_eq!(a, b);
    }
    if a <= b && b <= c {
        assert!(a <= c);
    }
}

fn is_loan_immutable(err: Option<&'static str>) -> bool {
    matches!(err, Some(code) if code.len() == b"LOAN_IMMUTABLE".len() && code.as_bytes()[0] == b'L')
}

fn is_immutable_capture(err: Option<&'static str>) -> bool {
    matches!(err, Some(code) if code.len() == b"IMMUTABLE_CAPTURE".len() && code.as_bytes()[0] == b'I')
}

#[kani::proof]
fn loan_write_error_precedence_for_shared_readonly_and_element() {
    let root = Local {
        ty: 0,
        scoped: kani::any(),
        root: any_root(),
        mutable: kani::any(),
    };
    let access = any_field_access();
    let receiver: bool = kani::any();
    let has_field: bool = kani::any();
    let has_element: bool = kani::any();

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
        element: has_element.then_some(ElementIndex::Unknown),
        receiver,
        name: None,
    };

    let err = write_error(&root, &argument);
    // Shared 根无论可变性、元素、字段或 receiver 如何，一律返回 LOAN_IMMUTABLE。
    if root.root == Root::Shared {
        assert!(is_loan_immutable(err));
    }
    // 非元素访问的 ReadOnly 字段一律报 LOAN_IMMUTABLE（优先于 IMMUTABLE_CAPTURE）。
    if !has_element && has_field && access == FieldAccess::ReadOnly {
        assert!(is_loan_immutable(err));
    }
    // 元素访问不受 root.mutable 或 ReadOnly 字段影响：Owned/Exclusive 可写，Captured 报 L0135。
    if has_element {
        match root.root {
            Root::Owned | Root::Exclusive => {
                assert!(err.is_none());
            }
            Root::Captured => {
                assert!(is_immutable_capture(err));
            }
            Root::Shared => {
                assert!(is_loan_immutable(err));
            }
        }
    }
}

/// 整值 `receiver = true` 参数忽略 `root.mutable`，仅由根能力决定：
/// `Owned`/`Exclusive` 必放行，`Shared` 必报 `LOAN_IMMUTABLE`，`Captured` 必报 `IMMUTABLE_CAPTURE`。
#[kani::proof]
fn loan_write_error_receiver_flag_exact_root_capability_contract() {
    let root = Local {
        ty: 0,
        scoped: kani::any(),
        root: any_root(),
        mutable: kani::any(),
    };
    let argument = Argument {
        local: 0,
        span: Span { start: 0, end: 1 },
        field: None,
        element: None,
        receiver: true,
        name: None,
    };

    let err = write_error(&root, &argument);
    match root.root {
        Root::Owned | Root::Exclusive => assert!(err.is_none()),
        Root::Shared => assert!(is_loan_immutable(err)),
        Root::Captured => assert!(is_immutable_capture(err)),
    }
}

/// `FieldAccess::Payload` 字段写忽略 `root.mutable` 与 `receiver`，仅由根能力决定结果。
#[kani::proof]
fn loan_write_error_payload_field_ignores_mutability_for_all_roots() {
    let root = Local {
        ty: 0,
        scoped: kani::any(),
        root: any_root(),
        mutable: kani::any(),
    };
    let argument = Argument {
        local: 0,
        span: Span { start: 0, end: 1 },
        field: Some(FieldPlace {
            field: Field {
                owner: 0,
                span: Span { start: 0, end: 1 },
                ty: 0,
            },
            access: FieldAccess::Payload,
        }),
        element: None,
        receiver: kani::any(),
        name: None,
    };

    let err = write_error(&root, &argument);
    match root.root {
        Root::Owned | Root::Exclusive => assert!(err.is_none()),
        Root::Shared => assert!(is_loan_immutable(err)),
        Root::Captured => assert!(is_immutable_capture(err)),
    }
}

/// `Owned`/`Exclusive` 根上的 `FieldAccess::Inline` 字段写（无元素投影）：放行当且仅当 `root.mutable == true`，否则必报 `LOAN_IMMUTABLE`。
#[kani::proof]
fn loan_write_error_inline_field_matches_root_mutability_for_owned_and_exclusive() {
    let root = Local {
        ty: 0,
        scoped: kani::any(),
        root: if kani::any() {
            Root::Owned
        } else {
            Root::Exclusive
        },
        mutable: kani::any(),
    };
    let argument = Argument {
        local: 0,
        span: Span { start: 0, end: 1 },
        field: Some(FieldPlace {
            field: Field {
                owner: 0,
                span: Span { start: 0, end: 1 },
                ty: 0,
            },
            access: FieldAccess::Inline,
        }),
        element: None,
        receiver: kani::any(),
        name: None,
    };

    let err = write_error(&root, &argument);
    if root.mutable {
        assert!(err.is_none());
    } else {
        assert!(is_loan_immutable(err));
    }
}
