//! Kani 有界模型检验 harness：验证 `borrow_last_use_kernel` 的存活种子、死绑定互斥与短路运算符排斥。

use crate::parser::BinaryOperator;

use super::borrow_last_use_kernel::{
    is_dead_after_closure, is_supported_straight_line_binary_op, seed_is_live,
    should_propagate_parent_live, should_record_after_statement,
};

fn any_binary_operator() -> BinaryOperator {
    match kani::any::<u8>() % 25 {
        0 => BinaryOperator::Multiply,
        1 => BinaryOperator::Divide,
        2 => BinaryOperator::Remainder,
        3 => BinaryOperator::Add,
        4 => BinaryOperator::Subtract,
        5 => BinaryOperator::Shl,
        6 => BinaryOperator::Shr,
        7 => BinaryOperator::Ushr,
        8 => BinaryOperator::BitwiseAnd,
        9 => BinaryOperator::BitwiseXor,
        10 => BinaryOperator::BitwiseOr,
        11 => BinaryOperator::InclusiveRange,
        12 => BinaryOperator::ExclusiveRange,
        13 => BinaryOperator::To,
        14 => BinaryOperator::Elvis,
        15 => BinaryOperator::In,
        16 => BinaryOperator::NotIn,
        17 => BinaryOperator::Less,
        18 => BinaryOperator::Greater,
        19 => BinaryOperator::LessEqual,
        20 => BinaryOperator::GreaterEqual,
        21 => BinaryOperator::Equal,
        22 => BinaryOperator::NotEqual,
        23 => BinaryOperator::LogicalAnd,
        _ => BinaryOperator::LogicalOr,
    }
}

#[kani::proof]
fn verify_borrow_liveness_seed_propagation_and_dead_partition_exhaustive() {
    let in_active: bool = kani::any();
    let in_future: bool = kani::any();
    let in_inherited: bool = kani::any();
    let in_live: bool = kani::any();

    let seeded = seed_is_live(in_active, in_future, in_inherited);
    assert_eq!(seeded, in_active && (in_future || in_inherited));
    if !in_active {
        assert!(!seeded);
    }

    let prop = should_propagate_parent_live(in_active, in_live);
    assert_eq!(prop, in_active && !in_live);

    let dead = is_dead_after_closure(in_active, in_live);
    assert_eq!(dead, in_active && !in_live);
    // 存活与死绑定严格互斥；且两者恰覆盖全部 active 绑定
    assert!(!(in_live && dead));
    assert_eq!(in_active && (in_live || dead), in_active);
}

#[kani::proof]
fn verify_straight_line_binary_op_excludes_short_circuit_exhaustive() {
    let op = any_binary_operator();
    let supported = is_supported_straight_line_binary_op(op);
    let is_short_circuit = matches!(
        op,
        BinaryOperator::LogicalAnd | BinaryOperator::LogicalOr | BinaryOperator::Elvis
    );
    assert_eq!(supported, !is_short_circuit);
}

#[kani::proof]
fn verify_should_record_after_statement_full_u32_domain() {
    let has_loop: bool = kani::any();
    let last_read: u32 = kani::any();
    let stmt: u32 = kani::any();
    let opt = if has_loop { Some(last_read) } else { None };

    let rec = should_record_after_statement(opt, stmt);
    if !has_loop {
        assert!(rec);
    } else {
        assert_eq!(rec, stmt == last_read);
    }
}
