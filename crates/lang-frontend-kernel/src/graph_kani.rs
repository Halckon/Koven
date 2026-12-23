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

#[kani::proof]
#[kani::unwind(4)]
fn graph_edge_successors_deduplicates_identical_branch_targets() {
    use crate::input::Edge;

    let a: usize = kani::any();
    let b: usize = kani::any();

    let mut ret = Edge::Return.successors();
    assert_eq!(ret.next(), None);

    let mut goto = Edge::Goto(a).successors();
    assert_eq!(goto.next(), Some(a));
    assert_eq!(goto.next(), None);

    let mut branch = Edge::Branch(a, b).successors();
    assert_eq!(branch.next(), Some(a));
    if a == b {
        assert_eq!(branch.next(), None);
    } else {
        assert_eq!(branch.next(), Some(b));
        assert_eq!(branch.next(), None);
    }
}

#[kani::proof]
fn graph_validate_write_exact_target_and_span_contract() {
    use super::validate_write;
    use crate::input::{ElementIndex, Input};

    let root_ty = any_type_class();
    let has_field: bool = kani::any();
    let field_owner_matches: bool = kani::any();
    let has_element: bool = kani::any();
    let receiver: bool = kani::any();
    let span_ok: bool = kani::any();

    let input = Input {
        source_len: 10,
        types: vec![root_ty, TypeClass::Copyable],
        locals: vec![Local {
            ty: 0,
            mutable: true,
            scoped: false,
            root: Root::Owned,
        }],
        callees: vec![],
        entry: 0,
        blocks: vec![],
    };

    let stmt_span = Span { start: 1, end: 8 };
    let place_span = if span_ok {
        Span { start: 2, end: 5 }
    } else {
        Span { start: 5, end: 9 }
    };
    let place = Argument {
        local: 0,
        span: place_span,
        field: has_field.then_some(FieldPlace {
            field: Field {
                owner: usize::from(!field_owner_matches),
                ty: 1,
                span: Span { start: 0, end: 1 },
            },
            access: FieldAccess::Inline,
        }),
        element: has_element.then_some(ElementIndex::Unknown),
        receiver,
        name: None,
    };

    let expected_ok = span_ok
        && !receiver
        && (!has_field || field_owner_matches)
        && if has_element {
            root_ty != TypeClass::Copyable
        } else if has_field {
            true
        } else {
            root_ty == TypeClass::Copyable
        };

    assert_eq!(
        validate_write(&input, place, stmt_span).is_ok(),
        expected_ok
    );
}

#[kani::proof]
fn graph_validate_component_exact_owner_and_flag_contract() {
    use super::validate_component;
    use crate::input::{ElementIndex, Input};

    let local_valid: bool = kani::any();
    let has_field: bool = kani::any();
    let field_owner_matches: bool = kani::any();
    let has_element: bool = kani::any();
    let receiver: bool = kani::any();
    let span_ok: bool = kani::any();

    let input = Input {
        source_len: 10,
        types: vec![TypeClass::PureMoveOnly, TypeClass::PureMoveOnly],
        locals: vec![Local {
            ty: 0,
            mutable: true,
            scoped: false,
            root: Root::Owned,
        }],
        callees: vec![],
        entry: 0,
        blocks: vec![],
    };

    let stmt_span = Span { start: 1, end: 8 };
    let place = Argument {
        local: usize::from(!local_valid),
        span: if span_ok {
            Span { start: 2, end: 5 }
        } else {
            Span { start: 4, end: 4 }
        },
        field: has_field.then_some(FieldPlace {
            field: Field {
                owner: usize::from(!field_owner_matches),
                ty: 1,
                span: Span { start: 0, end: 1 },
            },
            access: FieldAccess::Inline,
        }),
        element: has_element.then_some(ElementIndex::Unknown),
        receiver,
        name: None,
    };

    let expected_ok =
        local_valid && (!has_field || field_owner_matches) && !has_element && !receiver && span_ok;
    assert_eq!(
        validate_component(&input, place, stmt_span).is_ok(),
        expected_ok
    );
}

#[kani::proof]
fn graph_validate_write_root_and_mutability_independence() {
    use super::validate_write;
    use crate::input::Input;

    let root = any_root();
    let mutable: bool = kani::any();
    let root_ty = any_type_class();
    let has_field: bool = kani::any();

    let input = Input {
        source_len: 10,
        types: vec![root_ty, TypeClass::Copyable],
        locals: vec![Local {
            ty: 0,
            mutable,
            scoped: false,
            root,
        }],
        callees: vec![],
        entry: 0,
        blocks: vec![],
    };
    let stmt_span = Span { start: 1, end: 8 };
    let place = Argument {
        local: 0,
        span: Span { start: 2, end: 5 },
        field: has_field.then_some(FieldPlace {
            field: Field {
                owner: 0,
                ty: 1,
                span: Span { start: 0, end: 1 },
            },
            access: FieldAccess::Inline,
        }),
        element: None,
        receiver: false,
        name: None,
    };

    let expected_ok = has_field || root_ty == TypeClass::Copyable;
    assert_eq!(
        validate_write(&input, place, stmt_span).is_ok(),
        expected_ok
    );
}

#[kani::proof]
fn graph_validate_span_reflexive_and_monotone_in_source_len() {
    let start: usize = kani::any();
    let end: usize = kani::any();
    let len1: usize = kani::any();
    let len2: usize = kani::any();
    kani::assume(len1 <= len2);

    let span = Span { start, end };
    if validate_span(span, len1).is_ok() {
        assert!(validate_span(span, len2).is_ok());
    }
    let empty = Span { start: end, end };
    assert_eq!(validate_span(empty, len1).is_ok(), end <= len1);
}

/// 任意倒置区间（`start > end`）无论 `source_len` 为何，`validate_span` 必返回 `Err`。
#[kani::proof]
fn graph_validate_span_inverted_always_rejected() {
    let start: usize = kani::any();
    let end: usize = kani::any();
    let source_len: usize = kani::any();
    kani::assume(start > end);
    assert!(validate_span(Span { start, end }, source_len).is_err());
}
