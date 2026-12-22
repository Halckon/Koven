//! Kani bounded verification harnesses for `graph` span, element-argument, and
//! local root-capability invariants (ADR-0050 Phase A).
use super::{valid_local_root, validate_element, validate_span};
use crate::input::{Argument, Field, FieldAccess, FieldPlace, Local, Root, Span, TypeClass};

fn any_type_class() -> TypeClass {
    match kani::any::<u8>() % 5 {
        0 => TypeClass::LexicalResource,
        1 => TypeClass::PureMoveOnly,
        2 => TypeClass::Copyable,
        3 => TypeClass::Unknown,
        _ => TypeClass::Error,
    }
}

fn any_root() -> Root {
    match kani::any::<u8>() % 4 {
        0 => Root::Owned,
        1 => Root::Exclusive,
        2 => Root::Shared,
        _ => Root::Captured,
    }
}

#[kani::proof]
fn graph_validate_span_and_element_bounds_contract() {
    let source_len: usize = kani::any();
    let start: usize = kani::any();
    let end: usize = kani::any();
    let span = Span { start, end };
    let span_ok = validate_span(span, source_len).is_ok();
    assert!(span_ok == (start <= end && end <= source_len));

    let root = any_type_class();
    let allow_marker: bool = kani::any();
    let allow_field: bool = kani::any();
    let has_field: bool = kani::any();
    let receiver: bool = kani::any();
    let has_name: bool = kani::any();
    let name_start: usize = kani::any();
    let name_end: usize = kani::any();
    let arg = Argument {
        local: 0,
        span,
        field: has_field.then_some(FieldPlace {
            field: Field {
                owner: 0,
                ty: 0,
                span: Span { start: 0, end: 1 },
            },
            access: FieldAccess::Inline,
        }),
        element: None,
        receiver,
        name: has_name.then_some(Span {
            start: name_start,
            end: name_end,
        }),
    };

    match validate_element(&arg, root, allow_marker, allow_field) {
        Ok(bound) => {
            assert!(root != TypeClass::Copyable);
            assert!(!receiver);
            assert!(allow_field || !has_field);
            if has_name {
                assert!(name_start < name_end);
                assert!(bound == end.max(name_end));
            } else {
                assert!(bound == end);
            }
        }
        Err(_) => {
            if root != TypeClass::Copyable && !receiver && (allow_field || !has_field) && !has_name
            {
                unreachable!("nameless valid element must succeed");
            }
        }
    }
}

#[kani::proof]
fn graph_local_root_capability_and_replaceability_contract() {
    let local = Local {
        ty: 0,
        mutable: kani::any(),
        scoped: kani::any(),
        root: any_root(),
    };
    if valid_local_root(&local) {
        match local.root {
            Root::Owned => {
                assert!(local.replaceable() == local.mutable);
            }
            Root::Exclusive => {
                assert!(local.replaceable());
                assert!(!local.scoped);
            }
            Root::Shared => {
                assert!(!local.replaceable());
                assert!(!local.scoped);
            }
            Root::Captured => {
                assert!(!local.replaceable());
                assert!(!local.scoped);
            }
        }
    }
}
