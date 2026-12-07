use super::*;

#[kani::proof]
fn verify_float_contract_arity_and_type() {
    let is_neg: bool = kani::any();
    let op = if is_neg {
        FloatOpKind::Negate
    } else {
        FloatOpKind::Binary
    };
    let is_float: bool = kani::any();
    let res_match: bool = kani::any();
    let has_right: bool = kani::any();
    let right_match: bool = kani::any();
    let ok = float_contract_holds(op, is_float, res_match, has_right, right_match);
    if is_neg && has_right {
        assert!(!ok);
    }
    if !is_neg && ok {
        assert!(has_right && right_match && is_float && res_match);
    }
}

#[kani::proof]
fn verify_comparison_contract_polarity() {
    let is_eq: bool = kani::any();
    let op = if is_eq {
        ScalarComparisonKind::Equality
    } else {
        ScalarComparisonKind::Ordering
    };
    let om: bool = kani::any();
    let rb: bool = kani::any();
    let eq_op: bool = kani::any();
    let ord_op: bool = kani::any();
    let ok = comparison_contract_holds(op, om, rb, eq_op, ord_op);
    if ok {
        assert!(om && rb);
        if is_eq {
            assert!(eq_op);
        } else {
            assert!(ord_op);
        }
    }
}

#[kani::proof]
fn verify_binary_and_checked_arithmetic_contract() {
    let tag: u8 = kani::any();
    kani::assume(tag < 3);
    let op = match tag {
        0 => BinaryOpKind::Arithmetic,
        1 => BinaryOpKind::Equal,
        _ => BinaryOpKind::LessThan,
    };
    let om: bool = kani::any();
    let rm: bool = kani::any();
    let ri: bool = kani::any();
    let rb: bool = kani::any();
    let eq_op: bool = kani::any();
    let int_op: bool = kani::any();
    let ok = binary_contract_holds(op, om, rm, ri, rb, eq_op, int_op);
    if !om {
        assert!(!ok);
    }
    let chk = checked_arithmetic_contract_holds(om, rm, int_op, rb);
    assert_eq!(chk, om && rm && int_op && rb);
}
