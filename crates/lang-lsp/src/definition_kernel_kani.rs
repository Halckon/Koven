//! Kani 有界模型检验 harness：验证 `definition_kernel` 的区间互斥性、基数守卫与引用过滤。

use super::definition_kernel::{
    RenameTargetArity, classify_rename_target_arity, should_include_reference,
    span_at_right_boundary, span_strictly_contains,
};

#[kani::proof]
fn verify_lsp_definition_strict_and_right_boundary_disjoint_full_usize() {
    let start: usize = kani::any();
    let end: usize = kani::any();
    let offset: usize = kani::any();

    let strict = span_strictly_contains(start, end, offset);
    let right = span_at_right_boundary(start, end, offset);
    // Strict interior and right-boundary fallback are always mutually exclusive.
    assert!(!(strict && right));
    // Empty or inverted spans never match either rule.
    if start >= end {
        assert!(!strict);
        assert!(!right);
    }
}

#[kani::proof]
fn verify_lsp_definition_rename_arity_partition_full_usize() {
    let n: usize = kani::any();
    let arity = classify_rename_target_arity(n);
    assert_eq!(arity == RenameTargetArity::Empty, n == 0);
    assert_eq!(arity == RenameTargetArity::Single, n == 1);
    assert_eq!(arity == RenameTargetArity::SharedOverload, n >= 2);
}

#[kani::proof]
fn verify_lsp_definition_should_include_reference_exhaustive() {
    let inc: bool = kani::any();
    let is_decl: bool = kani::any();
    assert_eq!(should_include_reference(inc, is_decl), inc || !is_decl);
    if !is_decl {
        assert!(should_include_reference(inc, is_decl));
    }
}
