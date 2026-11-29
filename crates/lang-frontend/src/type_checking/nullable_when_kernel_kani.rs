//! Kani 有界模型检验 harness：验证 `nullable_when_kernel` 域互斥性、范围起点与控制尾步进。

use super::{
    WhenDomainAtom,
    nullable_when_kernel::{
        ControlBodyStmtKind, ControlBodyTailStep, NullExprShape, NullExprStep, WhenDomainTag,
        atoms_contain_null, control_body_tail_step, function_end_span_start, null_expr_step,
        when_domain_is_empty, when_domain_is_non_null,
    },
};

fn any_domain_tag() -> WhenDomainTag {
    match kani::any::<u8>() {
        0 => WhenDomainTag::Empty,
        1 => WhenDomainTag::Null,
        2 => WhenDomainTag::NonNull,
        3 => WhenDomainTag::Nullable,
        _ => WhenDomainTag::Finite,
    }
}

fn any_atom() -> WhenDomainAtom {
    match kani::any::<u8>() {
        0 => WhenDomainAtom::Boolean(false),
        1 => WhenDomainAtom::Boolean(true),
        _ => WhenDomainAtom::Null,
    }
}

fn any_null_expr_shape() -> NullExprShape {
    match kani::any::<u8>() {
        0 => NullExprShape::Group,
        1 => NullExprShape::NullLiteral,
        _ => NullExprShape::Other,
    }
}

#[kani::proof]
#[kani::unwind(10)]
fn verify_when_domain_predicates_disjoint_and_finite_len_6() {
    let tag = any_domain_tag();
    let len: usize = kani::any();
    kani::assume(len <= 6);
    let mut atoms = [WhenDomainAtom::Boolean(false); 6];
    let mut i = 0;
    while i < len {
        atoms[i] = any_atom();
        i += 1;
    }

    let has_null = atoms_contain_null(&atoms[..len]);
    let mut ref_has_null = false;
    let mut j = 0;
    while j < len {
        if matches!(atoms[j], WhenDomainAtom::Null) {
            ref_has_null = true;
        }
        j += 1;
    }
    assert_eq!(has_null, ref_has_null);

    let empty = when_domain_is_empty(tag, len);
    let non_null = when_domain_is_non_null(tag, len, has_null);

    // 核心安全不变量：空域与非空证明严格互斥
    assert!(!(empty && non_null));

    match tag {
        WhenDomainTag::Empty => {
            assert!(empty);
            assert!(!non_null);
        }
        WhenDomainTag::Null | WhenDomainTag::Nullable => {
            assert!(!empty);
            assert!(!non_null);
        }
        WhenDomainTag::NonNull => {
            assert!(!empty);
            assert!(non_null);
        }
        WhenDomainTag::Finite => {
            assert_eq!(empty, len == 0);
            assert_eq!(non_null, len > 0 && !ref_has_null);
        }
    }
}

#[kani::proof]
fn verify_function_end_span_start_full_usize_domain() {
    let span_end: usize = kani::any();
    let ends_with_brace: bool = kani::any();

    let start = function_end_span_start(span_end, ends_with_brace);
    assert!(start <= span_end);
    if !ends_with_brace {
        assert_eq!(start, span_end);
    } else if span_end > 0 {
        assert_eq!(start + 1, span_end);
    } else {
        assert_eq!(start, 0);
    }
}

#[kani::proof]
#[kani::unwind(10)]
fn verify_control_body_and_null_expr_steps_len_6() {
    let stmt_kind = match kani::any::<u8>() {
        0 => ControlBodyStmtKind::ControlBody,
        1 => ControlBodyStmtKind::Expression,
        _ => ControlBodyStmtKind::Other,
    };
    let has_last: bool = kani::any();
    let step = control_body_tail_step(stmt_kind, has_last);
    let expected = match (stmt_kind, has_last) {
        (ControlBodyStmtKind::ControlBody, true) => ControlBodyTailStep::DescendLast,
        (ControlBodyStmtKind::Expression, _) => ControlBodyTailStep::YieldExpression,
        (ControlBodyStmtKind::ControlBody, false) | (ControlBodyStmtKind::Other, _) => {
            ControlBodyTailStep::Stop
        }
    };
    assert_eq!(step, expected);

    // 在长度 <= 6 的括号链上验证 null_expr_step 与首非-Group 查找等价
    let len: usize = kani::any();
    kani::assume(len <= 6);
    let mut chain = [NullExprShape::Other; 6];
    let mut i = 0;
    while i < len {
        chain[i] = any_null_expr_shape();
        i += 1;
    }

    let mut cursor = 0;
    let mut is_null = false;
    while cursor < len {
        match null_expr_step(chain[cursor]) {
            NullExprStep::UnwrapGroup => cursor += 1,
            NullExprStep::IsNull => {
                is_null = true;
                break;
            }
            NullExprStep::NotNull => break,
        }
    }

    let mut ref_pos = 0;
    while ref_pos < len && chain[ref_pos] == NullExprShape::Group {
        ref_pos += 1;
    }
    let expected_null = ref_pos < len && chain[ref_pos] == NullExprShape::NullLiteral;
    assert_eq!(is_null, expected_null);
}
