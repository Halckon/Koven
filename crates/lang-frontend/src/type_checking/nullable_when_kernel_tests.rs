use super::{
    WhenDomainAtom,
    nullable_when_kernel::{
        ControlBodyStmtKind, ControlBodyTailStep, NullExprShape, NullExprStep, WhenDomainTag,
        atoms_contain_null, control_body_tail_step, function_end_span_start, null_expr_step,
        when_domain_is_empty, when_domain_is_non_null,
    },
};

#[test]
fn when_domain_predicates_and_null_scan_enforce_mutual_exclusion() {
    assert!(when_domain_is_empty(WhenDomainTag::Empty, 3));
    assert!(!when_domain_is_non_null(WhenDomainTag::Empty, 3, false));
    assert!(when_domain_is_empty(WhenDomainTag::Finite, 0));
    assert!(!when_domain_is_non_null(WhenDomainTag::Finite, 0, false));
    assert!(!when_domain_is_empty(WhenDomainTag::NonNull, 0));
    assert!(when_domain_is_non_null(WhenDomainTag::NonNull, 0, true));

    let bools = [
        WhenDomainAtom::Boolean(true),
        WhenDomainAtom::Boolean(false),
    ];
    assert!(!atoms_contain_null(&bools));
    assert!(when_domain_is_non_null(
        WhenDomainTag::Finite,
        bools.len(),
        atoms_contain_null(&bools)
    ));

    let with_null = [WhenDomainAtom::Boolean(true), WhenDomainAtom::Null];
    assert!(atoms_contain_null(&with_null));
    assert!(!when_domain_is_non_null(
        WhenDomainTag::Finite,
        with_null.len(),
        atoms_contain_null(&with_null)
    ));
}

#[test]
fn control_body_span_and_steps_handle_boundaries() {
    assert_eq!(function_end_span_start(0, true), 0);
    assert_eq!(function_end_span_start(1, true), 0);
    assert_eq!(function_end_span_start(42, true), 41);
    assert_eq!(function_end_span_start(42, false), 42);

    assert_eq!(
        control_body_tail_step(ControlBodyStmtKind::ControlBody, true),
        ControlBodyTailStep::DescendLast
    );
    assert_eq!(
        control_body_tail_step(ControlBodyStmtKind::ControlBody, false),
        ControlBodyTailStep::Stop
    );
    assert_eq!(
        control_body_tail_step(ControlBodyStmtKind::Expression, false),
        ControlBodyTailStep::YieldExpression
    );
    assert_eq!(
        control_body_tail_step(ControlBodyStmtKind::Other, true),
        ControlBodyTailStep::Stop
    );

    assert_eq!(
        null_expr_step(NullExprShape::Group),
        NullExprStep::UnwrapGroup
    );
    assert_eq!(
        null_expr_step(NullExprShape::NullLiteral),
        NullExprStep::IsNull
    );
    assert_eq!(null_expr_step(NullExprShape::Other), NullExprStep::NotNull);
}
